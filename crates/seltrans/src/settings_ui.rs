//! Unified Settings page (`设置`) with two clean sections:
//! 1. `API 请求配置`: Provider summary row (opening a modal dialog with a
//!    provider brand-logo grid, auto-populated URL/model, API key input, live
//!    connection test, and save) + API request timeout control.
//! 2. `快捷键配置`: Interactive key-recorder rows for the GNOME global trigger
//!    shortcut (`Alt+Q`) and in-window shortcuts (`Ctrl+B`, `Ctrl+S`, `Ctrl+R`,
//!    `Ctrl+,`), with conflict detection and one-click reset to defaults.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use adw::{gio, glib, gtk};

use seltrans_core::analysis::{ProviderError, TranslationProvider};
use seltrans_core::config::{
    self, Config, DEFAULT_API_KEY_ENV, DEFAULT_GLOBAL_TRIGGER_ACCEL, DEFAULT_TIMEOUT_SECS,
    OpenAiCompatibleConfig, PROVIDER_PRESETS, ProviderConfig, ShortcutsConfig, preset_for_url,
    preset_index_for_url,
};
use seltrans_core::openai::OpenAiCompatibleProvider;
use seltrans_core::secrets::{
    KeyringSecretStore, MemorySecretStore, PersistStatus, SecretStore, SessionCachedSecretStore,
};

use crate::logos::{provider_logo_widget, set_logo_provider};
use crate::ui::{clamped_scroll_page, selectable_label, show_toast};

type ChangeCallback = Rc<dyn Fn()>;

const MEDIA_KEYS_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM_KEYBINDING_SCHEMA: &str =
    "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const SELTRANS_KEYBINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/seltrans/";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShortcutSlot {
    GlobalTrigger,
    ToggleNotebook,
    SaveWord,
    RetryAnalysis,
    OpenSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GnomeShortcutStatus {
    Bound(String),
    Unbound,
    UnsupportedDesktop,
}

struct ProviderRuntimeState {
    config: Option<OpenAiCompatibleConfig>,
    pending_timeout_secs: u64,
    shortcuts: ShortcutsConfig,
    provider: Result<Arc<dyn TranslationProvider>, String>,
}

/// Shared, hot-reloadable handle to the active `TranslationProvider`, API
/// timeout, keyring state, and customizable keyboard shortcuts.
#[derive(Clone)]
pub struct ProviderHandle {
    state: Rc<RefCell<ProviderRuntimeState>>,
    secret_store: Arc<SessionCachedSecretStore>,
    listeners: Rc<RefCell<Vec<ChangeCallback>>>,
}

impl ProviderHandle {
    pub fn load_default() -> Self {
        let secret_store = Arc::new(SessionCachedSecretStore::new(Arc::new(
            KeyringSecretStore::new(),
        )));
        let fallback_shortcuts = config::load_shortcuts();
        let runtime = match config::load() {
            Ok(loaded) => {
                let provider_name = loaded.provider.name();
                let shortcuts = loaded.shortcuts;
                match loaded.provider {
                    ProviderConfig::OpenAiCompatible(openai) => {
                        println!(
                            "seltrans: provider {provider_name} at {} (model {}, fallback env {})",
                            openai.base_url, openai.model, openai.api_key_env
                        );
                        let timeout = openai.timeout_secs;
                        let client: Arc<dyn TranslationProvider> =
                            Arc::new(OpenAiCompatibleProvider::with_secret_store(
                                openai.clone(),
                                secret_store.clone(),
                            ));
                        ProviderRuntimeState {
                            config: Some(openai),
                            pending_timeout_secs: timeout,
                            shortcuts,
                            provider: Ok(client),
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("seltrans: {error}");
                ProviderRuntimeState {
                    config: None,
                    pending_timeout_secs: DEFAULT_TIMEOUT_SECS,
                    shortcuts: fallback_shortcuts,
                    provider: Err(error.to_string()),
                }
            }
        };
        Self {
            state: Rc::new(RefCell::new(runtime)),
            secret_store,
            listeners: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn add_on_change(&self, callback: ChangeCallback) {
        self.listeners.borrow_mut().push(callback);
    }

    fn notify_changed(&self) {
        let callbacks = self.listeners.borrow().clone();
        for cb in callbacks {
            cb();
        }
    }

    pub fn provider(&self) -> Result<Arc<dyn TranslationProvider>, String> {
        self.state.borrow().provider.clone()
    }

    pub fn current_config(&self) -> Option<OpenAiCompatibleConfig> {
        self.state.borrow().config.clone()
    }

    pub fn timeout_secs(&self) -> u64 {
        let guard = self.state.borrow();
        guard
            .config
            .as_ref()
            .map(|c| c.timeout_secs)
            .unwrap_or(guard.pending_timeout_secs)
    }

    pub fn set_timeout_secs(&self, timeout_secs: u64) -> Result<(), String> {
        let clamped = timeout_secs.clamp(5, 300);
        let updated_cfg = {
            let mut guard = self.state.borrow_mut();
            guard.pending_timeout_secs = clamped;
            guard.config.as_ref().map(|existing| {
                let mut next = existing.clone();
                next.timeout_secs = clamped;
                next
            })
        };
        if let Some(next_cfg) = updated_cfg {
            let shortcuts = self.shortcuts();
            config::save(&Config {
                provider: ProviderConfig::OpenAiCompatible(next_cfg.clone()),
                shortcuts,
            })
            .map_err(|error| error.to_string())?;
            let client: Arc<dyn TranslationProvider> =
                Arc::new(OpenAiCompatibleProvider::with_secret_store(
                    next_cfg.clone(),
                    self.secret_store.clone(),
                ));
            let mut guard = self.state.borrow_mut();
            guard.config = Some(next_cfg);
            guard.provider = Ok(client);
            drop(guard);
            self.notify_changed();
        }
        Ok(())
    }

    pub fn shortcuts(&self) -> ShortcutsConfig {
        self.state.borrow().shortcuts.clone()
    }

    pub fn set_shortcuts(&self, shortcuts: ShortcutsConfig) -> Result<(), String> {
        let normalized = shortcuts.normalized();
        config::save_shortcuts(&normalized).map_err(|error| error.to_string())?;
        self.state.borrow_mut().shortcuts = normalized;
        self.notify_changed();
        Ok(())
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
        let preset = preset_for_url(&cfg.base_url);
        if preset.id != "custom" {
            Some(format!("{} · {}", preset.short_label, cfg.model))
        } else {
            let host = cfg
                .base_url
                .trim_start_matches("https://")
                .trim_start_matches("http://");
            Some(format!("{} · {host}", cfg.model))
        }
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
        base_url: String,
        model: String,
        api_key_env: String,
        typed_api_key: &str,
    ) -> Result<SaveSettingsOutcome, String> {
        let draft = OpenAiCompatibleConfig {
            base_url,
            model,
            api_key_env,
            timeout_secs: self.timeout_secs(),
        };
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
            return Err("请填写 API Key 后再保存".to_owned());
        }

        let shortcuts = self.shortcuts();
        let config_doc = Config {
            provider: ProviderConfig::OpenAiCompatible(normalized.clone()),
            shortcuts,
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

    pub fn build_test_provider(
        &self,
        base_url: String,
        model: String,
        api_key_env: String,
        typed_api_key: &str,
    ) -> Result<Arc<dyn TranslationProvider>, String> {
        let draft = OpenAiCompatibleConfig {
            base_url,
            model,
            api_key_env,
            timeout_secs: self.timeout_secs(),
        };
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

/// Modal dialog presenting a 4x2 grid of AI provider brand logos, auto-filling
/// endpoint & model on click, plus API Key entry, test, and save.
#[derive(Clone)]
struct ProviderDialog {
    window: adw::Window,
    provider_handle: ProviderHandle,
    updating_fields: Rc<Cell<bool>>,
    selected_idx: Rc<Cell<usize>>,
    tile_buttons: Rc<Vec<gtk::Button>>,
    base_url_row: adw::EntryRow,
    model_row: adw::EntryRow,
    model_chips_box: gtk::Box,
    api_key_row: adw::PasswordEntryRow,
    env_var_name: Rc<RefCell<String>>,
    key_status_label: gtk::Label,
    clear_key_btn: gtk::Button,
    feedback_box: gtk::Box,
    feedback_spinner: gtk::Spinner,
    feedback_icon: gtk::Image,
    feedback_label: gtk::Label,
}

impl ProviderDialog {
    fn new(
        parent: &adw::ApplicationWindow,
        provider_handle: ProviderHandle,
        overlay: adw::ToastOverlay,
        on_saved: Rc<dyn Fn()>,
    ) -> Self {
        let window = adw::Window::builder()
            .transient_for(parent)
            .modal(true)
            .hide_on_close(true)
            .title("配置 AI 模型服务")
            .default_width(600)
            .default_height(575)
            .width_request(440)
            .build();

        let toolbar = adw::ToolbarView::new();
        toolbar.set_top_bar_style(adw::ToolbarStyle::Raised);
        let header = adw::HeaderBar::new();
        toolbar.add_top_bar(&header);

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .margin_top(16)
            .margin_bottom(18)
            .margin_start(20)
            .margin_end(20)
            .build();

        // 1. Provider Logo Grid
        let grid_title = gtk::Label::new(Some("选择服务厂商（点击自动带出接口信息）"));
        grid_title.set_xalign(0.0);
        grid_title.add_css_class("section-label");
        body.append(&grid_title);

        let logo_grid = gtk::Grid::builder()
            .column_spacing(10)
            .row_spacing(10)
            .column_homogeneous(true)
            .build();

        let mut tiles = Vec::with_capacity(PROVIDER_PRESETS.len());
        for (idx, preset) in PROVIDER_PRESETS.iter().enumerate() {
            let tile_inner = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(6)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .margin_top(6)
                .margin_bottom(6)
                .build();
            let logo = provider_logo_widget(preset.id, 34);
            tile_inner.append(&logo);

            let name_lbl = gtk::Label::new(Some(preset.short_label));
            name_lbl.add_css_class("caption");
            name_lbl.add_css_class("provider-tile-label");
            tile_inner.append(&name_lbl);

            let btn = gtk::Button::new();
            btn.set_child(Some(&tile_inner));
            btn.add_css_class("provider-tile");
            btn.set_tooltip_text(Some(preset.hint));

            logo_grid.attach(&btn, (idx % 4) as i32, (idx / 4) as i32, 1, 1);
            tiles.push(btn);
        }
        body.append(&logo_grid);

        // 2. Auto-filled Endpoint, Model & API Key Form
        let form_group = adw::PreferencesGroup::new();

        let base_url_row = adw::EntryRow::builder()
            .title("接口地址 (Base URL)")
            .build();
        form_group.add(&base_url_row);

        let model_row = adw::EntryRow::builder().title("模型名称 (Model)").build();
        form_group.add(&model_row);

        let api_key_row = adw::PasswordEntryRow::builder().title("API Key").build();
        form_group.add(&api_key_row);

        body.append(&form_group);

        // Quick-pick model chips + Keyring status bar
        let model_chips_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        body.append(&model_chips_box);

        let key_meta_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        let key_icon = gtk::Image::from_icon_name("channel-secure-symbolic");
        key_icon.add_css_class("dim-label");
        key_meta_row.append(&key_icon);

        let key_status_label = gtk::Label::new(None);
        key_status_label.set_xalign(0.0);
        key_status_label.set_hexpand(true);
        key_status_label.set_wrap(true);
        key_status_label.add_css_class("caption");
        key_status_label.add_css_class("dim-label");
        key_meta_row.append(&key_status_label);

        let clear_key_btn = gtk::Button::with_label("清除已存密钥");
        clear_key_btn.add_css_class("flat");
        clear_key_btn.add_css_class("destructive-action");
        clear_key_btn.set_visible(false);
        key_meta_row.append(&clear_key_btn);
        body.append(&key_meta_row);

        // Inline test feedback box
        let feedback_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        feedback_box.add_css_class("card");
        feedback_box.add_css_class("row-pad");

        let feedback_spinner = gtk::Spinner::new();
        feedback_spinner.set_visible(false);
        feedback_box.append(&feedback_spinner);

        let feedback_icon = gtk::Image::from_icon_name("emblem-ok-symbolic");
        feedback_icon.set_visible(false);
        feedback_box.append(&feedback_icon);

        let feedback_label = selectable_label(None);
        feedback_label.set_hexpand(true);
        feedback_label.add_css_class("caption");
        feedback_box.append(&feedback_label);
        body.append(&feedback_box);

        // Footer action buttons: Cancel, Test Connection, Save
        let actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .halign(gtk::Align::End)
            .margin_top(4)
            .build();

        let cancel_btn = gtk::Button::with_label("取消");
        actions.append(&cancel_btn);

        let test_btn = gtk::Button::new();
        test_btn.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("network-transmit-receive-symbolic")
                .label("测试连接")
                .build(),
        ));
        actions.append(&test_btn);

        let save_btn = gtk::Button::new();
        save_btn.set_child(Some(
            &adw::ButtonContent::builder()
                .icon_name("emblem-ok-symbolic")
                .label("保存")
                .build(),
        ));
        save_btn.add_css_class("suggested-action");
        actions.append(&save_btn);

        body.append(&actions);

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&body)
            .build();
        toolbar.set_content(Some(&scroll));
        window.set_content(Some(&toolbar));

        // Close modal on Escape
        let esc_ctrl = gtk::EventControllerKey::new();
        let win_weak = window.downgrade();
        esc_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                if let Some(w) = win_weak.upgrade() {
                    w.close();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(esc_ctrl);

        let tile_buttons = Rc::new(tiles);
        let updating_fields = Rc::new(Cell::new(false));
        let selected_idx = Rc::new(Cell::new(0_usize));
        let env_var_name = Rc::new(RefCell::new(
            PROVIDER_PRESETS[0].default_api_key_env.to_owned(),
        ));

        let dialog = Self {
            window: window.clone(),
            provider_handle: provider_handle.clone(),
            updating_fields: updating_fields.clone(),
            selected_idx: selected_idx.clone(),
            tile_buttons: tile_buttons.clone(),
            base_url_row: base_url_row.clone(),
            model_row: model_row.clone(),
            model_chips_box,
            api_key_row: api_key_row.clone(),
            env_var_name: env_var_name.clone(),
            key_status_label,
            clear_key_btn: clear_key_btn.clone(),
            feedback_box,
            feedback_spinner,
            feedback_icon,
            feedback_label,
        };

        for (idx, btn) in tile_buttons.iter().enumerate() {
            btn.connect_clicked({
                let dialog = dialog.clone();
                move |_| dialog.apply_preset_selection(idx)
            });
        }

        base_url_row.connect_changed({
            let dialog = dialog.clone();
            move |entry| {
                if dialog.updating_fields.get() {
                    return;
                }
                let matched = preset_index_for_url(&entry.text());
                dialog.highlight_tile(matched);
                if let Some(preset) = PROVIDER_PRESETS.get(matched) {
                    *dialog.env_var_name.borrow_mut() = preset.default_api_key_env.to_owned();
                    dialog.rebuild_model_chips(preset.suggested_models);
                    dialog.refresh_key_status();
                }
            }
        });

        cancel_btn.connect_clicked({
            let window = window.clone();
            move |_| window.close()
        });

        clear_key_btn.connect_clicked({
            let dialog = dialog.clone();
            let overlay = overlay.clone();
            move |_| match dialog.provider_handle.clear_keyring_key() {
                Ok(()) => {
                    dialog.api_key_row.set_text("");
                    dialog.refresh_key_status();
                    show_toast(&overlay, "已从系统密钥环清除 API Key");
                }
                Err(error) => dialog.show_error(&format!("清除密钥失败：{error}")),
            }
        });

        let (test_tx, test_rx) = async_channel::bounded::<TestOutcome>(8);
        let test_gen = Rc::new(Cell::new(0_u64));

        glib::spawn_future_local({
            let dialog = dialog.clone();
            let test_btn = test_btn.clone();
            let test_gen = test_gen.clone();
            async move {
                while let Ok(outcome) = test_rx.recv().await {
                    if outcome.generation != test_gen.get() {
                        continue;
                    }
                    test_btn.set_sensitive(true);
                    match outcome.result {
                        Ok(elapsed) => dialog.show_success(&format!(
                            "连接成功（耗时 {} ms），点击「保存」即可启用",
                            elapsed.as_millis()
                        )),
                        Err(error) => dialog.show_error(&localize_test_error(&error)),
                    }
                }
            }
        });

        test_btn.connect_clicked({
            let dialog = dialog.clone();
            let test_tx = test_tx.clone();
            let test_gen = test_gen.clone();
            move |btn| {
                let url = dialog.base_url_row.text().to_string();
                let model = dialog.model_row.text().to_string();
                let env_name = dialog.env_var_name.borrow().clone();
                let typed_key = dialog.api_key_row.text().to_string();
                let client = match dialog
                    .provider_handle
                    .build_test_provider(url, model, env_name, &typed_key)
                {
                    Ok(c) => c,
                    Err(err) => {
                        dialog.show_error(&err);
                        return;
                    }
                };
                let next = test_gen.get().saturating_add(1);
                test_gen.set(next);
                btn.set_sensitive(false);
                dialog.show_loading("正在验证接口地址、模型与密钥…");
                let tx = test_tx.clone();
                std::thread::spawn(move || {
                    let result = client.test_connection();
                    let _ = tx.send_blocking(TestOutcome {
                        generation: next,
                        result,
                    });
                });
            }
        });

        save_btn.connect_clicked({
            let dialog = dialog.clone();
            let overlay = overlay.clone();
            let on_saved = on_saved.clone();
            let test_gen = test_gen.clone();
            let test_btn = test_btn.clone();
            move |_| {
                test_gen.set(test_gen.get().saturating_add(1));
                test_btn.set_sensitive(true);

                let url = dialog.base_url_row.text().to_string();
                let model = dialog.model_row.text().to_string();
                let env_name = dialog.env_var_name.borrow().clone();
                let typed_key = dialog.api_key_row.text().to_string();
                match dialog
                    .provider_handle
                    .save_and_activate(url, model, env_name, &typed_key)
                {
                    Ok(SaveSettingsOutcome::Saved {
                        config_path,
                        key_warning,
                    }) => {
                        dialog.api_key_row.set_text("");
                        dialog.window.close();
                        if let Some(warn) = key_warning {
                            show_toast(&overlay, &warn);
                        } else {
                            show_toast(
                                &overlay,
                                &format!("AI 服务已就绪（已保存至 {}）", config_path.display()),
                            );
                        }
                        on_saved();
                    }
                    Err(error) => dialog.show_error(&error),
                }
            }
        });

        dialog
    }

    fn present_dialog(&self) {
        self.updating_fields.set(true);
        self.api_key_row.set_text("");
        if let Some(cfg) = self.provider_handle.current_config() {
            let idx = preset_index_for_url(&cfg.base_url);
            self.highlight_tile(idx);
            self.base_url_row.set_text(&cfg.base_url);
            self.model_row.set_text(&cfg.model);
            *self.env_var_name.borrow_mut() = cfg.api_key_env;
            if let Some(preset) = PROVIDER_PRESETS.get(idx) {
                self.rebuild_model_chips(preset.suggested_models);
            }
        } else {
            let first = &PROVIDER_PRESETS[0];
            self.highlight_tile(0);
            self.base_url_row.set_text(first.base_url);
            self.model_row.set_text(first.default_model);
            *self.env_var_name.borrow_mut() = first.default_api_key_env.to_owned();
            self.rebuild_model_chips(first.suggested_models);
        }
        self.updating_fields.set(false);
        self.hide_feedback();
        self.refresh_key_status();
        self.window.present();
        if !self.provider_handle.is_ready() {
            self.api_key_row.grab_focus();
        }
    }

    fn apply_preset_selection(&self, idx: usize) {
        let Some(preset) = PROVIDER_PRESETS.get(idx) else {
            return;
        };
        self.highlight_tile(idx);
        self.updating_fields.set(true);
        if preset.id != "custom" {
            self.base_url_row.set_text(preset.base_url);
            self.model_row.set_text(preset.default_model);
        } else {
            self.base_url_row.set_text("");
            self.model_row.set_text("");
        }
        *self.env_var_name.borrow_mut() = preset.default_api_key_env.to_owned();
        if let Some(placeholder) = preset.default_placeholder_key
            && self.api_key_row.text().trim().is_empty()
            && !self.provider_handle.has_keyring_key()
        {
            self.api_key_row.set_text(placeholder);
        }
        self.updating_fields.set(false);
        self.rebuild_model_chips(preset.suggested_models);
        self.hide_feedback();
        self.refresh_key_status();
        if preset.id == "custom" {
            self.base_url_row.grab_focus();
        } else {
            self.api_key_row.grab_focus();
        }
    }

    fn highlight_tile(&self, selected: usize) {
        self.selected_idx.set(selected);
        for (idx, btn) in self.tile_buttons.iter().enumerate() {
            if idx == selected {
                btn.add_css_class("provider-tile-selected");
            } else {
                btn.remove_css_class("provider-tile-selected");
            }
        }
    }

    fn rebuild_model_chips(&self, models: &[&'static str]) {
        while let Some(child) = self.model_chips_box.first_child() {
            self.model_chips_box.remove(&child);
        }
        if models.is_empty() {
            self.model_chips_box.set_visible(false);
            return;
        }
        let hint = gtk::Label::new(Some("常用模型："));
        hint.add_css_class("caption");
        hint.add_css_class("dim-label");
        self.model_chips_box.append(&hint);

        for &model_name in models {
            let chip = gtk::Button::with_label(model_name);
            chip.add_css_class("filter-chip");
            let model_row = self.model_row.clone();
            chip.connect_clicked(move |_| {
                model_row.set_text(model_name);
            });
            self.model_chips_box.append(&chip);
        }
        self.model_chips_box.set_visible(true);
    }

    fn refresh_key_status(&self) {
        let env_name = self.env_var_name.borrow().clone();
        match self.provider_handle.credential_status(&env_name) {
            CredentialStatus::KeyringSaved => {
                self.key_status_label
                    .set_text("系统密钥环中已加密保存密钥（上方留空则保持原密钥不变）");
                self.clear_key_btn.set_visible(true);
            }
            CredentialStatus::EnvVarSet(var) => {
                self.key_status_label.set_text(&format!(
                    "已检测到环境变量 {var}（可留空直接使用，或输入新密钥存入系统密钥环）"
                ));
                self.clear_key_btn.set_visible(false);
            }
            CredentialStatus::Missing => {
                self.key_status_label
                    .set_text("密钥将加密保存在系统密钥环（GNOME Keyring），不写入明文配置文件");
                self.clear_key_btn.set_visible(false);
            }
        }
    }

    fn hide_feedback(&self) {
        self.feedback_spinner.stop();
        self.feedback_box.set_visible(false);
    }

    fn show_loading(&self, msg: &str) {
        self.feedback_box.remove_css_class("error-card");
        self.feedback_box.remove_css_class("translation-card");
        self.feedback_icon.set_visible(false);
        self.feedback_spinner.set_visible(true);
        self.feedback_spinner.start();
        self.feedback_label.set_text(msg);
        self.feedback_box.set_visible(true);
    }

    fn show_success(&self, msg: &str) {
        self.feedback_spinner.stop();
        self.feedback_spinner.set_visible(false);
        self.feedback_box.remove_css_class("error-card");
        self.feedback_box.add_css_class("translation-card");
        self.feedback_icon.set_icon_name(Some("emblem-ok-symbolic"));
        self.feedback_icon.remove_css_class("error");
        self.feedback_icon.add_css_class("success");
        self.feedback_icon.set_visible(true);
        self.feedback_label.set_text(msg);
        self.feedback_box.set_visible(true);
    }

    fn show_error(&self, msg: &str) {
        self.feedback_spinner.stop();
        self.feedback_spinner.set_visible(false);
        self.feedback_box.remove_css_class("translation-card");
        self.feedback_box.add_css_class("error-card");
        self.feedback_icon
            .set_icon_name(Some("dialog-warning-symbolic"));
        self.feedback_icon.remove_css_class("success");
        self.feedback_icon.add_css_class("error");
        self.feedback_icon.set_visible(true);
        self.feedback_label.set_text(msg);
        self.feedback_box.set_visible(true);
    }
}

/// Main Settings page (`设置`) containing strictly:
/// 1. `API 请求配置` (Provider & Key modal launcher + Request Timeout)
/// 2. `快捷键配置` (Global GNOME trigger + In-window shortcuts)
#[derive(Clone)]
pub struct SettingsView {
    pub root: gtk::ScrolledWindow,
    provider_handle: ProviderHandle,
    overlay: adw::ToastOverlay,
    updating_timeout: Rc<Cell<bool>>,
    active_recording: Rc<Cell<Option<ShortcutSlot>>>,
    provider_logo: gtk::DrawingArea,
    provider_row: adw::ActionRow,
    status_pill: gtk::Label,
    configure_btn: gtk::Button,
    timeout_spin: gtk::SpinButton,
    provider_dialog: ProviderDialog,
    global_trigger_btn: gtk::Button,
    notebook_sc_btn: gtk::Button,
    save_word_sc_btn: gtk::Button,
    retry_sc_btn: gtk::Button,
    settings_sc_btn: gtk::Button,
}

impl SettingsView {
    pub fn new(
        window: &adw::ApplicationWindow,
        provider_handle: ProviderHandle,
        overlay: adw::ToastOverlay,
        on_provider_saved: Rc<dyn Fn()>,
    ) -> Self {
        let updating_timeout = Rc::new(Cell::new(false));
        let active_recording = Rc::new(Cell::new(None::<ShortcutSlot>));

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(22)
            .build();

        // =====================================================================
        // Group 1: API 请求配置
        // =====================================================================
        let api_group = adw::PreferencesGroup::builder()
            .title("API 请求配置")
            .description("选择模型厂商并配置 API Key；密钥加密存入系统密钥环，配置保存在 ~/.config/seltrans/config.toml")
            .build();

        let provider_row = adw::ActionRow::builder()
            .title("尚未配置 AI 模型服务")
            .subtitle("点击选择厂商并填写 API Key")
            .activatable(true)
            .build();

        let provider_logo = provider_logo_widget("unconfigured", 36);
        provider_row.add_prefix(&provider_logo);

        let status_pill = gtk::Label::new(Some("未配置"));
        status_pill.set_valign(gtk::Align::Center);
        status_pill.add_css_class("pill");
        provider_row.add_suffix(&status_pill);

        let configure_btn = gtk::Button::with_label("选择厂商…");
        configure_btn.set_valign(gtk::Align::Center);
        provider_row.add_suffix(&configure_btn);

        let chevron = gtk::Image::from_icon_name("go-next-symbolic");
        chevron.add_css_class("dim-label");
        provider_row.add_suffix(&chevron);

        api_group.add(&provider_row);

        let timeout_row = adw::ActionRow::builder()
            .title("API 请求超时")
            .subtitle("单次翻译与阅读分析请求的最大等待时间")
            .build();
        let timeout_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .valign(gtk::Align::Center)
            .build();
        let timeout_spin = gtk::SpinButton::with_range(5.0, 300.0, 5.0);
        timeout_spin.set_value(provider_handle.timeout_secs() as f64);
        timeout_box.append(&timeout_spin);
        let unit_lbl = gtk::Label::new(Some("秒"));
        unit_lbl.add_css_class("dim-label");
        timeout_box.append(&unit_lbl);
        timeout_row.add_suffix(&timeout_box);

        api_group.add(&timeout_row);
        content.append(&api_group);

        // =====================================================================
        // Group 2: 快捷键配置
        // =====================================================================
        let reset_shortcuts_btn = gtk::Button::with_label("恢复默认");
        reset_shortcuts_btn.add_css_class("flat");
        reset_shortcuts_btn.set_valign(gtk::Align::Center);

        let shortcuts_group = adw::PreferencesGroup::builder()
            .title("快捷键配置")
            .description("点击右侧快捷键按钮后直接按下新组合键即可修改（按 Esc 取消录制）")
            .header_suffix(&reset_shortcuts_btn)
            .build();

        let (global_row, global_trigger_btn) = build_shortcut_row(
            "全局划词触发",
            "在阅读的应用中选中英文后唤起分析窗口（由 GNOME 桌面管理）",
        );
        shortcuts_group.add(&global_row);

        let (nb_row, notebook_sc_btn) =
            build_shortcut_row("打开 / 关闭单词本", "在阅读结果页与个人单词本之间切换");
        shortcuts_group.add(&nb_row);

        let (save_row, save_word_sc_btn) = build_shortcut_row(
            "收藏 / 取消收藏单词",
            "在单词模式下快速收藏或取消收藏当前词汇",
        );
        shortcuts_group.add(&save_row);

        let (retry_row, retry_sc_btn) =
            build_shortcut_row("重新请求分析", "当前请求超时或失败时重新发起分析");
        shortcuts_group.add(&retry_row);

        let (settings_row, settings_sc_btn) =
            build_shortcut_row("打开 / 关闭设置", "在窗口内打开或退出当前设置页");
        shortcuts_group.add(&settings_row);

        content.append(&shortcuts_group);

        let root = clamped_scroll_page(&content);

        let provider_dialog = ProviderDialog::new(
            window,
            provider_handle.clone(),
            overlay.clone(),
            on_provider_saved,
        );

        let view = Self {
            root,
            provider_handle: provider_handle.clone(),
            overlay: overlay.clone(),
            updating_timeout: updating_timeout.clone(),
            active_recording: active_recording.clone(),
            provider_logo,
            provider_row: provider_row.clone(),
            status_pill,
            configure_btn: configure_btn.clone(),
            timeout_spin: timeout_spin.clone(),
            provider_dialog: provider_dialog.clone(),
            global_trigger_btn: global_trigger_btn.clone(),
            notebook_sc_btn: notebook_sc_btn.clone(),
            save_word_sc_btn: save_word_sc_btn.clone(),
            retry_sc_btn: retry_sc_btn.clone(),
            settings_sc_btn: settings_sc_btn.clone(),
        };

        provider_handle.add_on_change(Rc::new({
            let view = view.clone();
            move || view.refresh_summary()
        }));

        provider_row.connect_activated({
            let dialog = provider_dialog.clone();
            let view = view.clone();
            move |_| {
                view.cancel_recording();
                dialog.present_dialog();
            }
        });

        configure_btn.connect_clicked({
            let dialog = provider_dialog;
            let view = view.clone();
            move |_| {
                view.cancel_recording();
                dialog.present_dialog();
            }
        });

        timeout_spin.connect_value_changed({
            let view = view.clone();
            move |spin| {
                if view.updating_timeout.get() {
                    return;
                }
                let secs = spin.value().round().clamp(5.0, 300.0) as u64;
                if let Err(error) = view.provider_handle.set_timeout_secs(secs) {
                    show_toast(&view.overlay, &format!("保存超时时间失败：{error}"));
                }
            }
        });

        for (slot, btn) in [
            (ShortcutSlot::GlobalTrigger, &global_trigger_btn),
            (ShortcutSlot::ToggleNotebook, &notebook_sc_btn),
            (ShortcutSlot::SaveWord, &save_word_sc_btn),
            (ShortcutSlot::RetryAnalysis, &retry_sc_btn),
            (ShortcutSlot::OpenSettings, &settings_sc_btn),
        ] {
            btn.connect_clicked({
                let view = view.clone();
                move |_| view.begin_recording(slot)
            });
        }

        reset_shortcuts_btn.connect_clicked({
            let view = view.clone();
            move |_| {
                view.cancel_recording();
                let mut msg = "已恢复默认快捷键".to_owned();
                if let Err(err) = view
                    .provider_handle
                    .set_shortcuts(ShortcutsConfig::default())
                {
                    show_toast(&view.overlay, &format!("恢复快捷键失败：{err}"));
                    return;
                }
                if matches!(
                    read_gnome_trigger_binding(),
                    GnomeShortcutStatus::Bound(_) | GnomeShortcutStatus::Unbound
                ) && let Err(err) = write_gnome_trigger_binding(DEFAULT_GLOBAL_TRIGGER_ACCEL)
                {
                    msg = format!("窗口快捷键已恢复默认（全局快捷键：{err}）");
                }
                view.refresh_shortcuts_ui();
                show_toast(&view.overlay, &msg);
            }
        });

        view.populate_from_current();
        view
    }

    pub fn populate_from_current(&self) {
        self.cancel_recording();
        self.refresh_summary();
        self.refresh_shortcuts_ui();
    }

    pub fn open_provider_modal(&self) {
        self.cancel_recording();
        self.provider_dialog.present_dialog();
    }

    pub fn cancel_recording(&self) {
        if self.active_recording.take().is_some() {
            self.refresh_shortcuts_ui();
        }
    }

    /// Intercepts keypresses when a shortcut recorder slot is active.
    pub fn handle_recording_key(
        &self,
        key: gtk::gdk::Key,
        raw_mods: gtk::gdk::ModifierType,
    ) -> bool {
        let Some(slot) = self.active_recording.get() else {
            return false;
        };
        if is_modifier_only_key(key) {
            return true;
        }
        if key == gtk::gdk::Key::Escape {
            self.cancel_recording();
            return true;
        }

        let mods = clean_shortcut_modifiers(raw_mods);
        let lower_key = key.to_lower();
        let has_primary_mod = mods.intersects(
            gtk::gdk::ModifierType::CONTROL_MASK
                | gtk::gdk::ModifierType::ALT_MASK
                | gtk::gdk::ModifierType::SUPER_MASK,
        );
        if !has_primary_mod && !is_function_key(lower_key) {
            show_toast(
                &self.overlay,
                "请包含 Ctrl / Alt / Super 修饰键（或使用 F1–F12）",
            );
            return true;
        }

        let accel = gtk::accelerator_name(lower_key, mods).to_string();
        if is_reserved_shortcut(lower_key, mods) {
            show_toast(
                &self.overlay,
                "该快捷键为保留基础操作（复制 / 退出），请换用其他组合",
            );
            return true;
        }

        self.active_recording.set(None);
        match slot {
            ShortcutSlot::GlobalTrigger => match write_gnome_trigger_binding(&accel) {
                Ok(()) => {
                    show_toast(&self.overlay, "已更新 GNOME 全局划词触发快捷键");
                }
                Err(err) => {
                    show_toast(&self.overlay, &err);
                }
            },
            other => {
                let mut next = self.provider_handle.shortcuts();
                if let Some(conflict_name) = check_window_shortcut_conflict(&next, other, &accel) {
                    show_toast(
                        &self.overlay,
                        &format!("与「{conflict_name}」快捷键冲突，请换用其他组合"),
                    );
                    self.refresh_shortcuts_ui();
                    return true;
                }
                match other {
                    ShortcutSlot::ToggleNotebook => next.toggle_notebook = accel,
                    ShortcutSlot::SaveWord => next.save_word = accel,
                    ShortcutSlot::RetryAnalysis => next.retry_analysis = accel,
                    ShortcutSlot::OpenSettings => next.open_settings = accel,
                    ShortcutSlot::GlobalTrigger => unreachable!(),
                }
                match self.provider_handle.set_shortcuts(next) {
                    Ok(()) => show_toast(&self.overlay, "快捷键已更新并生效"),
                    Err(err) => show_toast(&self.overlay, &format!("保存快捷键失败：{err}")),
                }
            }
        }
        self.refresh_shortcuts_ui();
        true
    }

    fn begin_recording(&self, slot: ShortcutSlot) {
        if slot == ShortcutSlot::GlobalTrigger
            && read_gnome_trigger_binding() == GnomeShortcutStatus::UnsupportedDesktop
        {
            show_toast(
                &self.overlay,
                "当前会话未检测到 GNOME 快捷键服务，请在桌面设置中绑定 seltrans-trigger",
            );
            return;
        }
        self.refresh_shortcuts_ui();
        self.active_recording.set(Some(slot));
        let btn = self.button_for_slot(slot);
        set_recording_prompt(btn);
    }

    fn button_for_slot(&self, slot: ShortcutSlot) -> &gtk::Button {
        match slot {
            ShortcutSlot::GlobalTrigger => &self.global_trigger_btn,
            ShortcutSlot::ToggleNotebook => &self.notebook_sc_btn,
            ShortcutSlot::SaveWord => &self.save_word_sc_btn,
            ShortcutSlot::RetryAnalysis => &self.retry_sc_btn,
            ShortcutSlot::OpenSettings => &self.settings_sc_btn,
        }
    }

    fn refresh_summary(&self) {
        self.updating_timeout.set(true);
        self.timeout_spin
            .set_value(self.provider_handle.timeout_secs() as f64);
        self.updating_timeout.set(false);

        if let Some(cfg) = self.provider_handle.current_config() {
            let preset = preset_for_url(&cfg.base_url);
            set_logo_provider(&self.provider_logo, preset.id);
            self.provider_row.set_title(preset.label);
            self.provider_row
                .set_subtitle(&format!("{} · {}", cfg.model, cfg.base_url));
            self.configure_btn.set_label("配置…");

            if self.provider_handle.credential_status(&cfg.api_key_env) != CredentialStatus::Missing
            {
                self.status_pill.set_text("已就绪");
                self.status_pill.remove_css_class("pill-warm");
                self.status_pill.add_css_class("pill-tech");
                self.configure_btn.remove_css_class("suggested-action");
            } else {
                self.status_pill.set_text("缺密钥");
                self.status_pill.remove_css_class("pill-tech");
                self.status_pill.add_css_class("pill-warm");
                self.configure_btn.add_css_class("suggested-action");
            }
        } else {
            set_logo_provider(&self.provider_logo, "unconfigured");
            self.provider_row.set_title("尚未配置 AI 模型服务");
            self.provider_row
                .set_subtitle("点击选择厂商图标，自动带出接口信息并填写 API Key");
            self.status_pill.set_text("未配置");
            self.status_pill.remove_css_class("pill-tech");
            self.status_pill.add_css_class("pill-warm");
            self.configure_btn.set_label("选择厂商…");
            self.configure_btn.add_css_class("suggested-action");
        }
    }

    fn refresh_shortcuts_ui(&self) {
        match read_gnome_trigger_binding() {
            GnomeShortcutStatus::Bound(accel) => {
                set_keycap_content(&self.global_trigger_btn, &accel);
            }
            GnomeShortcutStatus::Unbound => {
                set_placeholder_content(&self.global_trigger_btn, "未绑定 · 点击设置");
            }
            GnomeShortcutStatus::UnsupportedDesktop => {
                set_placeholder_content(&self.global_trigger_btn, "由桌面环境管理");
            }
        }

        let sc = self.provider_handle.shortcuts();
        set_keycap_content(&self.notebook_sc_btn, &sc.toggle_notebook);
        set_keycap_content(&self.save_word_sc_btn, &sc.save_word);
        set_keycap_content(&self.retry_sc_btn, &sc.retry_analysis);
        set_keycap_content(&self.settings_sc_btn, &sc.open_settings);
    }
}

pub fn matches_accelerator(
    key: gtk::gdk::Key,
    raw_mods: gtk::gdk::ModifierType,
    accel: &str,
) -> bool {
    let Some((target_key, target_mods)) = gtk::accelerator_parse(accel) else {
        return false;
    };
    key.to_lower() == target_key.to_lower() && clean_shortcut_modifiers(raw_mods) == target_mods
}

fn clean_shortcut_modifiers(raw: gtk::gdk::ModifierType) -> gtk::gdk::ModifierType {
    raw & (gtk::gdk::ModifierType::CONTROL_MASK
        | gtk::gdk::ModifierType::ALT_MASK
        | gtk::gdk::ModifierType::SHIFT_MASK
        | gtk::gdk::ModifierType::SUPER_MASK)
}

fn is_modifier_only_key(key: gtk::gdk::Key) -> bool {
    matches!(
        key,
        gtk::gdk::Key::Shift_L
            | gtk::gdk::Key::Shift_R
            | gtk::gdk::Key::Control_L
            | gtk::gdk::Key::Control_R
            | gtk::gdk::Key::Alt_L
            | gtk::gdk::Key::Alt_R
            | gtk::gdk::Key::Meta_L
            | gtk::gdk::Key::Meta_R
            | gtk::gdk::Key::Super_L
            | gtk::gdk::Key::Super_R
            | gtk::gdk::Key::Hyper_L
            | gtk::gdk::Key::Hyper_R
            | gtk::gdk::Key::ISO_Level3_Shift
    )
}

fn is_function_key(key: gtk::gdk::Key) -> bool {
    matches!(
        key,
        gtk::gdk::Key::F1
            | gtk::gdk::Key::F2
            | gtk::gdk::Key::F3
            | gtk::gdk::Key::F4
            | gtk::gdk::Key::F5
            | gtk::gdk::Key::F6
            | gtk::gdk::Key::F7
            | gtk::gdk::Key::F8
            | gtk::gdk::Key::F9
            | gtk::gdk::Key::F10
            | gtk::gdk::Key::F11
            | gtk::gdk::Key::F12
    )
}

fn is_reserved_shortcut(key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
    mods == gtk::gdk::ModifierType::CONTROL_MASK
        && matches!(key, gtk::gdk::Key::c | gtk::gdk::Key::q)
}

fn check_window_shortcut_conflict(
    sc: &ShortcutsConfig,
    editing: ShortcutSlot,
    candidate: &str,
) -> Option<&'static str> {
    let entries = [
        (
            ShortcutSlot::ToggleNotebook,
            &sc.toggle_notebook,
            "打开 / 关闭单词本",
        ),
        (ShortcutSlot::SaveWord, &sc.save_word, "收藏 / 取消收藏单词"),
        (
            ShortcutSlot::RetryAnalysis,
            &sc.retry_analysis,
            "重新请求分析",
        ),
        (
            ShortcutSlot::OpenSettings,
            &sc.open_settings,
            "打开 / 关闭设置",
        ),
    ];
    for (slot, existing, title) in entries {
        if slot != editing && same_accelerator(existing, candidate) {
            return Some(title);
        }
    }
    None
}

fn same_accelerator(a: &str, b: &str) -> bool {
    match (gtk::accelerator_parse(a), gtk::accelerator_parse(b)) {
        (Some((ka, ma)), Some((kb, mb))) => ka.to_lower() == kb.to_lower() && ma == mb,
        _ => a.eq_ignore_ascii_case(b),
    }
}

fn build_shortcut_row(title: &str, subtitle: &str) -> (adw::ActionRow, gtk::Button) {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .activatable(true)
        .build();
    let btn = gtk::Button::new();
    btn.add_css_class("flat");
    btn.add_css_class("shortcut-recorder-btn");
    btn.set_valign(gtk::Align::Center);
    row.add_suffix(&btn);
    row.set_activatable_widget(Some(&btn));
    (row, btn)
}

fn set_keycap_content(btn: &gtk::Button, accel: &str) {
    btn.remove_css_class("recording-active");
    let parts = accelerator_keycap_tokens(accel);
    if parts.is_empty() {
        set_placeholder_content(btn, accel);
        return;
    }
    let container = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(4)
        .valign(gtk::Align::Center)
        .build();
    for part in parts {
        let cap = gtk::Label::new(Some(&part));
        cap.add_css_class("keycap");
        container.append(&cap);
    }
    btn.set_child(Some(&container));
}

fn set_placeholder_content(btn: &gtk::Button, text: &str) {
    btn.remove_css_class("recording-active");
    let lbl = gtk::Label::new(Some(text));
    lbl.add_css_class("caption");
    lbl.add_css_class("dim-label");
    btn.set_child(Some(&lbl));
}

fn set_recording_prompt(btn: &gtk::Button) {
    btn.add_css_class("recording-active");
    let lbl = gtk::Label::new(Some("请按下快捷键…"));
    lbl.add_css_class("caption");
    lbl.add_css_class("accent-label");
    btn.set_child(Some(&lbl));
}

pub fn accelerator_keycap_tokens(accel: &str) -> Vec<String> {
    let Some((key, mods)) = gtk::accelerator_parse(accel) else {
        return Vec::new();
    };
    let mut tokens = Vec::new();
    if mods.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
        tokens.push("Ctrl".to_owned());
    }
    if mods.contains(gtk::gdk::ModifierType::ALT_MASK) {
        tokens.push("Alt".to_owned());
    }
    if mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
        tokens.push("Shift".to_owned());
    }
    if mods.contains(gtk::gdk::ModifierType::SUPER_MASK) {
        tokens.push("Super".to_owned());
    }
    let key_label = match key {
        gtk::gdk::Key::comma => ",".to_owned(),
        gtk::gdk::Key::period => ".".to_owned(),
        gtk::gdk::Key::slash => "/".to_owned(),
        gtk::gdk::Key::semicolon => ";".to_owned(),
        gtk::gdk::Key::space => "Space".to_owned(),
        other => {
            let label = gtk::accelerator_get_label(other, gtk::gdk::ModifierType::empty());
            if label.is_empty() {
                other.name().map(|s| s.to_uppercase()).unwrap_or_default()
            } else {
                label.to_string()
            }
        }
    };
    if !key_label.is_empty() {
        tokens.push(key_label);
    }
    tokens
}

// =========================================================================
// GNOME Custom Keybinding Integration (no custom hotkey daemon; GNOME owns
// global shortcuts per ADR 0001)
// =========================================================================

fn gnome_schemas_available() -> bool {
    let Some(source) = gio::SettingsSchemaSource::default() else {
        return false;
    };
    source.lookup(MEDIA_KEYS_SCHEMA, true).is_some()
        && source.lookup(CUSTOM_KEYBINDING_SCHEMA, true).is_some()
}

fn is_seltrans_trigger_command(cmd: &str) -> bool {
    let unquoted = cmd.trim().trim_matches('"').trim_matches('\'');
    let first_token = unquoted.split_whitespace().next().unwrap_or("");
    first_token.ends_with("/seltrans-trigger") || first_token == "seltrans-trigger"
}

fn resolve_trigger_executable() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("seltrans-trigger");
        if sibling.is_file() {
            return sibling.to_string_lossy().into_owned();
        }
    }
    "/usr/bin/seltrans-trigger".to_owned()
}

fn read_gnome_trigger_binding() -> GnomeShortcutStatus {
    if !gnome_schemas_available() {
        return GnomeShortcutStatus::UnsupportedDesktop;
    }
    let media_keys = gio::Settings::new(MEDIA_KEYS_SCHEMA);
    let paths = media_keys.strv("custom-keybindings");
    for path in &paths {
        let entry = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, path.as_str());
        let cmd = entry.string("command");
        if is_seltrans_trigger_command(&cmd) {
            let binding = entry.string("binding");
            if binding.trim().is_empty() {
                return GnomeShortcutStatus::Unbound;
            }
            return GnomeShortcutStatus::Bound(binding.to_string());
        }
    }
    GnomeShortcutStatus::Unbound
}

fn write_gnome_trigger_binding(accel: &str) -> Result<(), String> {
    if !gnome_schemas_available() {
        return Err("当前桌面不支持 GNOME 自定义快捷键配置".to_owned());
    }
    let media_keys = gio::Settings::new(MEDIA_KEYS_SCHEMA);
    let existing_paths = media_keys.strv("custom-keybindings");

    let mut target_path: Option<String> = None;
    for path in &existing_paths {
        let entry = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, path.as_str());
        let cmd = entry.string("command");
        if is_seltrans_trigger_command(&cmd) {
            target_path = Some(path.to_string());
        } else {
            let other_binding = entry.string("binding");
            if !other_binding.is_empty() && same_accelerator(&other_binding, accel) {
                let other_name = entry.string("name");
                return Err(format!(
                    "组合键已被系统自定义快捷键「{other_name}」占用，请换用其他快捷键"
                ));
            }
        }
    }

    if let Some(path) = target_path {
        let entry = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, &path);
        entry
            .set_string("binding", accel)
            .map_err(|e| format!("写入 GNOME 快捷键失败：{e}"))?;
    } else {
        let entry = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, SELTRANS_KEYBINDING_PATH);
        entry
            .set_string("name", "Seltrans")
            .map_err(|e| format!("设置快捷键名称失败：{e}"))?;
        entry
            .set_string("command", &resolve_trigger_executable())
            .map_err(|e| format!("设置触发器路径失败：{e}"))?;
        entry
            .set_string("binding", accel)
            .map_err(|e| format!("写入快捷键绑定失败：{e}"))?;

        let mut updated: Vec<String> = existing_paths.iter().map(ToString::to_string).collect();
        if !updated.iter().any(|p| p == SELTRANS_KEYBINDING_PATH) {
            updated.push(SELTRANS_KEYBINDING_PATH.to_owned());
            let str_refs: Vec<&str> = updated.iter().map(String::as_str).collect();
            media_keys
                .set_strv("custom-keybindings", str_refs)
                .map_err(|e| format!("注册 GNOME 自定义快捷键列表失败：{e}"))?;
        }
    }
    gio::Settings::sync();
    Ok(())
}

fn localize_config_validation_error(reason: &str) -> String {
    if reason.contains("base_url must not be empty") {
        "请填写接口地址（例如 https://api.deepseek.com/v1）".to_owned()
    } else if reason.contains("http:// or https://") {
        "接口地址必须以 https:// 或 http:// 开头".to_owned()
    } else if reason.contains("model must not be empty") {
        "请填写模型名称（例如 deepseek-chat）".to_owned()
    } else {
        format!("配置内容有误：{reason}")
    }
}

fn localize_test_error(error: &ProviderError) -> String {
    match error {
        ProviderError::MissingApiKey { .. } => "请先填写 API Key 再测试连接".to_owned(),
        ProviderError::Auth { status } => {
            format!("密钥验证失败（HTTP {status}）：请检查 API Key 是否正确或是否具有该模型权限")
        }
        ProviderError::Timeout { after_secs } => {
            format!("连接超时（{after_secs} 秒未响应）：请检查接口地址或网络连接")
        }
        ProviderError::RateLimited => {
            "接口触发限流（HTTP 429），说明地址与密钥已连通，请稍后重试".to_owned()
        }
        ProviderError::Network(reason) => format!("无法连接接口地址：{reason}"),
        ProviderError::MalformedResponse(reason) => {
            format!("返回格式异常：{reason}（请确认接口地址包含 /v1 等兼容路径）")
        }
        ProviderError::Api { status, message } => {
            format!("服务返回错误（HTTP {status}）：{message}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_trigger_commands_and_localizes_errors() {
        assert!(is_seltrans_trigger_command("/usr/bin/seltrans-trigger"));
        assert!(is_seltrans_trigger_command(
            "\"/home/user/seltrans/target/release/seltrans-trigger\""
        ));
        assert!(!is_seltrans_trigger_command("/usr/bin/seltrans"));

        assert!(
            localize_config_validation_error("base_url must not be empty").contains("接口地址")
        );
        assert!(localize_test_error(&ProviderError::Auth { status: 401 }).contains("401"));
    }
}
