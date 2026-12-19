//! Dictionary pronunciation audio fetcher and local XDG cache.
//! Keeps HTTP endpoints, MP3 validation and cache storage inside the GUI-free
//! core crate so playback falls back cleanly when offline.

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::classifier::trim_selection_punctuation;

const DEFAULT_YOUDAO_VOICE_URL: &str = "https://dict.youdao.com/dictvoice";
const DEFAULT_FREEDICT_BASE_URL: &str = "https://api.dictionaryapi.dev/api/v2/entries/en";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(4);
const MIN_AUDIO_BYTES: usize = 256;
const MAX_AUDIO_BYTES: u64 = 2 * 1024 * 1024;
const MAX_JSON_BYTES: u64 = 256 * 1024;
const MAX_QUERY_CHARS: usize = 160;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechFetchError {
    EmptyText,
    Unavailable(String),
    CacheIo(String),
}

impl fmt::Display for SpeechFetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyText => write!(f, "empty pronunciation text"),
            Self::Unavailable(reason) => write!(f, "dictionary audio unavailable: {reason}"),
            Self::CacheIo(reason) => write!(f, "audio cache error: {reason}"),
        }
    }
}

impl std::error::Error for SpeechFetchError {}

/// Fetches clear US-English dictionary pronunciation recordings on demand and
/// caches validated MP3 files locally under `$XDG_CACHE_HOME/seltrans/audio`.
pub struct DictionaryAudioFetcher {
    agent: ureq::Agent,
    cache_dir: PathBuf,
    youdao_voice_url: String,
    freedict_base_url: String,
    timeout: Duration,
}

impl Default for DictionaryAudioFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl DictionaryAudioFetcher {
    pub fn new() -> Self {
        let cache_dir =
            default_cache_dir().unwrap_or_else(|| std::env::temp_dir().join("seltrans-audio"));
        Self::with_config(
            cache_dir,
            DEFAULT_YOUDAO_VOICE_URL.to_owned(),
            DEFAULT_FREEDICT_BASE_URL.to_owned(),
            DEFAULT_TIMEOUT,
        )
    }

    pub fn with_config(
        cache_dir: PathBuf,
        youdao_voice_url: String,
        freedict_base_url: String,
        timeout: Duration,
    ) -> Self {
        Self {
            agent: ureq::AgentBuilder::new().build(),
            cache_dir,
            youdao_voice_url,
            freedict_base_url,
            timeout,
        }
    }

    /// Returns a local path to a validated US-English MP3 pronunciation file,
    /// hitting the local cache before making any network request.
    pub fn fetch_us_audio(&self, raw_text: &str) -> Result<PathBuf, SpeechFetchError> {
        let normalized = normalize_speech_term(raw_text).ok_or(SpeechFetchError::EmptyText)?;
        let cache_path = self.cache_dir.join(cache_filename(&normalized));
        if is_valid_cached_mp3(&cache_path) {
            return Ok(cache_path);
        }

        let mut last_error = match self.fetch_youdao_us(&normalized) {
            Ok(bytes) => {
                write_atomic(&cache_path, &bytes)?;
                return Ok(cache_path);
            }
            Err(reason) => reason,
        };

        // Free Dictionary API indexes single lexical headwords; skip it for
        // multi-word phrases to avoid an extra round-trip that always 404s.
        if !normalized.contains(' ') {
            match self.fetch_freedict_us(&normalized) {
                Ok(bytes) => {
                    write_atomic(&cache_path, &bytes)?;
                    return Ok(cache_path);
                }
                Err(reason) => {
                    last_error = format!("{last_error}; {reason}");
                }
            }
        }

        Err(SpeechFetchError::Unavailable(last_error))
    }

    fn fetch_youdao_us(&self, term: &str) -> Result<Vec<u8>, String> {
        let url = format!(
            "{}?audio={}&type=2",
            self.youdao_voice_url,
            percent_encode(term)
        );
        self.download_mp3(&url)
    }

    fn fetch_freedict_us(&self, word: &str) -> Result<Vec<u8>, String> {
        let url = format!(
            "{}/{}",
            self.freedict_base_url.trim_end_matches('/'),
            percent_encode(&word.to_ascii_lowercase())
        );
        let response = self
            .agent
            .get(&url)
            .timeout(self.timeout)
            .call()
            .map_err(|error| format!("freedict lookup failed: {error}"))?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX_JSON_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("freedict read failed: {error}"))?;
        if bytes.len() as u64 > MAX_JSON_BYTES {
            return Err("freedict response too large".to_owned());
        }
        let body = String::from_utf8_lossy(&bytes);
        let audio_url = extract_freedict_audio_url(&body)
            .ok_or_else(|| "freedict entry has no audio URL".to_owned())?;
        self.download_mp3(&audio_url)
    }

    fn download_mp3(&self, url: &str) -> Result<Vec<u8>, String> {
        let response = self
            .agent
            .get(url)
            .timeout(self.timeout)
            .call()
            .map_err(|error| format!("audio request failed: {error}"))?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(MAX_AUDIO_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("audio read failed: {error}"))?;
        if bytes.len() as u64 > MAX_AUDIO_BYTES {
            return Err("audio payload exceeds limit".to_owned());
        }
        if !is_valid_mp3(&bytes) {
            return Err("response is not valid MP3 audio".to_owned());
        }
        Ok(bytes)
    }
}

pub fn default_cache_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("seltrans").join("audio"));
    }
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".cache")
                .join("seltrans")
                .join("audio")
        })
}

pub fn normalize_speech_term(raw: &str) -> Option<String> {
    let trimmed = trim_selection_punctuation(raw).replace('’', "'");
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.chars().count() > MAX_QUERY_CHARS {
        return None;
    }
    Some(collapsed)
}

/// Bound time to first audio for local synthesis. Preserve punctuation and
/// prefer sentence boundaries, then spaces, before splitting a long token.
pub fn passage_chunks(raw: &str) -> Vec<String> {
    const MAX_CHARS: usize = 400;
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut rest = text.as_str();
    let mut chunks = Vec::new();
    while let Some((limit, _)) = rest.char_indices().nth(MAX_CHARS) {
        let prefix = &rest[..limit];
        let end = prefix
            .rmatch_indices(' ')
            .find(|(i, _)| prefix[..*i].ends_with(['.', '?', '!', '。', '？', '！']))
            .map(|(i, _)| i)
            .or_else(|| prefix.rfind(' '))
            .unwrap_or(limit);
        chunks.push(rest[..end].to_owned());
        rest = rest[end..].trim_start();
    }
    if !rest.is_empty() {
        chunks.push(rest.to_owned());
    }
    chunks
}

fn cache_filename(normalized: &str) -> String {
    let lower = normalized.to_ascii_lowercase();
    let slug: String = lower
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .take(40)
        .collect();
    let slug = slug.trim_matches('_');
    let slug = if slug.is_empty() { "term" } else { slug };
    let hash = fnv1a_64(lower.as_bytes());
    format!("us-{slug}-{hash:016x}.mp3")
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Validates that the downloaded payload is genuinely MP3 audio (ID3v2 tag or
/// MPEG audio frame sync header) rather than an HTML error page or empty body.
pub fn is_valid_mp3(bytes: &[u8]) -> bool {
    if bytes.len() < MIN_AUDIO_BYTES || bytes.len() as u64 > MAX_AUDIO_BYTES {
        return false;
    }
    if bytes.starts_with(b"ID3") {
        return true;
    }
    bytes
        .windows(2)
        .take(4)
        .any(|pair| pair[0] == 0xFF && (pair[1] & 0xE0) == 0xE0)
}

fn is_valid_cached_mp3(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    let len = metadata.len();
    if len < MIN_AUDIO_BYTES as u64 || len > MAX_AUDIO_BYTES {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 8];
    let Ok(read) = file.read(&mut header) else {
        return false;
    };
    if read < 3 {
        return false;
    }
    header.starts_with(b"ID3")
        || header[..read]
            .windows(2)
            .take(4)
            .any(|pair| pair[0] == 0xFF && (pair[1] & 0xE0) == 0xE0)
}

fn write_atomic(target: &Path, bytes: &[u8]) -> Result<(), SpeechFetchError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| SpeechFetchError::CacheIo(error.to_string()))?;
    }
    let nonce = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_name = format!(
        ".{}.{}.{nonce}.tmp",
        target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("audio"),
        std::process::id()
    );
    let tmp_path = target.with_file_name(tmp_name);
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp_path, target)?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(SpeechFetchError::CacheIo(error.to_string()));
    }
    Ok(())
}

/// Extracts the best US-English MP3 audio URL from a Free Dictionary API
/// response, preferring `-us.mp3` recordings and normalizing protocol-relative
/// URLs.
pub fn extract_freedict_audio_url(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let entries = value.as_array()?;
    let mut fallback: Option<String> = None;
    for entry in entries {
        let Some(phonetics) = entry.get("phonetics").and_then(|p| p.as_array()) else {
            continue;
        };
        for item in phonetics {
            let Some(raw_url) = item.get("audio").and_then(|a| a.as_str()) else {
                continue;
            };
            let trimmed = raw_url.trim();
            if trimmed.is_empty() {
                continue;
            }
            let normalized = if trimmed.starts_with("//") {
                format!("https:{trimmed}")
            } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                trimmed.to_owned()
            } else {
                continue;
            };
            let lower = normalized.to_ascii_lowercase();
            if !lower.ends_with(".mp3") {
                continue;
            }
            if lower.contains("-us.") || lower.contains("_us.") || lower.contains("/us/") {
                return Some(normalized);
            }
            if fallback.is_none() {
                fallback = Some(normalized);
            }
        }
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn passage_speech_keeps_long_text_and_punctuation() {
        let sentence = format!("{}it’s ready!", "Keep reading, ".repeat(18));
        let raw = format!("  {sentence}\n\t{sentence}  ");
        assert!(normalize_speech_term(&raw).is_none());
        assert_eq!(passage_chunks(&raw), [sentence.clone(), sentence]);
        assert!(passage_chunks("  \n").is_empty());
        let token = "é".repeat(1000);
        let chunks = passage_chunks(&token);
        assert!(chunks.iter().all(|s| s.chars().count() <= 400));
        assert_eq!(chunks.concat(), token);
    }

    fn fake_mp3() -> Vec<u8> {
        let mut data = b"ID3\x03\x00\x00\x00\x00\x00\x00".to_vec();
        data.resize(512, 0xAA);
        data
    }

    fn spawn_single_server(
        responses: Vec<(&'static str, Vec<u8>)>,
    ) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for (status_and_type, body) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    line.clear();
                }
                let header = format!(
                    "HTTP/1.1 {status_and_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn validates_mp3_headers_and_rejects_html_or_tiny_payloads() {
        assert!(is_valid_mp3(&fake_mp3()));
        let mut frame_sync = vec![0xFF, 0xFB, 0x90, 0x00];
        frame_sync.resize(512, 0x00);
        assert!(is_valid_mp3(&frame_sync));

        let mut html = b"<!DOCTYPE html><html>error</html>".to_vec();
        html.resize(512, b' ');
        assert!(!is_valid_mp3(&html));
        assert!(!is_valid_mp3(b"ID3short"));
    }

    #[test]
    fn normalizes_terms_and_encodes_query_values() {
        assert_eq!(
            normalize_speech_term("  “Don’t   panic!”  ").as_deref(),
            Some("Don't panic")
        );
        assert_eq!(normalize_speech_term("   "), None);
        assert_eq!(percent_encode("raise questions"), "raise%20questions");
        assert_eq!(percent_encode("don't"), "don%27t");
    }

    #[test]
    fn extracts_us_preferred_audio_from_freedict_json() {
        let json = r#"[
            {
                "phonetics": [
                    {"audio": "//example.test/acknowledge-uk.mp3"},
                    {"audio": "https://example.test/acknowledge-us.mp3"}
                ]
            }
        ]"#;
        assert_eq!(
            extract_freedict_audio_url(json).as_deref(),
            Some("https://example.test/acknowledge-us.mp3")
        );

        let uk_only = r#"[{"phonetics":[{"audio":"//example.test/colour-uk.mp3"}]}]"#;
        assert_eq!(
            extract_freedict_audio_url(uk_only).as_deref(),
            Some("https://example.test/colour-uk.mp3")
        );
    }

    #[test]
    fn downloads_caches_and_reuses_audio_without_second_request() {
        let dir = tempfile::tempdir().unwrap();
        let (base, handle) =
            spawn_single_server(vec![("200 OK\r\nContent-Type: audio/mpeg", fake_mp3())]);
        let fetcher = DictionaryAudioFetcher::with_config(
            dir.path().to_path_buf(),
            format!("{base}/dictvoice"),
            format!("{base}/freedict"),
            Duration::from_secs(2),
        );

        let first = fetcher.fetch_us_audio("acknowledge").unwrap();
        assert!(first.exists());
        handle.join().unwrap();

        // Server is now shut down; second lookup must succeed purely from cache.
        let second = fetcher.fetch_us_audio("Acknowledge").unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn falls_back_to_freedict_when_primary_source_returns_non_mp3() {
        let dir = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let audio_url = format!("{base}/media/sewage-us.mp3");
        let freedict_json = format!(r#"[{{"phonetics":[{{"audio":"{audio_url}"}}]}}]"#);

        let handle = std::thread::spawn(move || {
            let responses = vec![
                (
                    "200 OK\r\nContent-Type: text/html",
                    b"<html>nope</html>".to_vec(),
                ),
                (
                    "200 OK\r\nContent-Type: application/json",
                    freedict_json.into_bytes(),
                ),
                ("200 OK\r\nContent-Type: audio/mpeg", fake_mp3()),
            ];
            for (status_and_type, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" || line == "\n" {
                        break;
                    }
                    line.clear();
                }
                let header = format!(
                    "HTTP/1.1 {status_and_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(header.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
                stream.flush().unwrap();
            }
        });

        let fetcher = DictionaryAudioFetcher::with_config(
            dir.path().to_path_buf(),
            format!("{base}/dictvoice"),
            format!("{base}/freedict"),
            Duration::from_secs(2),
        );

        let path = fetcher.fetch_us_audio("sewage").unwrap();
        assert!(path.exists());
        handle.join().unwrap();
    }
}
