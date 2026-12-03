//! Multi-tier US-English pronunciation playback:
//! 1. Real-human dictionary MP3 recordings cached locally under XDG_CACHE_HOME.
//! 2. Local offline Piper neural TTS when a voice model is installed.
//! 3. Offline `espeak-ng` synthesis as a zero-network fallback.
//!
//! A newer click, window hide or shutdown bumps the playback generation and
//! cancels any in-flight fetch or active audio subprocess immediately.

use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use adw::{gio, glib};
use seltrans_core::speech::{DictionaryAudioFetcher, normalize_speech_term};

static PIPER_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
enum AudioPlayer {
    PwPlay(PathBuf),
    Ffplay(PathBuf),
    Mpg123(PathBuf),
    GstPlay(PathBuf),
}

impl AudioPlayer {
    fn argv(&self, path: &Path) -> Vec<OsString> {
        match self {
            Self::PwPlay(bin) => vec![bin.as_os_str().to_owned(), path.as_os_str().to_owned()],
            Self::Ffplay(bin) => vec![
                bin.as_os_str().to_owned(),
                OsString::from("-nodisp"),
                OsString::from("-autoexit"),
                OsString::from("-loglevel"),
                OsString::from("quiet"),
                path.as_os_str().to_owned(),
            ],
            Self::Mpg123(bin) => vec![
                bin.as_os_str().to_owned(),
                OsString::from("-q"),
                path.as_os_str().to_owned(),
            ],
            Self::GstPlay(bin) => vec![
                bin.as_os_str().to_owned(),
                OsString::from("--quiet"),
                OsString::from("--no-interactive"),
                path.as_os_str().to_owned(),
            ],
        }
    }

    fn supports_wav(&self) -> bool {
        !matches!(self, Self::Mpg123(_))
    }
}

#[derive(Clone)]
struct PiperBackend {
    executable: PathBuf,
    model: PathBuf,
}

pub struct SpeechPlayer {
    fetcher: Arc<DictionaryAudioFetcher>,
    audio_players: Vec<AudioPlayer>,
    wav_fallbacks: Vec<PathBuf>,
    piper: Option<PiperBackend>,
    espeak: Option<PathBuf>,
    generation: Cell<u64>,
    current: RefCell<Option<gio::Subprocess>>,
}

impl SpeechPlayer {
    pub fn new() -> Self {
        let mut audio_players = Vec::new();
        if let Some(bin) = glib::find_program_in_path("pw-play") {
            audio_players.push(AudioPlayer::PwPlay(bin));
        }
        if let Some(bin) = glib::find_program_in_path("ffplay") {
            audio_players.push(AudioPlayer::Ffplay(bin));
        }
        if let Some(bin) = glib::find_program_in_path("mpg123") {
            audio_players.push(AudioPlayer::Mpg123(bin));
        }
        if let Some(bin) = glib::find_program_in_path("gst-play-1.0") {
            audio_players.push(AudioPlayer::GstPlay(bin));
        }

        let mut wav_fallbacks = Vec::new();
        for name in ["paplay", "aplay"] {
            if let Some(bin) = glib::find_program_in_path(name) {
                wav_fallbacks.push(bin);
            }
        }

        Self {
            fetcher: Arc::new(DictionaryAudioFetcher::new()),
            audio_players,
            wav_fallbacks,
            piper: detect_piper(),
            espeak: glib::find_program_in_path("espeak-ng"),
            generation: Cell::new(0),
            current: RefCell::new(None),
        }
    }

    pub fn available(&self) -> bool {
        !self.audio_players.is_empty() || self.piper.is_some() || self.espeak.is_some()
    }

    pub fn tooltip_for(&self, text: &str) -> String {
        if !self.audio_players.is_empty() {
            if self.piper.is_some() {
                format!("朗读 {text}（词典真人美音，离线自动切换本地神经语音）")
            } else if self.espeak.is_some() {
                format!("朗读 {text}（词典真人美音，离线自动降级本地合成）")
            } else {
                format!("朗读 {text}（词典真人美音）")
            }
        } else if self.piper.is_some() {
            format!("朗读 {text}（本地神经语音合成）")
        } else if self.espeak.is_some() {
            format!("朗读 {text}（本地美音合成）")
        } else {
            "安装 pw-play / ffplay 或 espeak-ng 后可朗读".to_owned()
        }
    }

    pub fn stop(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        if let Some(child) = self.current.take() {
            child.force_exit();
        }
    }

    pub async fn play(&self, raw_text: &str) -> Result<(), glib::Error> {
        self.stop();
        let generation = self.generation.get();
        let Some(text) = normalize_speech_term(raw_text) else {
            return Ok(());
        };

        // Tier 1: Real-human dictionary MP3 recording (with local XDG cache).
        if !self.audio_players.is_empty()
            && let Ok(audio_path) = fetch_audio_async(&self.fetcher, &text).await
        {
            if self.generation.get() != generation {
                return Ok(());
            }
            if self.play_mp3_file(&audio_path, generation).await {
                return Ok(());
            }
            if self.generation.get() != generation {
                return Ok(());
            }
        }

        // Tier 2: Offline local Piper neural TTS when installed with an English model.
        if let Some(piper) = &self.piper
            && let Some(wav_path) = synthesize_piper_async(piper, &text).await
        {
            let played = if self.generation.get() == generation {
                self.play_wav_file(&wav_path, generation).await
            } else {
                true
            };
            let _ = fs::remove_file(&wav_path);
            if played || self.generation.get() != generation {
                return Ok(());
            }
        }

        // Tier 3: Offline eSpeak NG fallback (slightly slower than default for clarity).
        if let Some(espeak) = &self.espeak {
            let argv = vec![
                espeak.as_os_str().to_owned(),
                OsString::from("-v"),
                OsString::from("en-us"),
                OsString::from("-s"),
                OsString::from("150"),
                OsString::from("--"),
                OsString::from(&text),
            ];
            return self.run_subprocess(&argv, generation).await;
        }

        Err(glib::Error::new(
            gio::IOErrorEnum::NotFound,
            "无法获取词典音频且未安装本地语音引擎（espeak-ng / piper）",
        ))
    }

    async fn play_mp3_file(&self, path: &Path, generation: u64) -> bool {
        for player in &self.audio_players {
            if self.generation.get() != generation {
                return true;
            }
            let argv = player.argv(path);
            if self.run_subprocess(&argv, generation).await.is_ok() {
                return true;
            }
        }
        false
    }

    async fn play_wav_file(&self, path: &Path, generation: u64) -> bool {
        for player in self.audio_players.iter().filter(|p| p.supports_wav()) {
            if self.generation.get() != generation {
                return true;
            }
            let argv = player.argv(path);
            if self.run_subprocess(&argv, generation).await.is_ok() {
                return true;
            }
        }
        for bin in &self.wav_fallbacks {
            if self.generation.get() != generation {
                return true;
            }
            let argv = vec![bin.as_os_str().to_owned(), path.as_os_str().to_owned()];
            if self.run_subprocess(&argv, generation).await.is_ok() {
                return true;
            }
        }
        false
    }

    async fn run_subprocess(&self, argv: &[OsString], generation: u64) -> Result<(), glib::Error> {
        if self.generation.get() != generation {
            return Ok(());
        }
        let refs: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();
        let child = gio::Subprocess::newv(
            &refs,
            gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE,
        )?;
        self.current.replace(Some(child.clone()));
        let result = child.wait_check_future().await;
        if self.current.borrow().as_ref() == Some(&child) {
            self.current.take();
        }
        if self.generation.get() != generation {
            Ok(())
        } else {
            result
        }
    }
}

async fn fetch_audio_async(
    fetcher: &Arc<DictionaryAudioFetcher>,
    text: &str,
) -> Result<PathBuf, ()> {
    let (tx, rx) = async_channel::bounded(1);
    let fetcher = fetcher.clone();
    let text = text.to_owned();
    std::thread::spawn(move || {
        let outcome = fetcher.fetch_us_audio(&text).map_err(|_| ());
        let _ = tx.send_blocking(outcome);
    });
    rx.recv().await.unwrap_or(Err(()))
}

async fn synthesize_piper_async(piper: &PiperBackend, text: &str) -> Option<PathBuf> {
    let (tx, rx) = async_channel::bounded(1);
    let piper = piper.clone();
    let text = text.to_owned();
    std::thread::spawn(move || {
        let wav = run_piper(&piper, &text);
        let _ = tx.send_blocking(wav);
    });
    rx.recv().await.ok().flatten()
}

fn run_piper(piper: &PiperBackend, text: &str) -> Option<PathBuf> {
    let nonce = PIPER_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let wav_path =
        std::env::temp_dir().join(format!("seltrans-piper-{}-{nonce}.wav", std::process::id()));
    let mut child = Command::new(&piper.executable)
        .arg("--model")
        .arg(&piper.model)
        .arg("--output_file")
        .arg(&wav_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{text}");
    }
    let status = child.wait().ok()?;
    if status.success() && fs::metadata(&wav_path).is_ok_and(|meta| meta.len() > 64) {
        Some(wav_path)
    } else {
        let _ = fs::remove_file(&wav_path);
        None
    }
}

fn detect_piper() -> Option<PiperBackend> {
    let executable =
        glib::find_program_in_path("piper").or_else(|| glib::find_program_in_path("piper-tts"))?;
    let mut dirs = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(xdg).join("seltrans").join("voices"));
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/share/seltrans/voices"));
        dirs.push(home.join(".local/share/piper"));
    }
    dirs.push(PathBuf::from("/usr/share/piper"));

    let mut fallback: Option<PathBuf> = None;
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(OsStr::to_str) != Some("onnx") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("en_us") || name.contains("en-us") {
                return Some(PiperBackend {
                    executable,
                    model: path,
                });
            }
            if fallback.is_none() && (name.starts_with("en_") || name.starts_with("en-")) {
                fallback = Some(path);
            }
        }
    }
    fallback.map(|model| PiperBackend { executable, model })
}
