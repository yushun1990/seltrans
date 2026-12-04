//! Configuration loaded from `$XDG_CONFIG_HOME/seltrans/config.toml`
//! (fallback `~/.config/seltrans/config.toml`). API keys live in the OS secret
//! store (GNOME Keyring) or environment variables and are never stored in
//! `config.toml` itself.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const OPENAI_COMPATIBLE_PROVIDER: &str = "openai-compatible";
pub const DEFAULT_API_KEY_ENV: &str = "SELTRANS_API_KEY";
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;

pub const DEFAULT_GLOBAL_TRIGGER_ACCEL: &str = "<Alt>q";
pub const DEFAULT_TOGGLE_NOTEBOOK_ACCEL: &str = "<Control>b";
pub const DEFAULT_SAVE_WORD_ACCEL: &str = "<Control>s";
pub const DEFAULT_RETRY_ANALYSIS_ACCEL: &str = "<Control>r";
pub const DEFAULT_OPEN_SETTINGS_ACCEL: &str = "<Control>comma";

/// Built-in provider preset metadata for the provider logo grid dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub short_label: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub suggested_models: &'static [&'static str],
    pub default_api_key_env: &'static str,
    pub default_placeholder_key: Option<&'static str>,
    pub hint: &'static str,
}

pub const PROVIDER_PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "deepseek",
        label: "DeepSeek",
        short_label: "DeepSeek",
        base_url: "https://api.deepseek.com/v1",
        default_model: "deepseek-chat",
        suggested_models: &["deepseek-chat", "deepseek-reasoner"],
        default_api_key_env: "DEEPSEEK_API_KEY",
        default_placeholder_key: None,
        hint: "高性价比，适合英文技术阅读分析",
    },
    ProviderPreset {
        id: "openai",
        label: "OpenAI",
        short_label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        default_model: "gpt-4o-mini",
        suggested_models: &["gpt-4o-mini", "gpt-4.1-mini", "gpt-4o"],
        default_api_key_env: "OPENAI_API_KEY",
        default_placeholder_key: None,
        hint: "OpenAI 官方接口",
    },
    ProviderPreset {
        id: "qwen",
        label: "通义千问 (Qwen)",
        short_label: "通义千问",
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        default_model: "qwen-plus",
        suggested_models: &["qwen-plus", "qwen-turbo", "qwen-max"],
        default_api_key_env: "DASHSCOPE_API_KEY",
        default_placeholder_key: None,
        hint: "阿里云百炼 OpenAI 兼容接口",
    },
    ProviderPreset {
        id: "siliconflow",
        label: "硅基流动 (SiliconFlow)",
        short_label: "硅基流动",
        base_url: "https://api.siliconflow.cn/v1",
        default_model: "deepseek-ai/DeepSeek-V3",
        suggested_models: &["deepseek-ai/DeepSeek-V3", "Qwen/Qwen2.5-72B-Instruct"],
        default_api_key_env: "SILICONFLOW_API_KEY",
        default_placeholder_key: None,
        hint: "聚合多种主流开源大模型接口",
    },
    ProviderPreset {
        id: "kimi",
        label: "Kimi (Moonshot)",
        short_label: "Kimi",
        base_url: "https://api.moonshot.cn/v1",
        default_model: "moonshot-v1-8k",
        suggested_models: &["moonshot-v1-8k", "kimi-k2-0711-preview"],
        default_api_key_env: "MOONSHOT_API_KEY",
        default_placeholder_key: None,
        hint: "月之暗面 Moonshot 官方接口",
    },
    ProviderPreset {
        id: "zhipu",
        label: "智谱 GLM",
        short_label: "智谱 GLM",
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        default_model: "glm-4-flash",
        suggested_models: &["glm-4-flash", "glm-4-plus"],
        default_api_key_env: "ZHIPU_API_KEY",
        default_placeholder_key: None,
        hint: "智谱开放平台 OpenAI 兼容接口",
    },
    ProviderPreset {
        id: "ollama",
        label: "Ollama（本地）",
        short_label: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "qwen2.5:7b",
        suggested_models: &["qwen2.5:7b", "llama3.1:8b"],
        default_api_key_env: "SELTRANS_API_KEY",
        default_placeholder_key: Some("ollama"),
        hint: "本地模型免云端密钥（默认填入占位符 ollama）",
    },
    ProviderPreset {
        id: "custom",
        label: "自定义兼容服务",
        short_label: "自定义",
        base_url: "",
        default_model: "",
        suggested_models: &[],
        default_api_key_env: DEFAULT_API_KEY_ENV,
        default_placeholder_key: None,
        hint: "任意兼容 /chat/completions 的服务地址",
    },
];

pub fn preset_index_for_url(base_url: &str) -> usize {
    let normalized = base_url.trim().trim_end_matches('/');
    PROVIDER_PRESETS
        .iter()
        .position(|preset| !preset.base_url.is_empty() && preset.base_url == normalized)
        .unwrap_or(PROVIDER_PRESETS.len() - 1)
}

pub fn preset_for_url(base_url: &str) -> &'static ProviderPreset {
    &PROVIDER_PRESETS[preset_index_for_url(base_url)]
}

/// In-window keyboard shortcut bindings stored in `[shortcuts]`.
/// Global trigger (`Alt+Q`) remains owned by GNOME Desktop custom keybindings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShortcutsConfig {
    pub toggle_notebook: String,
    pub save_word: String,
    pub retry_analysis: String,
    pub open_settings: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            toggle_notebook: DEFAULT_TOGGLE_NOTEBOOK_ACCEL.to_owned(),
            save_word: DEFAULT_SAVE_WORD_ACCEL.to_owned(),
            retry_analysis: DEFAULT_RETRY_ANALYSIS_ACCEL.to_owned(),
            open_settings: DEFAULT_OPEN_SETTINGS_ACCEL.to_owned(),
        }
    }
}

impl ShortcutsConfig {
    pub fn normalized(&self) -> Self {
        fn clean(val: &str, fallback: &str) -> String {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                fallback.to_owned()
            } else {
                trimmed.to_owned()
            }
        }
        Self {
            toggle_notebook: clean(&self.toggle_notebook, DEFAULT_TOGGLE_NOTEBOOK_ACCEL),
            save_word: clean(&self.save_word, DEFAULT_SAVE_WORD_ACCEL),
            retry_analysis: clean(&self.retry_analysis, DEFAULT_RETRY_ANALYSIS_ACCEL),
            open_settings: clean(&self.open_settings, DEFAULT_OPEN_SETTINGS_ACCEL),
        }
    }
}

/// The application configuration. Only the OpenAI-compatible HTTP dialect
/// exists so far; more providers must be added behind the same `provider` key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub provider: ProviderConfig,
    pub shortcuts: ShortcutsConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderConfig {
    OpenAiCompatible(OpenAiCompatibleConfig),
}

impl ProviderConfig {
    pub fn name(&self) -> &'static str {
        match self {
            Self::OpenAiCompatible(_) => OPENAI_COMPATIBLE_PROVIDER,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAiCompatibleConfig {
    /// API root without a trailing slash, for example `https://host/v1` or `.../v4`.
    pub base_url: String,
    pub model: String,
    /// Fallback environment variable the resident reads the API key from when
    /// no key is stored in the OS secret store.
    pub api_key_env: String,
    pub timeout_secs: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    NotFound(PathBuf),
    ReadFailed(PathBuf, String),
    WriteFailed(PathBuf, String),
    Invalid { path: PathBuf, reason: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(
                f,
                "未找到配置文件 {}；可点击「配置 AI 服务」向导自动创建",
                path.display()
            ),
            Self::ReadFailed(path, error) => {
                write!(f, "无法读取配置文件 {}: {error}", path.display())
            }
            Self::WriteFailed(path, error) => {
                write!(f, "无法写入配置文件 {}: {error}", path.display())
            }
            Self::Invalid { path, reason } => {
                write!(f, "配置文件 {} 内容无效：{reason}", path.display())
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Resolves and loads the user's configuration. A missing file is reported
/// as an error rather than silently defaulting to a remote endpoint.
pub fn load() -> Result<Config, ConfigError> {
    load_from(config_path())
}

pub fn load_from(path: PathBuf) -> Result<Config, ConfigError> {
    if !path.exists() {
        return Err(ConfigError::NotFound(path));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|error| ConfigError::ReadFailed(path.clone(), error.to_string()))?;
    parse(&raw).map_err(|reason| ConfigError::Invalid { path, reason })
}

/// Loads `[shortcuts]` leniently even when `[providers]` has not been
/// configured yet, falling back to default bindings on any error.
pub fn load_shortcuts() -> ShortcutsConfig {
    load_shortcuts_from(&config_path())
}

pub fn load_shortcuts_from(path: &Path) -> ShortcutsConfig {
    #[derive(serde::Deserialize, Default)]
    struct PartialDoc {
        #[serde(default)]
        shortcuts: ShortcutsConfig,
    }

    let Ok(raw) = fs::read_to_string(path) else {
        return ShortcutsConfig::default();
    };
    toml::from_str::<PartialDoc>(&raw)
        .map(|doc| doc.shortcuts.normalized())
        .unwrap_or_default()
}

/// Validates and atomically writes the full configuration to `config_path()`,
/// creating `~/.config/seltrans` automatically when absent.
pub fn save(config: &Config) -> Result<PathBuf, ConfigError> {
    let path = config_path();
    save_to(&path, config)?;
    Ok(path)
}

pub fn save_to(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let normalized = normalize_config(config).map_err(|reason| ConfigError::Invalid {
        path: path.to_path_buf(),
        reason,
    })?;
    let serialized = format_toml(&normalized).map_err(|reason| ConfigError::Invalid {
        path: path.to_path_buf(),
        reason,
    })?;
    atomic_write(path, &serialized)
}

/// Saves `[shortcuts]` while preserving any existing `[providers]` section in
/// `config.toml`, or writes a shortcuts-only file if no provider is configured yet.
pub fn save_shortcuts(shortcuts: &ShortcutsConfig) -> Result<PathBuf, ConfigError> {
    let path = config_path();
    save_shortcuts_to(&path, shortcuts)?;
    Ok(path)
}

pub fn save_shortcuts_to(path: &Path, shortcuts: &ShortcutsConfig) -> Result<(), ConfigError> {
    let normalized = shortcuts.normalized();
    if let Ok(mut existing) = load_from(path.to_path_buf()) {
        existing.shortcuts = normalized;
        return save_to(path, &existing);
    }

    #[derive(serde::Serialize)]
    struct ShortcutsOnlyDoc<'a> {
        shortcuts: &'a ShortcutsConfig,
    }

    let body = toml::to_string_pretty(&ShortcutsOnlyDoc {
        shortcuts: &normalized,
    })
    .map_err(|error| ConfigError::Invalid {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    let content = format!(
        "# Seltrans 配置文件\n\
         # API 密钥保存在系统密钥环（GNOME Keyring）或环境变量中，请勿在此写入明文密钥。\n\n\
         {body}"
    );
    atomic_write(path, &content)
}

fn atomic_write(path: &Path, serialized: &str) -> Result<(), ConfigError> {
    let parent = path.parent().ok_or_else(|| {
        ConfigError::WriteFailed(
            path.to_path_buf(),
            "configuration path has no parent directory".to_owned(),
        )
    })?;
    let parent_existed = parent.exists();
    fs::create_dir_all(parent)
        .map_err(|error| ConfigError::WriteFailed(path.to_path_buf(), error.to_string()))?;
    if !parent_existed {
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config.toml");
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp_path)?;
        file.write_all(serialized.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)
    })();

    if let Err(error) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ConfigError::WriteFailed(
            path.to_path_buf(),
            error.to_string(),
        ));
    }
    Ok(())
}

pub fn normalize_openai_config(
    raw: OpenAiCompatibleConfig,
) -> Result<OpenAiCompatibleConfig, String> {
    let base_url = raw.base_url.trim().trim_end_matches('/').to_owned();
    if base_url.is_empty() {
        return Err("base_url must not be empty".to_owned());
    }
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        return Err("base_url must start with http:// or https://".to_owned());
    }
    let model = raw.model.trim().to_owned();
    if model.is_empty() {
        return Err("model must not be empty".to_owned());
    }
    let api_key_env = if raw.api_key_env.trim().is_empty() {
        DEFAULT_API_KEY_ENV.to_owned()
    } else {
        raw.api_key_env.trim().to_owned()
    };
    if !is_valid_env_var_name(&api_key_env) {
        return Err(
            "api_key_env must contain only ASCII letters, digits, or underscores".to_owned(),
        );
    }
    if raw.timeout_secs == 0 {
        return Err("timeout_secs must be greater than zero".to_owned());
    }
    Ok(OpenAiCompatibleConfig {
        base_url,
        model,
        api_key_env,
        timeout_secs: raw.timeout_secs,
    })
}

fn normalize_config(config: &Config) -> Result<Config, String> {
    match &config.provider {
        ProviderConfig::OpenAiCompatible(openai) => Ok(Config {
            provider: ProviderConfig::OpenAiCompatible(normalize_openai_config(openai.clone())?),
            shortcuts: config.shortcuts.normalized(),
        }),
    }
}

fn is_valid_env_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn format_toml(config: &Config) -> Result<String, String> {
    #[derive(serde::Serialize)]
    struct SerializedConfig<'a> {
        provider: &'a str,
        providers: SerializedProviders<'a>,
        shortcuts: &'a ShortcutsConfig,
    }

    #[derive(serde::Serialize)]
    struct SerializedProviders<'a> {
        #[serde(rename = "openai-compatible")]
        openai_compatible: SerializedOpenAiCompatible<'a>,
    }

    #[derive(serde::Serialize)]
    struct SerializedOpenAiCompatible<'a> {
        base_url: &'a str,
        model: &'a str,
        api_key_env: &'a str,
        timeout_secs: u64,
    }

    let ProviderConfig::OpenAiCompatible(openai) = &config.provider;
    let doc = SerializedConfig {
        provider: OPENAI_COMPATIBLE_PROVIDER,
        providers: SerializedProviders {
            openai_compatible: SerializedOpenAiCompatible {
                base_url: &openai.base_url,
                model: &openai.model,
                api_key_env: &openai.api_key_env,
                timeout_secs: openai.timeout_secs,
            },
        },
        shortcuts: &config.shortcuts,
    };
    let body = toml::to_string_pretty(&doc).map_err(|error| error.to_string())?;
    Ok(format!(
        "# Seltrans 配置文件\n\
         # API 密钥保存在系统密钥环（GNOME Keyring）或由 api_key_env 指定的环境变量提供，请勿在此写入明文密钥。\n\n\
         {body}"
    ))
}

fn parse(raw: &str) -> Result<Config, String> {
    #[derive(serde::Deserialize)]
    struct RawConfig {
        provider: Option<String>,
        #[serde(default)]
        providers: RawProviders,
        #[serde(default)]
        shortcuts: ShortcutsConfig,
    }

    #[derive(serde::Deserialize, Default)]
    struct RawProviders {
        #[serde(rename = "openai-compatible")]
        openai_compatible: Option<RawOpenAiCompatible>,
    }

    #[derive(serde::Deserialize)]
    struct RawOpenAiCompatible {
        base_url: String,
        model: String,
        api_key_env: Option<String>,
        timeout_secs: Option<u64>,
    }

    let raw: RawConfig = toml::from_str(raw).map_err(|error| format!("TOML syntax: {error}"))?;
    let provider_name = raw
        .provider
        .as_deref()
        .unwrap_or(OPENAI_COMPATIBLE_PROVIDER);
    if provider_name != OPENAI_COMPATIBLE_PROVIDER {
        return Err(format!(
            "unknown provider '{provider_name}'; only '{OPENAI_COMPATIBLE_PROVIDER}' is supported"
        ));
    }

    let section = raw
        .providers
        .openai_compatible
        .ok_or_else(|| format!("missing [providers.{OPENAI_COMPATIBLE_PROVIDER}] section"))?;

    let normalized = normalize_openai_config(OpenAiCompatibleConfig {
        base_url: section.base_url,
        model: section.model,
        api_key_env: section.api_key_env.unwrap_or_default(),
        timeout_secs: section.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS),
    })?;

    Ok(Config {
        provider: ProviderConfig::OpenAiCompatible(normalized),
        shortcuts: raw.shortcuts.normalized(),
    })
}

/// `$XDG_CONFIG_HOME/seltrans/config.toml`, falling back to
/// `~/.config/seltrans/config.toml`.
pub fn config_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
    {
        dir.join("seltrans").join("config.toml")
    } else {
        home_config_directory().join("seltrans").join("config.toml")
    }
}

fn home_config_directory() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
        PathBuf::from(home).join(".config")
    } else {
        Path::new("/tmp").to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn openai_section(extra: &str) -> String {
        format!(
            "[providers.openai-compatible]\nbase_url = \"https://api.example.com/v1\"\nmodel = \"test-model\"\n{extra}"
        )
    }

    #[test]
    fn parses_minimal_config_with_defaults() {
        let config = parse(&openai_section("")).unwrap();
        let ProviderConfig::OpenAiCompatible(openai) = config.provider;
        assert_eq!(openai.base_url, "https://api.example.com/v1");
        assert_eq!(openai.model, "test-model");
        assert_eq!(openai.api_key_env, "SELTRANS_API_KEY");
        assert_eq!(openai.timeout_secs, DEFAULT_TIMEOUT_SECS);
        assert_eq!(config.shortcuts, ShortcutsConfig::default());
    }

    #[test]
    fn normalizes_trailing_slash_and_reads_overrides() {
        let raw = openai_section("api_key_env = \"MY_KEY\"\ntimeout_secs = 5\n")
            .replace("https://api.example.com/v1", "https://api.example.com/v1/");
        let config = parse(&raw).unwrap();
        let ProviderConfig::OpenAiCompatible(openai) = config.provider;
        assert_eq!(openai.base_url, "https://api.example.com/v1");
        assert_eq!(openai.api_key_env, "MY_KEY");
        assert_eq!(openai.timeout_secs, 5);
    }

    #[test]
    fn rejects_unknown_provider_and_broken_sections() {
        assert!(
            parse("provider = \"magical\"\n")
                .unwrap_err()
                .contains("unknown provider")
        );
        assert!(parse("").unwrap_err().contains("missing"));
        assert!(parse(&openai_section("")).is_ok());
        let no_url = "[providers.openai-compatible]\nmodel = \"m\"\n";
        assert!(parse(no_url).unwrap_err().contains("base_url"));
        let bad_url = openai_section("").replace("https://api.example.com/v1", "ftp://example.com");
        assert!(parse(&bad_url).unwrap_err().contains("http"));
        let bad_env = openai_section("api_key_env = \"123-BAD\"\n");
        assert!(parse(&bad_env).unwrap_err().contains("api_key_env"));
    }

    #[test]
    fn load_from_reports_missing_file_and_invalid_toml() {
        let missing = load_from(PathBuf::from("/nonexistent/seltrans/config.toml"));
        assert!(matches!(missing, Err(ConfigError::NotFound(_))));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "not toml {{{").unwrap();
        match load_from(path.clone()) {
            Err(ConfigError::Invalid { path: bad, .. }) => assert_eq!(bad, path),
            other => panic!("expected invalid config, got {other:?}"),
        }
    }

    #[test]
    fn save_to_and_save_shortcuts_round_trip_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let nested_path = dir.path().join("seltrans").join("config.toml");

        // Shortcuts can be saved even before an API provider is configured.
        let custom_shortcuts = ShortcutsConfig {
            toggle_notebook: "<Alt>b".to_owned(),
            ..ShortcutsConfig::default()
        };
        save_shortcuts_to(&nested_path, &custom_shortcuts).unwrap();
        assert_eq!(load_shortcuts_from(&nested_path), custom_shortcuts);
        assert!(load_from(nested_path.clone()).is_err());

        // Saving full config preserves both provider and shortcuts.
        let full = Config {
            provider: ProviderConfig::OpenAiCompatible(OpenAiCompatibleConfig {
                base_url: "https://api.deepseek.com/v1/".to_owned(),
                model: " deepseek-chat ".to_owned(),
                api_key_env: "DEEPSEEK_API_KEY".to_owned(),
                timeout_secs: 45,
            }),
            shortcuts: custom_shortcuts.clone(),
        };
        save_to(&nested_path, &full).unwrap();

        let loaded = load_from(nested_path.clone()).unwrap();
        let ProviderConfig::OpenAiCompatible(openai) = loaded.provider;
        assert_eq!(openai.base_url, "https://api.deepseek.com/v1");
        assert_eq!(openai.model, "deepseek-chat");
        assert_eq!(openai.timeout_secs, 45);
        assert_eq!(loaded.shortcuts, custom_shortcuts);

        let mode = fs::metadata(&nested_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(preset_index_for_url(&openai.base_url), 0);
        assert_eq!(
            preset_index_for_url("https://custom.example.org/v1"),
            PROVIDER_PRESETS.len() - 1
        );
    }
}
