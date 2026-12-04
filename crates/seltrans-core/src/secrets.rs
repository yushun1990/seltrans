//! OS secret-store boundary for provider API keys.
//!
//! Seltrans never writes plaintext API keys to `config.toml` or `vocabulary.db`.
//! On Fedora / GNOME desktops, keys configured through the GUI are stored in
//! the Freedesktop Secret Service (GNOME Keyring) via `secret-tool` over stdin
//! so secrets never appear in command-line arguments or configuration files.

use std::fmt;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, RwLock};

pub const SECRET_APPLICATION_ID: &str = "io.github.yushun1990.seltrans";
pub const SECRET_SERVICE_OPENAI: &str = "openai-compatible";
const SECRET_LABEL: &str = "Seltrans AI Provider API Key";
const MAX_SECRET_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    EmptySecret,
    ToolUnavailable(String),
    BackendFailed(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySecret => f.write_str("API key must not be empty"),
            Self::ToolUnavailable(reason) => write!(
                f,
                "cannot run secret-tool ({reason}); install libsecret / gnome-keyring or provide the API key via environment variable"
            ),
            Self::BackendFailed(reason) => {
                write!(f, "system keyring operation failed: {reason}")
            }
        }
    }
}

impl std::error::Error for SecretError {}

pub trait SecretStore: Send + Sync {
    fn load_api_key(&self) -> Result<Option<String>, SecretError>;
    fn store_api_key(&self, api_key: &str) -> Result<(), SecretError>;
    fn clear_api_key(&self) -> Result<(), SecretError>;
}

/// Stores and retrieves the API key in GNOME Keyring / Freedesktop Secret
/// Service using `secret-tool`. Secrets are piped via stdin, never argv.
#[derive(Debug, Clone)]
pub struct KeyringSecretStore {
    program: PathBuf,
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyringSecretStore {
    pub fn new() -> Self {
        Self {
            program: PathBuf::from("secret-tool"),
        }
    }

    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }
}

impl SecretStore for KeyringSecretStore {
    fn load_api_key(&self) -> Result<Option<String>, SecretError> {
        let mut child = Command::new(&self.program)
            .args([
                "lookup",
                "application",
                SECRET_APPLICATION_ID,
                "service",
                SECRET_SERVICE_OPENAI,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| SecretError::ToolUnavailable(error.to_string()))?;

        let mut stdout = Vec::new();
        let read_res = child
            .stdout
            .take()
            .expect("stdout was piped")
            .take((MAX_SECRET_BYTES + 1) as u64)
            .read_to_end(&mut stdout);
        let mut stderr = child.stderr.take().expect("stderr was piped");

        if let Err(error) = read_res {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SecretError::BackendFailed(error.to_string()));
        }
        if stdout.len() > MAX_SECRET_BYTES {
            let _ = child.kill();
            let _ = child.wait();
            return Err(SecretError::BackendFailed(
                "stored secret exceeds 16 KiB limit".to_owned(),
            ));
        }

        let status = child
            .wait()
            .map_err(|error| SecretError::BackendFailed(error.to_string()))?;
        let err_msg = drain_first_line(&mut stderr);

        if status.success() {
            let text = String::from_utf8(stdout)
                .map_err(|_| SecretError::BackendFailed("stored secret is not UTF-8".to_owned()))?;
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_owned()))
            }
        } else if status.code() == Some(1) && err_msg.is_empty() {
            // `secret-tool lookup` exits with code 1 and no stderr when no
            // matching item exists in the keyring.
            Ok(None)
        } else {
            let detail = if err_msg.is_empty() {
                format!("secret-tool exited with {status}")
            } else {
                err_msg
            };
            Err(SecretError::BackendFailed(detail))
        }
    }

    fn store_api_key(&self, api_key: &str) -> Result<(), SecretError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(SecretError::EmptySecret);
        }
        if trimmed.len() > MAX_SECRET_BYTES {
            return Err(SecretError::BackendFailed(
                "API key exceeds 16 KiB limit".to_owned(),
            ));
        }

        let mut child = Command::new(&self.program)
            .args([
                "store",
                "--label",
                SECRET_LABEL,
                "application",
                SECRET_APPLICATION_ID,
                "service",
                SECRET_SERVICE_OPENAI,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| SecretError::ToolUnavailable(error.to_string()))?;

        let write_res = {
            let mut stdin = child.stdin.take().expect("stdin was piped");
            stdin.write_all(trimmed.as_bytes())
        };
        let mut stderr = child.stderr.take().expect("stderr was piped");

        if let Err(error) = write_res {
            let _ = child.kill();
            let _ = child.wait();
            let err_msg = drain_first_line(&mut stderr);
            let detail = if err_msg.is_empty() {
                error.to_string()
            } else {
                format!("{error}: {err_msg}")
            };
            return Err(SecretError::BackendFailed(detail));
        }

        let status = child
            .wait()
            .map_err(|error| SecretError::BackendFailed(error.to_string()))?;
        if !status.success() {
            let err_msg = drain_first_line(&mut stderr);
            let detail = if err_msg.is_empty() {
                format!("secret-tool exited with {status}")
            } else {
                err_msg
            };
            return Err(SecretError::BackendFailed(detail));
        }
        Ok(())
    }

    fn clear_api_key(&self) -> Result<(), SecretError> {
        let mut child = Command::new(&self.program)
            .args([
                "clear",
                "application",
                SECRET_APPLICATION_ID,
                "service",
                SECRET_SERVICE_OPENAI,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| SecretError::ToolUnavailable(error.to_string()))?;

        let mut stderr = child.stderr.take().expect("stderr was piped");
        let status = child
            .wait()
            .map_err(|error| SecretError::BackendFailed(error.to_string()))?;
        let err_msg = drain_first_line(&mut stderr);
        if status.success() || (status.code() == Some(1) && err_msg.is_empty()) {
            Ok(())
        } else {
            let detail = if err_msg.is_empty() {
                format!("secret-tool exited with {status}")
            } else {
                err_msg
            };
            Err(SecretError::BackendFailed(detail))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersistStatus {
    SavedToKeyring,
    SessionOnly { warning: String },
}

#[derive(Debug, Clone)]
enum CacheState {
    Unloaded,
    Loaded(Option<String>),
}

/// Caches the active API key in memory for fast warm `Alt+Q` lookups and keeps
/// the current resident session working even if the desktop keyring is missing.
pub struct SessionCachedSecretStore {
    inner: Arc<dyn SecretStore>,
    cache: RwLock<CacheState>,
}

impl SessionCachedSecretStore {
    pub fn new(inner: Arc<dyn SecretStore>) -> Self {
        Self {
            inner,
            cache: RwLock::new(CacheState::Unloaded),
        }
    }

    /// Saves the API key to the underlying keyring AND updates the session
    /// cache immediately. If the keyring tool is unavailable, keeps the key in
    /// memory for the current process and returns `PersistStatus::SessionOnly`.
    pub fn save_with_session_fallback(&self, api_key: &str) -> Result<PersistStatus, SecretError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(SecretError::EmptySecret);
        }
        if let Ok(mut guard) = self.cache.write() {
            *guard = CacheState::Loaded(Some(trimmed.to_owned()));
        }
        match self.inner.store_api_key(trimmed) {
            Ok(()) => Ok(PersistStatus::SavedToKeyring),
            Err(error @ (SecretError::ToolUnavailable(_) | SecretError::BackendFailed(_))) => {
                Ok(PersistStatus::SessionOnly {
                    warning: error.to_string(),
                })
            }
            Err(other) => Err(other),
        }
    }

    pub fn has_saved_key(&self) -> bool {
        matches!(self.load_api_key(), Ok(Some(_)))
    }
}

impl SecretStore for SessionCachedSecretStore {
    fn load_api_key(&self) -> Result<Option<String>, SecretError> {
        if let Ok(guard) = self.cache.read()
            && let CacheState::Loaded(ref cached) = *guard
        {
            return Ok(cached.clone());
        }
        let fetched = self.inner.load_api_key()?;
        if let Ok(mut guard) = self.cache.write() {
            *guard = CacheState::Loaded(fetched.clone());
        }
        Ok(fetched)
    }

    fn store_api_key(&self, api_key: &str) -> Result<(), SecretError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(SecretError::EmptySecret);
        }
        self.inner.store_api_key(trimmed)?;
        if let Ok(mut guard) = self.cache.write() {
            *guard = CacheState::Loaded(Some(trimmed.to_owned()));
        }
        Ok(())
    }

    fn clear_api_key(&self) -> Result<(), SecretError> {
        if let Ok(mut guard) = self.cache.write() {
            *guard = CacheState::Loaded(None);
        }
        self.inner.clear_api_key()
    }
}

/// Pure in-memory `SecretStore` used for connection testing before saving and
/// for hermetic unit tests.
#[derive(Default)]
pub struct MemorySecretStore {
    key: Mutex<Option<String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self {
            key: Mutex::new(None),
        }
    }

    pub fn with_key(key: impl Into<String>) -> Self {
        let value = key.into();
        let normalized = (!value.trim().is_empty()).then(|| value.trim().to_owned());
        Self {
            key: Mutex::new(normalized),
        }
    }
}

impl SecretStore for MemorySecretStore {
    fn load_api_key(&self) -> Result<Option<String>, SecretError> {
        Ok(self.key.lock().unwrap().clone())
    }

    fn store_api_key(&self, api_key: &str) -> Result<(), SecretError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(SecretError::EmptySecret);
        }
        *self.key.lock().unwrap() = Some(trimmed.to_owned());
        Ok(())
    }

    fn clear_api_key(&self) -> Result<(), SecretError> {
        *self.key.lock().unwrap() = None;
        Ok(())
    }
}

fn drain_first_line(reader: &mut impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = reader.take(4096).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn memory_store_round_trips_and_rejects_empty() {
        let store = MemorySecretStore::new();
        assert_eq!(store.load_api_key().unwrap(), None);
        assert_eq!(store.store_api_key("   "), Err(SecretError::EmptySecret));

        store.store_api_key("  sk-test-123  ").unwrap();
        assert_eq!(
            store.load_api_key().unwrap(),
            Some("sk-test-123".to_owned())
        );

        store.clear_api_key().unwrap();
        assert_eq!(store.load_api_key().unwrap(), None);
    }

    #[test]
    fn session_cache_survives_unavailable_keyring_tool() {
        let missing = Arc::new(KeyringSecretStore::with_program(
            "/nonexistent/seltrans-secret-tool",
        ));
        let cached = SessionCachedSecretStore::new(missing);
        let status = cached.save_with_session_fallback("sk-session-key").unwrap();
        assert!(matches!(status, PersistStatus::SessionOnly { .. }));
        assert_eq!(
            cached.load_api_key().unwrap(),
            Some("sk-session-key".to_owned())
        );
    }

    #[test]
    fn keyring_store_pipes_secret_via_stdin_without_argv_leak() {
        let dir = tempfile::tempdir().unwrap();
        let state_file = dir.path().join("vault.txt");
        let argv_log = dir.path().join("argv.txt");
        let script = dir.path().join("mock-secret-tool.sh");
        let script_body = format!(
            "#!/usr/bin/env bash\nset -eu\necho \"$*\" >> '{}'\ncase \"$1\" in\n  store)\n    cat > '{}'\n    ;;\n  lookup)\n    if [[ -f '{}' ]]; then cat '{}'; else exit 1; fi\n    ;;\n  clear)\n    rm -f '{}'\n    ;;\nesac\n",
            argv_log.display(),
            state_file.display(),
            state_file.display(),
            state_file.display(),
            state_file.display(),
        );
        std::fs::write(&script, script_body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let store = KeyringSecretStore::with_program(&script);
        assert_eq!(store.load_api_key().unwrap(), None);

        store.store_api_key("sk-super-secret-value").unwrap();
        assert_eq!(
            store.load_api_key().unwrap(),
            Some("sk-super-secret-value".to_owned())
        );

        let logged_args = std::fs::read_to_string(&argv_log).unwrap();
        assert!(
            !logged_args.contains("sk-super-secret-value"),
            "API key must never appear in process arguments: {logged_args}"
        );

        store.clear_api_key().unwrap();
        assert_eq!(store.load_api_key().unwrap(), None);
    }
}
