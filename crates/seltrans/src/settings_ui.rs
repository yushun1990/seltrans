//! In-window AI provider onboarding and settings page (`AI 服务设置`).
//!
//! Automatically creates `~/.config/seltrans/config.toml` when saving, stores
//! API keys in GNOME Keyring via `SecretStore` (never plaintext in TOML or
//! SQLite), supports one-click connection testing on a worker thread, and
//! hot-reloads the resident `TranslationProvider` without restarting Seltrans.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use adw::{glib, gtk};

use seltrans_core::analysis::{ProviderError, TranslationProvider};
use seltrans_core::config::{
    self, Config, DEFAULT_API_KEY_ENV, DEFAULT_TIMEOUT_SECS, OpenAiCompatibleConfig,
    PROVIDER_PRESETS, ProviderConfig, preset_index_for_url,
};
use seltrans_core::openai::OpenAiCompatibleProvider;
use seltrans_core::secrets::{
    KeyringSecretStore, MemorySecretStore, PersistStatus, SecretStore, SessionCachedSecretStore,
};

use crate::ui::{clamped_scroll_page, selectable_label, show_toast};

type ChangeCallback = Rc<dyn Fn()>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialStatus {
    KeyringSaved,
    EnvVarSet(String),
    Missing,
}

pub enum SaveSettingsOutcome {
    Saved {
        config_path: PathBuf,
        key_warning: Option<String>,
    },
}

struct ProviderRuntimeState {
    config: Option<OpenAiCompatibleConfig>,
    provider: Result<Arc<dyn TranslationProvider>, String>,
}

/// Shared, hot-reloadable handle to the active `TranslationProvider` and its
/// configuration/keyring state on the GTK main thread.
#[derive(Clone)]
pub struct ProviderHandle {
    state: Rc<RefCell<ProviderRuntimeState>>,
    secret_store: Arc<SessionCachedSecretStore>,
    on_change: Rc<RefCell<Option<ChangeCallback>>>,
}

impl ProviderHandle {
    pub fn load_default() -> Self {
        let secret_store = Arc::new(SessionCachedSecretStore::new(Arc::new(
            KeyringSecretStore::new(),
        )));
        let runtime = match config::load() {
            Ok(loaded) => {
                let provider_name = loaded.provider.name();
                match loaded.provider {
                    ProviderConfig::OpenAiCompatible(openai) => {
                        println!(
                            "seltrans: provider {provider_name} at {} (model {}, fallback env {})",
                            openai.base_url, openai.model, openai.api_key_env
                        );
                        let client: Arc<dyn TranslationProvider> =
                            Arc::new(OpenAiCompatibleProvider::with_secret_store(
                                openai.clone(),
                                secret_store.clone(),
                            ));
                        ProviderRuntimeState {
                            config: Some(openai),
                            provider: Ok(client),
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("seltrans: {error}");
                ProviderRuntimeState {
                    config: None,
                    provider: Err(error.to_string()),
                }
            }
        };
        Self {
            state: Rc::new(RefCell::new(runtime)),
            secret_store,
            on_change: Rc::new(RefCell::new(None)),
        }
    }

    pub fn set_on_change(&self, callback: ChangeCallback) {
        *self.on_change.borrow_mut() = Some(callback);
    }

    fn notify_changed(&self) {
        if let Some(cb) = self.on_change.borrow().as_ref() {
            cb();
        }
    }

    pub fn provider(&self) -> Result<Arc<dyn TranslationProvider>, String> {
        self.state.borrow().provider.clone()
    }

    pub fn current_config(&self) -> Option<OpenAiCompatibleConfig> {
        self.state.borrow().config.clone()
    }

    pub fn credential_status(&self, api_key_env: &str) -> CredentialStatus {
        if self.secret_store.has_saved_key() {
            return CredentialStatus::KeyringSaved;
        }
        let env_name = if api_key_env.trim().is_empty() {
            DEFAULT_API_KEY_ENV
        } else {
            api_key_env.trim()
        };
        if std::env::var(env_name)
            .ok()
            .is_some_and(|val| !val.trim().is_empty())
        {
            return CredentialStatus::EnvVarSet(env_name.to_owned());
        }
        CredentialStatus::Missing
    }

    pub fn is_ready(&self) -> bool {
        let Some(cfg) = self.current_config() else {
            return false;
        };
        self.credential_status(&cfg.api_key_env) != CredentialStatus::Missing
    }

    pub fn summary_line(&self) -> Option<String> {
        let cfg = self.current_config()?;
        let host = cfg
            .base_url
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        Some(format!("{} · {}", cfg.model, host))
    }

    pub fn has_keyring_key(&self) -> bool {
        self.secret_store.has_saved_key()
    }

    pub fn clear_keyring_key(&self) -> Result<(), String> {
        self.secret_store
            .clear_api_key()
            .map_err(|error| error.to_string())?;
        self.notify_changed();
        Ok(())
    }

    pub fn save_and_activate(
        &self,
        draft: OpenAiCompatibleConfig,
        typed_api_key: &str,
    ) -> Result<SaveSettingsOutcome, String> {
        let normalized = config::normalize_openai_config(draft)
            .map_err(|reason| localize_config_validation_error(&reason))?;

        let mut key_warning = None;
        let trimmed_key = typed_api_key.trim();
        if !trimmed_key.is_empty() {
            match self.secret_store.save_with_session_fallback(trimmed_key) {
                Ok(PersistStatus::SavedToKeyring) => {}
                Ok(PersistStatus::SessionOnly { warning }) => {
                    key_warning = Some(format!(
                        "密钥已在当前会话生效，但未能写入系统密钥环（{warning}）。建议安装 libsecret / gnome-keyring。"
                    ));
                }
                Err(error) => return Err(format!("无法保存 API 密钥：{error}")),
            }
        } else if self.credential_status(&normalized.api_key_env) == CredentialStatus::Missing {
            return Err(format!(
                "请输入 API Key（或先在环境变量 {} 中提供密钥）",
                normalized.api_key_env
            ));
        }

        let config_doc = Config {
            provider: ProviderConfig::OpenAiCompatible(normalized.clone()),
        };
        let config_path = config::save(&config_doc).map_err(|error| error.to_string())?;

        let client: Arc<dyn TranslationProvider> =
            Arc::new(OpenAiCompatibleProvider::with_secret_store(
                normalized.clone(),
                self.secret_store.clone(),
            ));
        {
            let mut guard = self.state.borrow_mut();
            guard.config = Some(normalized);
            guard.provider = Ok(client);
        }
        self.notify_changed();

        Ok(SaveSettingsOutcome::Saved {
            config_path,
            key_warning,
        })
    }

    /// Builds a temporary `OpenAiCompatibleProvider` from unsaved form fields
    /// so "测试连接" validates the exact draft before mutating disk or keyring.
    pub fn build_test_provider(
        &self,
        draft: OpenAiCompatibleConfig,
        typed_api_key: &str,
    ) -> Result<Arc<dyn TranslationProvider>, String> {
        let normalized = config::normalize_openai_config(draft)
            .map_err(|reason| localize_config_validation_error(&reason))?;
        let trimmed_key = typed_api_key.trim();
        let store: Arc<dyn SecretStore> = if !trimmed_key.is_empty() {
            Arc::new(MemorySecretStore::with_key(trimmed_key))
        } else {
            self.secret_store.clone()
        };
        Ok(Arc::new(OpenAiCompatibleProvider::with_secret_store(
            normalized, store,
        )))
    }
}

struct TestOutcome {
    generation: u64,
    result: Result<Duration, ProviderError>,
}

#[derive(Clone)]
pub struct SettingsView {
    pub root: gtk::ScrolledWindow,
    provider_handle: ProviderHandle,
    updating_fields: Rc<Cell<bool>>,
    preset_row: adw::ComboRow,
    base_url_row: adw::EntryRow,
    model_row: adw::EntryRow,
    api_key_row: adw::PasswordEntryRow,
    credential_status_row: adw::ActionRow,
    credential_icon: gtk::Image,
    clear_key_button: gtk::Button,
    env_var_row: adw::EntryRow,
    timeout_spin: gtk::SpinButton,
    feedback_card: gtk::Box,
    feedback_spinner: gtk::Spinner,
    feedback_icon: gtk::Image,
    feedback_label: gtk::Label,
}

impl SettingsView {
    pub fn new(
        provider_handle: ProviderHandle,
        overlay: adw::ToastOverlay,
        on_saved: Rc<dyn Fn()>,
    ) -> Self {
        let updating_fields = Rc::new(Cell::new(false));

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(20)
            .build();

        // Intro header banner explaining self-configured API & automatic config path.
        let intro_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(14)
            .valign(gtk::Align::Center)
            .build();
        intro_card.add_css_class("card");
        intro_card.add_css_class("card-pad");
        intro_card.add_css_class("source-card");

        let intro_icon = gtk::Image::from_icon_name("preferences-system-network-symbolic");
        intro_icon.set_pixel_size(28);
        intro_icon.add_css_class("accent-label");
        intro_card.append(&intro_icon);

        let intro_text = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let intro_title = gtk::Label::new(Some("配置 OpenAI 兼容翻译与分析服务"));
        intro_title.set_xalign(0.0);
        intro_title.add_css_class("heading");
        intro_text.append(&intro_title);

        let config_file_display = config::config_path().display().to_string();
        let intro_desc = selectable_label(Some(&format!(
            "选择常用服务预设并填写 API Key，点击「保存并启用」即可自动创建配置文件（{config_file_display}）并立即生效。需使用你自己的服务账号，服务商可能按用量计费。"
        )));
        intro_desc.add_css_class("caption");
        intro_desc.add_css_class("dim-label");
        intro_text.append(&intro_desc);
        intro_card.append(&intro_text);
        content.append(&intro_card);

        // Group 1: Endpoint & Model
        let endpoint_group = adw::PreferencesGroup::builder()
            .title("1. 选择服务与模型")
            .description("支持 DeepSeek、OpenAI、硅基流动、通义千问、本地 Ollama 及任意兼容 /v1/chat/completions 的服务")
            .build();

        let preset_labels: Vec<&str> = PROVIDER_PRESETS.iter().map(|p| p.label).collect();
        let preset_model = gtk::StringList::new(&preset_labels);
        let preset_row = adw::ComboRow::builder()
            .title("服务商预设")
            .subtitle(PROVIDER_PRESETS[0].hint)
            .model(&preset_model)
            .build();
        endpoint_group.add(&preset_row);

        let base_url_row = adw::EntryRow::builder()
            .title("接口地址 (Base URL，含 /v1)")
            .build();
        endpoint_group.add(&base_url_row);

        let model_row = adw::EntryRow::builder().title("模型名称 (Model)").build();
        endpoint_group.add(&model_row);

        content.append(&endpoint_group);

        // Group 2: API Key (GNOME Keyring)
        let secret_group = adw::PreferencesGroup::builder()
            .title("2. API 密钥（安全存储）")
            .description("密钥加密保存在系统密钥环（GNOME Keyring），不会以明文写入 config.toml 或本地单词本数据库")
            .build();

        let credential_status_row = adw::ActionRow::builder().title("当前密钥状态").build();
        let credential_icon = gtk::Image::from_icon_name("dialog-information-symbolic");
        credential_status_row.add_prefix(&credential_icon);

        let clear_key_button = gtk::Button::with_label("清除已存密钥");
        clear_key_button.set_valign(gtk::Align::Center);
        clear_key_button.add_css_class("destructive-action");
        clear_key_button.add_css_class("flat");
        clear_key_button.set_visible(false);
        credential_status_row.add_suffix(&clear_key_button);
        secret_group.add(&credential_status_row);

        let api_key_row = adw::PasswordEntryRow::builder()
            .title("API Key（粘贴新密钥；已配置时留空则保持不变）")
            .build();
        secret_group.add(&api_key_row);

        content.append(&secret_group);

        // Group 3: Advanced options
        let advanced_group = adw::PreferencesGroup::builder()
            .title("3. 高级选项")
            .description("当系统密钥环中未保存密钥时，Seltrans 会回退读取此环境变量")
            .build();

        let env_var_row = adw::EntryRow::builder()
            .title("备用环境变量名 (api_key_env)")
            .build();
        advanced_group.add(&env_var_row);

        let timeout_row = adw::ActionRow::builder()
            .title("请求超时（秒）")
            .subtitle("单次翻译或分析请求的最大等待时间")
            .build();
        let timeout_spin = gtk::SpinButton::with_range(5.0, 300.0, 5.0);
        timeout_spin.set_valign(gtk::Align::Center);
        timeout_spin.set_value(DEFAULT_TIMEOUT_SECS as f64);
        timeout_row.add_suffix(&timeout_spin);
        advanced_group.add(&timeout_row);

        content.append(&advanced_group);

        // Connection test / validation feedback card
        let feedback_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        feedback_card.add_css_class("card");
        feedback_card.add_css_class("card-pad");

        let feedback_spinner = gtk::Spinner::new();
        feedback_spinner.set_visible(false);
        feedback_card.append(&feedback_spinner);

        let feedback_icon = gtk::Image::from_icon_name("emblem-ok-symbolic");
        feedback_icon.set_visible(false);
        feedback_card.append(&feedback_icon);

        let feedback_label = selectable_label(None);
        feedback_label.set_hexpand(true);
        feedback_card.append(&feedback_label);
        content.append(&feedback_card);

        // Action buttons: Test Connection + Save & Activate
        let actions_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .halign(gtk::Align::End)
            .margin_top(4)
            .build();

        let test_button = gtk::Button::new();
        test_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("network-transmit-receive-symbolic")
                .label("测试连接")
                .build(),
        ));
        test_button.set_tooltip_text(Some("使用当前填写的地址、模型与密钥发送一次轻量连通性测试"));
        actions_row.append(&test_button);

        let save_button = gtk::Button::new();
        save_button.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("emblem-ok-symbolic")
                .label("保存并启用")
                .build(),
        ));
        save_button.add_css_class("suggested-action");
        save_button.set_tooltip_text(Some("写入配置文件、保存密钥并立即在常驻进程中生效"));
        actions_row.append(&save_button);

        content.append(&actions_row);

        let root = clamped_scroll_page(&content);

        let view = Self {
            root,
            provider_handle: provider_handle.clone(),
            updating_fields: updating_fields.clone(),
            preset_row: preset_row.clone(),
            base_url_row: base_url_row.clone(),
            model_row: model_row.clone(),
            api_key_row: api_key_row.clone(),
            credential_status_row,
            credential_icon,
            clear_key_button: clear_key_button.clone(),
            env_var_row: env_var_row.clone(),
            timeout_spin,
            feedback_card: feedback_card.clone(),
            feedback_spinner: feedback_spinner.clone(),
            feedback_icon: feedback_icon.clone(),
            feedback_label: feedback_label.clone(),
        };

        // Preset selection populates Base URL, Model, and Env Var.
        preset_row.connect_selected_notify({
            let view = view.clone();
            move |combo| {
                if view.updating_fields.get() {
                    return;
                }
                let idx = combo.selected() as usize;
                let Some(preset) = PROVIDER_PRESETS.get(idx) else {
                    return;
                };
                combo.set_subtitle(preset.hint);
                if preset.id == "custom" {
                    return;
                }
                view.updating_fields.set(true);
                view.base_url_row.set_text(preset.base_url);
                view.model_row.set_text(preset.default_model);
                view.env_var_row.set_text(preset.default_api_key_env);
                if let Some(placeholder_key) = preset.default_placeholder_key
                    && view.api_key_row.text().trim().is_empty()
                    && !view.provider_handle.has_keyring_key()
                {
                    view.api_key_row.set_text(placeholder_key);
                }
                view.updating_fields.set(false);
                view.refresh_credential_status();
            }
        });

        // Manual Base URL edits sync the preset dropdown without clobbering fields.
        base_url_row.connect_changed({
            let updating_fields = updating_fields.clone();
            let preset_row = preset_row.clone();
            move |entry| {
                if updating_fields.get() {
                    return;
                }
                let matched = preset_index_for_url(&entry.text());
                updating_fields.set(true);
                preset_row.set_selected(matched as u32);
                if let Some(preset) = PROVIDER_PRESETS.get(matched) {
                    preset_row.set_subtitle(preset.hint);
                }
                updating_fields.set(false);
            }
        });

        env_var_row.connect_changed({
            let view = view.clone();
            move |_| {
                if !view.updating_fields.get() {
                    view.refresh_credential_status();
                }
            }
        });

        clear_key_button.connect_clicked({
            let view = view.clone();
            let overlay = overlay.clone();
            move |_| match view.provider_handle.clear_keyring_key() {
                Ok(()) => {
                    view.api_key_row.set_text("");
                    view.refresh_credential_status();
                    show_toast(&overlay, "已从系统密钥环清除 API 密钥");
                }
                Err(error) => {
                    view.show_feedback_error(&format!("清除密钥失败：{error}"));
                }
            }
        });

        // Async connection test channel fenced by generation counter.
        let (test_tx, test_rx) = async_channel::bounded::<TestOutcome>(8);
        let test_generation = Rc::new(Cell::new(0_u64));

        glib::spawn_future_local({
            let view = view.clone();
            let test_button = test_button.clone();
            let test_generation = test_generation.clone();
            async move {
                while let Ok(outcome) = test_rx.recv().await {
                    if outcome.generation != test_generation.get() {
                        continue;
                    }
                    test_button.set_sensitive(true);
                    match outcome.result {
                        Ok(elapsed) => {
                            view.show_feedback_success(&format!(
                                "连接测试成功（响应耗时 {} ms），可点击「保存并启用」完成配置。",
                                elapsed.as_millis()
                            ));
                        }
                        Err(error) => {
                            view.show_feedback_error(&localize_test_error(&error));
                        }
                    }
                }
            }
        });

        test_button.connect_clicked({
            let view = view.clone();
            let test_tx = test_tx.clone();
            let test_generation = test_generation.clone();
            move |btn| {
                let draft = view.collect_draft();
                let typed_key = view.api_key_row.text().to_string();
                let client = match view.provider_handle.build_test_provider(draft, &typed_key) {
                    Ok(client) => client,
                    Err(validation_err) => {
                        view.show_feedback_error(&validation_err);
                        return;
                    }
                };
                let next_gen = test_generation.get().saturating_add(1);
                test_generation.set(next_gen);
                btn.set_sensitive(false);
                view.show_feedback_loading("正在连接服务并验证模型与密钥…");

                let tx = test_tx.clone();
                std::thread::spawn(move || {
                    let result = client.test_connection();
                    let _ = tx.send_blocking(TestOutcome {
                        generation: next_gen,
                        result,
                    });
                });
            }
        });

        save_button.connect_clicked({
            let view = view.clone();
            let overlay = overlay.clone();
            let on_saved = on_saved.clone();
            let test_generation = test_generation.clone();
            let test_button = test_button.clone();
            move |_| {
                // Invalidate any in-flight connection probe before leaving.
                test_generation.set(test_generation.get().saturating_add(1));
                test_button.set_sensitive(true);

                let draft = view.collect_draft();
                let typed_key = view.api_key_row.text().to_string();
                match view.provider_handle.save_and_activate(draft, &typed_key) {
                    Ok(SaveSettingsOutcome::Saved {
                        config_path,
                        key_warning,
                    }) => {
                        view.api_key_row.set_text("");
                        view.refresh_credential_status();
                        if let Some(warning) = key_warning {
                            view.show_feedback_error(&warning);
                            show_toast(&overlay, "配置已写入并在当前会话生效（密钥环不可用）");
                        } else {
                            view.hide_feedback();
                            show_toast(
                                &overlay,
                                &format!("AI 服务已启用（已保存至 {}）", config_path.display()),
                            );
                        }
                        on_saved();
                    }
                    Err(error) => {
                        view.show_feedback_error(&error);
                    }
                }
            }
        });

        view.populate_from_current();
        view
    }

    pub fn populate_from_current(&self) {
        self.updating_fields.set(true);
        self.api_key_row.set_text("");
        if let Some(cfg) = self.provider_handle.current_config() {
            let idx = preset_index_for_url(&cfg.base_url);
            self.preset_row.set_selected(idx as u32);
            if let Some(preset) = PROVIDER_PRESETS.get(idx) {
                self.preset_row.set_subtitle(preset.hint);
            }
            self.base_url_row.set_text(&cfg.base_url);
            self.model_row.set_text(&cfg.model);
            self.env_var_row.set_text(&cfg.api_key_env);
            self.timeout_spin.set_value(cfg.timeout_secs as f64);
        } else {
            let default_preset = &PROVIDER_PRESETS[0];
            self.preset_row.set_selected(0);
            self.preset_row.set_subtitle(default_preset.hint);
            self.base_url_row.set_text(default_preset.base_url);
            self.model_row.set_text(default_preset.default_model);
            self.env_var_row
                .set_text(default_preset.default_api_key_env);
            self.timeout_spin.set_value(DEFAULT_TIMEOUT_SECS as f64);
        }
        self.updating_fields.set(false);
        self.hide_feedback();
        self.refresh_credential_status();
    }

    pub fn focus_api_key(&self) {
        self.api_key_row.grab_focus();
    }

    fn collect_draft(&self) -> OpenAiCompatibleConfig {
        OpenAiCompatibleConfig {
            base_url: self.base_url_row.text().to_string(),
            model: self.model_row.text().to_string(),
            api_key_env: self.env_var_row.text().to_string(),
            timeout_secs: self.timeout_spin.value().round().max(1.0) as u64,
        }
    }

    fn refresh_credential_status(&self) {
        let env_name = self.env_var_row.text().to_string();
        match self.provider_handle.credential_status(&env_name) {
            CredentialStatus::KeyringSaved => {
                self.credential_icon
                    .set_icon_name(Some("emblem-ok-symbolic"));
                self.credential_icon.remove_css_class("warning");
                self.credential_icon.add_css_class("success");
                self.credential_status_row.set_subtitle(
                    "已加密保存在系统密钥环（GNOME Keyring）；下方留空即可保持原密钥",
                );
                self.clear_key_button.set_visible(true);
            }
            CredentialStatus::EnvVarSet(var) => {
                self.credential_icon
                    .set_icon_name(Some("emblem-ok-symbolic"));
                self.credential_icon.remove_css_class("warning");
                self.credential_icon.add_css_class("success");
                self.credential_status_row.set_subtitle(&format!(
                    "已检测到当前进程环境变量 {var}；可直接保存，或在下方输入密钥存入系统密钥环"
                ));
                self.clear_key_button.set_visible(false);
            }
            CredentialStatus::Missing => {
                self.credential_icon
                    .set_icon_name(Some("dialog-warning-symbolic"));
                self.credential_icon.remove_css_class("success");
                self.credential_icon.add_css_class("warning");
                self.credential_status_row
                    .set_subtitle("尚未设置 API 密钥；请在下方粘贴密钥以安全存入系统密钥环");
                self.clear_key_button.set_visible(false);
            }
        }
    }

    fn hide_feedback(&self) {
        self.feedback_spinner.stop();
        self.feedback_card.set_visible(false);
    }

    fn show_feedback_loading(&self, message: &str) {
        self.feedback_card.remove_css_class("error-card");
        self.feedback_card.remove_css_class("translation-card");
        self.feedback_icon.set_visible(false);
        self.feedback_spinner.set_visible(true);
        self.feedback_spinner.start();
        self.feedback_label.set_text(message);
        self.feedback_card.set_visible(true);
    }

    fn show_feedback_success(&self, message: &str) {
        self.feedback_spinner.stop();
        self.feedback_spinner.set_visible(false);
        self.feedback_card.remove_css_class("error-card");
        self.feedback_card.add_css_class("translation-card");
        self.feedback_icon.set_icon_name(Some("emblem-ok-symbolic"));
        self.feedback_icon.remove_css_class("error");
        self.feedback_icon.add_css_class("success");
        self.feedback_icon.set_visible(true);
        self.feedback_label.set_text(message);
        self.feedback_card.set_visible(true);
    }

    fn show_feedback_error(&self, message: &str) {
        self.feedback_spinner.stop();
        self.feedback_spinner.set_visible(false);
        self.feedback_card.remove_css_class("translation-card");
        self.feedback_card.add_css_class("error-card");
        self.feedback_icon
            .set_icon_name(Some("dialog-warning-symbolic"));
        self.feedback_icon.remove_css_class("success");
        self.feedback_icon.add_css_class("error");
        self.feedback_icon.set_visible(true);
        self.feedback_label.set_text(message);
        self.feedback_card.set_visible(true);
    }
}

fn localize_config_validation_error(reason: &str) -> String {
    if reason.contains("base_url must not be empty") {
        "请填写服务接口地址（例如 https://api.deepseek.com/v1）".to_owned()
    } else if reason.contains("http:// or https://") {
        "服务接口地址必须以 https:// 或 http:// 开头".to_owned()
    } else if reason.contains("model must not be empty") {
        "请填写模型名称（例如 deepseek-chat）".to_owned()
    } else if reason.contains("api_key_env") {
        "备用环境变量名仅允许包含英文字母、数字和下划线，且不能以数字开头".to_owned()
    } else {
        format!("配置内容有误：{reason}")
    }
}

fn localize_test_error(error: &ProviderError) -> String {
    match error {
        ProviderError::MissingApiKey { env_var } => {
            format!("尚未提供 API Key：请在上方输入框粘贴密钥，或设置环境变量 {env_var}")
        }
        ProviderError::Auth { status } => format!(
            "API 密钥验证失败（HTTP {status}）：请检查密钥是否正确、是否已过期或账号是否有权访问该模型"
        ),
        ProviderError::Timeout { after_secs } => {
            format!("连接超时（{after_secs} 秒内未响应）：请检查服务地址（是否遗漏 /v1）或网络连接")
        }
        ProviderError::RateLimited => {
            "服务当前触发限流（HTTP 429），说明地址与认证已连通，请稍后再试".to_owned()
        }
        ProviderError::Network(reason) => {
            format!("无法连接到服务地址：{reason}（请检查 URL 是否正确）")
        }
        ProviderError::MalformedResponse(reason) => format!(
            "服务返回格式不是有效的 OpenAI Chat Completions 响应：{reason}（请确认 Base URL 以 /v1 结尾）"
        ),
        ProviderError::Api { status, message } => format!(
            "服务返回错误（HTTP {status}）：{message}（请检查模型名称是否正确或账户余额是否充足）"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localizes_validation_and_connection_errors() {
        assert!(
            localize_config_validation_error("base_url must not be empty").contains("接口地址")
        );
        assert!(localize_config_validation_error("model must not be empty").contains("模型名称"));
        assert!(localize_test_error(&ProviderError::Auth { status: 401 }).contains("401"));
        assert!(
            localize_test_error(&ProviderError::MissingApiKey {
                env_var: "DEEPSEEK_API_KEY".to_owned()
            })
            .contains("DEEPSEEK_API_KEY")
        );
    }
}
