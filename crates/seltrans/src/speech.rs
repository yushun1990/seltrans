//! Multi-tier US-English pronunciation playback:
//! Passages stream through Kokoro when installed. Other playback uses these tiers:
//! 1. For terms only, real-human dictionary MP3 recordings cached locally under XDG_CACHE_HOME.
//! 2. Local offline Piper neural TTS when a voice model is installed.
//! 3. Offline `espeak-ng` synthesis as a zero-network fallback.
//!
//! A newer click, window hide or shutdown bumps the playback generation and
//! cancels any in-flight fetch or active audio subprocess immediately.

use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use adw::{gio, glib};
use gio::prelude::{InputStreamExtManual, OutputStreamExt, OutputStreamExtManual};
use seltrans_core::speech::{DictionaryAudioFetcher, normalize_speech_term, passage_chunks};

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

struct KokoroBackend {
    python: PathBuf,
    model: PathBuf,
    player: PathBuf,
}

impl KokoroBackend {
    fn detect(root: &Path, players: &[AudioPlayer]) -> Option<Self> {
        let python = root.join("venv/bin/python");
        let model = root.join("kokoro-int8-multi-lang-v1_0");
        let player = players.iter().find_map(|p| match p {
            AudioPlayer::PwPlay(path) => Some(path.clone()),
            _ => None,
        })?;
        if !python.is_file()
            || !model.join("espeak-ng-data").is_dir()
            || !["model.int8.onnx", "voices.bin", "tokens.txt"]
                .iter()
                .all(|f| model.join(f).is_file())
        {
            return None;
        }
        Some(Self {
            python,
            model,
            player,
        })
    }

    fn worker(&self) -> Result<gio::Subprocess, glib::Error> {
        gio::Subprocess::newv(
            &[
                self.python.as_os_str(),
                OsStr::new("-I"),
                OsStr::new("-c"),
                OsStr::new(include_str!("kokoro.py")),
                self.model.as_os_str(),
            ],
            gio::SubprocessFlags::STDIN_PIPE
                | gio::SubprocessFlags::STDOUT_PIPE
                | gio::SubprocessFlags::STDERR_SILENCE,
        )
    }

    fn playback(&self) -> Result<gio::Subprocess, glib::Error> {
        gio::Subprocess::newv(
            &[
                self.player.as_os_str(),
                OsStr::new("--raw"),
                OsStr::new("--rate=24000"),
                OsStr::new("--channels=1"),
                OsStr::new("--format=f32"),
                OsStr::new("-"),
            ],
            gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
        )
    }

    async fn stream(
        worker: &gio::Subprocess,
        player: &gio::Subprocess,
        text: &str,
    ) -> Result<(), glib::Error> {
        let input = worker.stdin_pipe().unwrap();
        let output = worker.stdout_pipe().unwrap();
        let sink = player.stdin_pipe().unwrap();
        write_bytes(&input, format!("S{text}\n").into_bytes()).await?;
        // The worker returns one length-prefixed PCM block per phrase, then a
        // zero length. Only the playback pipe closes at the end of a request.
        loop {
            let header = read_bytes(&output, 4).await?;
            let size = u32::from_le_bytes(header.try_into().unwrap()) as usize;
            if size == 0 {
                break;
            }
            if size > 8 * 1024 * 1024 || !size.is_multiple_of(4) {
                return Err(glib::Error::new(
                    gio::IOErrorEnum::InvalidData,
                    "Kokoro 音频长度无效",
                ));
            }
            write_bytes(&sink, read_bytes(&output, size).await?).await?;
        }
        sink.close_future(glib::Priority::DEFAULT).await?;
        player.wait_check_future().await
    }
}

async fn read_bytes(stream: &gio::InputStream, size: usize) -> Result<Vec<u8>, glib::Error> {
    let (data, count, error) = stream
        .read_all_future(vec![0u8; size], glib::Priority::DEFAULT)
        .await
        .map_err(|(_, err)| err)?;
    if let Some(err) = error {
        return Err(err);
    }
    if count != size {
        return Err(glib::Error::new(
            gio::IOErrorEnum::PartialInput,
            "Kokoro 语音合成意外中断",
        ));
    }
    Ok(data)
}

async fn write_bytes(stream: &gio::OutputStream, bytes: Vec<u8>) -> Result<(), glib::Error> {
    let (_, _, error) = stream
        .write_all_future(bytes, glib::Priority::DEFAULT)
        .await
        .map_err(|(_, err)| err)?;
    error.map_or(Ok(()), Err)
}

struct WarmVoice {
    worker: gio::Subprocess,
    // Before the first click, a different selection must not queue behind
    // unfinished work for the original passage.
    opening: Option<String>,
}

impl WarmVoice {
    fn can_reuse(&self, text: &str) -> bool {
        self.opening.as_ref().is_none_or(|opening| {
            text.starts_with(opening)
                || (opening.starts_with(text) && text.ends_with(['.', '?', '!']))
        })
    }
}

pub struct SpeechPlayer {
    fetcher: Arc<DictionaryAudioFetcher>,
    audio_players: Vec<AudioPlayer>,
    wav_fallbacks: Vec<PathBuf>,
    kokoro: Option<KokoroBackend>,
    piper: Option<PiperBackend>,
    espeak: Option<PathBuf>,
    // A loaded model that has never received text. Safe across view changes.
    standby: RefCell<Option<gio::Subprocess>>,
    warm: RefCell<Option<WarmVoice>>,
    generation: Cell<u64>,
    current: RefCell<Vec<gio::Subprocess>>,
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
            kokoro: KokoroBackend::detect(
                &glib::user_data_dir().join("seltrans/kokoro"),
                &audio_players,
            ),
            piper: (audio_players.iter().any(AudioPlayer::supports_wav)
                || !wav_fallbacks.is_empty())
            .then(detect_piper)
            .flatten(),
            audio_players,
            wav_fallbacks,
            espeak: glib::find_program_in_path("espeak-ng"),
            standby: RefCell::new(None),
            warm: RefCell::new(None),
            generation: Cell::new(0),
            current: RefCell::new(Vec::new()),
        }
    }

    pub fn available(&self) -> bool {
        !self.audio_players.is_empty() || self.piper.is_some() || self.espeak.is_some()
    }

    pub fn passage_available(&self) -> bool {
        self.kokoro.is_some() || self.piper.is_some() || self.espeak.is_some()
    }

    pub fn passage_hint(&self) -> &'static str {
        if self.kokoro.is_some() {
            "朗读选中的英文或整段原文（Kokoro · 美式女声 · 本地合成）"
        } else if self.piper.is_some() {
            "朗读选中的英文或整段原文（Piper · 本地合成）"
        } else if self.espeak.is_some() {
            "朗读选中的英文或整段原文（eSpeak NG · 本地合成）"
        } else {
            "请安装 Kokoro、Piper 或 espeak-ng 后朗读原文"
        }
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

    pub fn preload_voice(&self) {
        if let Some(kokoro) = &self.kokoro
            && self.standby.borrow().is_none()
            && self.warm.borrow().is_none()
            && self.current.borrow().is_empty()
        {
            self.standby.replace(kokoro.worker().ok());
        }
    }

    fn take_worker(&self, kokoro: &KokoroBackend) -> Result<gio::Subprocess, glib::Error> {
        self.standby
            .take()
            .filter(|worker| worker.identifier().is_some())
            .map_or_else(|| kokoro.worker(), Ok)
    }

    pub fn prepare_passage(&self, text: &str) {
        let Some(kokoro) = &self.kokoro else {
            return;
        };
        if !self.current.borrow().is_empty() {
            return;
        }
        let opening = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(256)
            .collect::<String>();
        if opening.is_empty()
            || self
                .warm
                .borrow()
                .as_ref()
                .is_some_and(|voice| voice.can_reuse(&opening))
        {
            return;
        }
        if let Some(previous) = self.warm.take() {
            previous.worker.force_exit();
        }
        let Ok(worker) = self.take_worker(kokoro) else {
            return;
        };
        // At most 1026 bytes on a brand new empty Linux pipe (below PIPE_BUF).
        // No model initialization or inference runs on the UI thread.
        let command = format!("P{opening}\n");
        if !matches!(worker.stdin_pipe().unwrap().write(command.as_bytes(), gio::Cancellable::NONE), Ok(n) if n == command.len() as isize)
        {
            worker.force_exit();
            return;
        }
        self.warm.replace(Some(WarmVoice {
            worker,
            opening: Some(opening),
        }));
    }

    pub fn stop(&self) {
        self.clear_speech();
        // Replace a used worker while the user reads or the window is hidden.
        self.preload_voice();
    }

    pub fn shutdown(&self) {
        self.clear_speech();
        if let Some(worker) = self.standby.take() {
            worker.force_exit();
        }
    }

    fn clear_speech(&self) {
        self.begin();
        if let Some(voice) = self.warm.take() {
            voice.worker.force_exit();
        }
    }

    // Invalidate active audio synchronously but keep an idle or preparing
    // worker available to the click. Page/selection changes use stop().
    pub fn begin(&self) -> u64 {
        self.generation.set(self.generation.get().wrapping_add(1));
        for child in self.current.take() {
            child.force_exit();
        }
        self.generation.get()
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation.get() == generation
    }

    pub async fn play(&self, raw_text: &str, generation: u64) -> Result<(), glib::Error> {
        if !self.is_current(generation) {
            return Ok(());
        }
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

        self.play_local(&text, generation).await
    }

    /// Never send the original passage to dictionary services or the MP3 cache.
    pub async fn play_passage(&self, text: &str, generation: u64) -> Result<(), glib::Error> {
        if !self.is_current(generation) || text.trim().is_empty() {
            return Ok(());
        }
        if let Some(kokoro) = &self.kokoro {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let player = kokoro.playback()?;
            let warm = self.warm.take().filter(|voice| {
                let matches = voice.can_reuse(&text);
                if !matches {
                    voice.worker.force_exit();
                }
                matches
            });
            let worker = match warm {
                Some(voice) => voice.worker,
                None => self
                    .take_worker(kokoro)
                    .inspect_err(|_| player.force_exit())?,
            };
            self.current.replace(vec![worker.clone(), player.clone()]);
            let result = KokoroBackend::stream(&worker, &player, &text).await;
            if !self.is_current(generation) {
                return Ok(());
            }
            self.current.borrow_mut().clear();
            if result.is_ok() {
                self.warm.replace(Some(WarmVoice {
                    worker,
                    opening: None,
                }));
            } else {
                worker.force_exit();
                player.force_exit();
            }
            return result;
        }
        for chunk in passage_chunks(text) {
            if !self.is_current(generation) {
                break;
            }
            self.play_local(&chunk, generation).await?;
        }
        Ok(())
    }

    async fn play_local(&self, text: &str, generation: u64) -> Result<(), glib::Error> {
        if !self.is_current(generation) {
            return Ok(());
        }
        if let Some(piper) = &self.piper
            && self.play_piper(piper, text, generation).await
        {
            return Ok(());
        }
        if !self.is_current(generation) {
            return Ok(());
        }
        if let Some(espeak) = &self.espeak {
            let argv = [
                espeak.as_os_str().to_owned(),
                "-v".into(),
                "en-us".into(),
                "-s".into(),
                "150".into(),
                "--stdin".into(),
            ];
            return self.run_subprocess(&argv, Some(text), generation).await;
        }
        Err(glib::Error::new(
            gio::IOErrorEnum::Failed,
            "本地语音合成不可用，请检查 Piper 和音频播放器或安装 espeak-ng",
        ))
    }

    async fn play_piper(&self, piper: &PiperBackend, text: &str, generation: u64) -> bool {
        let Ok(wav) = tempfile::Builder::new()
            .prefix("seltrans-")
            .suffix(".wav")
            .tempfile()
        else {
            return false;
        };
        let argv = [
            piper.executable.as_os_str().to_owned(),
            "--model".into(),
            piper.model.as_os_str().to_owned(),
            "--output_file".into(),
            wav.path().as_os_str().to_owned(),
        ];
        self.run_subprocess(&argv, Some(text), generation)
            .await
            .is_ok()
            && self.is_current(generation)
            && wav.as_file().metadata().is_ok_and(|meta| meta.len() > 64)
            && self.play_wav_file(wav.path(), generation).await
    }

    async fn play_mp3_file(&self, path: &Path, generation: u64) -> bool {
        for player in &self.audio_players {
            if self.generation.get() != generation {
                return true;
            }
            let argv = player.argv(path);
            if self.run_subprocess(&argv, None, generation).await.is_ok() {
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
            if self.run_subprocess(&argv, None, generation).await.is_ok() {
                return true;
            }
        }
        for bin in &self.wav_fallbacks {
            if self.generation.get() != generation {
                return true;
            }
            let argv = vec![bin.as_os_str().to_owned(), path.as_os_str().to_owned()];
            if self.run_subprocess(&argv, None, generation).await.is_ok() {
                return true;
            }
        }
        false
    }

    async fn run_subprocess(
        &self,
        argv: &[OsString],
        input: Option<&str>,
        generation: u64,
    ) -> Result<(), glib::Error> {
        if self.generation.get() != generation {
            return Ok(());
        }
        let refs: Vec<&OsStr> = argv.iter().map(OsString::as_os_str).collect();
        let mut flags = gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE;
        if input.is_some() {
            flags |= gio::SubprocessFlags::STDIN_PIPE;
        }
        let child = gio::Subprocess::newv(&refs, flags)?;
        self.current.replace(vec![child.clone()]);
        let result = if let Some(text) = input {
            Self::send_text(&child, text).await
        } else {
            child.wait_check_future().await
        };
        if self.is_current(generation) {
            self.current.borrow_mut().clear();
            result
        } else {
            Ok(())
        }
    }

    async fn send_text(child: &gio::Subprocess, text: &str) -> Result<(), glib::Error> {
        let bytes = glib::Bytes::from_owned(format!("{text}\n").into_bytes());
        child
            .communicate_future(Some(&bytes))
            .await
            .inspect_err(|_| child.force_exit())?;
        child.wait_check_future().await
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::rc::Rc;
    use std::time::Duration;

    fn local_player(dir: &Path, script: &str) -> SpeechPlayer {
        let engine = dir.join("engine");
        fs::write(&engine, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(&engine, fs::Permissions::from_mode(0o700)).unwrap();
        let mut player = SpeechPlayer::new();
        player.kokoro = None;
        player.piper = None;
        player.espeak = Some(engine);
        player
    }

    #[test]
    fn kokoro_pipe_carries_audio_and_stops_both_processes() {
        let dir = tempfile::tempdir().unwrap();
        let mut player = local_player(dir.path(), "cat > \"$0.pcm\"");
        let producer = dir.path().join("producer");
        fs::write(
            &producer,
            r#"#!/bin/sh
echo started >> "$0.starts"
while IFS= read -r line; do
    echo "$line" >> "$0.requests"
    case "$line" in
        P*) continue ;;
        S*) printf '\004\000\000\000test' ;;
    esac
    if test -f "$0.pause"; then exec sleep 5; fi
    printf '\000\000\000\000'
done
"#,
        )
        .unwrap();
        fs::set_permissions(&producer, fs::Permissions::from_mode(0o700)).unwrap();
        player.kokoro = Some(KokoroBackend {
            python: producer,
            model: dir.path().to_owned(),
            player: player.espeak.take().unwrap(),
        });
        let player = Rc::new(player);
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| {
            ctx.block_on(async {
                player.preload_voice();
                let standby = player.standby.borrow().clone().unwrap();
                player.stop();
                player.prepare_passage("First.\nSecond!");
                assert_eq!(player.warm.borrow().as_ref().unwrap().worker, standby);
                assert!(player.standby.borrow().is_none());
                let pcm = dir.path().join("engine.pcm");
                assert!(!pcm.exists());
                player
                    .play_passage("First. Second!", player.begin())
                    .await
                    .unwrap();
                assert_eq!(fs::read(&pcm).unwrap(), b"test");
                player
                    .play_passage("First. Second!", player.begin())
                    .await
                    .unwrap();
                assert_eq!(
                    fs::read_to_string(dir.path().join("producer.starts")).unwrap(),
                    "started\n"
                );
                assert_eq!(
                    fs::read_to_string(dir.path().join("producer.requests")).unwrap(),
                    "PFirst. Second!\nSFirst. Second!\nSFirst. Second!\n"
                );
                fs::write(dir.path().join("producer.pause"), "").unwrap();
                fs::write(&pcm, "").unwrap();
                let id = player.begin();
                let task = ctx.spawn_local({
                    let player = player.clone();
                    async move { player.play_passage("Cancel me.", id).await }
                });
                for _ in 0..200 {
                    if fs::metadata(&pcm).unwrap().len() > 0 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(5)).await;
                }
                assert_eq!(player.current.borrow().len(), 2);
                player.stop();
                task.await.unwrap().unwrap();
                assert!(player.current.borrow().is_empty());
                assert_ne!(player.standby.borrow().as_ref().unwrap(), &standby);
                player.shutdown();
                assert!(player.standby.borrow().is_none());
            })
        })
        .unwrap();
    }

    #[test]
    #[ignore = "requires an installed Kokoro voice and pw-play"]
    fn kokoro_synthesizes_real_pcm_without_speakers() {
        let dir = tempfile::tempdir().unwrap();
        let mut player = SpeechPlayer::new();
        let sink = local_player(dir.path(), "cat > \"$0.pcm\"");
        player.kokoro.as_mut().expect("Kokoro voice").player = sink.espeak.unwrap();
        let ctx = glib::MainContext::new();
        let text = "Listen to this sentence. Have you ever noticed how much easier it is to remember a word when you hear it in a story?";
        ctx.with_thread_default(|| {
            ctx.block_on(async {
                player.prepare_passage(text);
                player.play_passage(text, player.begin()).await.unwrap();
                let first = fs::read(dir.path().join("engine.pcm")).unwrap();
                let start = std::time::Instant::now();
                player.play_passage(text, player.begin()).await.unwrap();
                println!("Replay to file: {:?}", start.elapsed());
                assert_eq!(first, fs::read(dir.path().join("engine.pcm")).unwrap());
                player.shutdown();
            })
        })
        .unwrap();
        let pcm = fs::read(dir.path().join("engine.pcm")).unwrap();
        assert!(pcm.len() > 4 * 24000 * 4);
        let (samples, trailing) = pcm.as_chunks::<4>();
        assert!(trailing.is_empty());
        let peak = samples
            .iter()
            .map(|&b| f32::from_ne_bytes(b).abs())
            .fold(0.0, f32::max);
        println!("Kokoro: {} samples, peak {peak}", pcm.len() / 4);
        assert!(peak > 0.01 && peak <= 1.0);
    }

    #[test]
    fn passages_use_stdin_and_stop_before_the_next_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let player = Rc::new(local_player(
            dir.path(),
            r#"
            test "$*" = "-v en-us -s 150 --stdin"
            cat >> "$0.input"
            if test -f "$0.pause"; then exec sleep 5; fi
        "#,
        ));
        let input = dir.path().join("engine.input");
        let pause = dir.path().join("engine.pause");
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| {
            ctx.block_on(async {
                let text = "--test It's a long sentence, with punctuation! ".repeat(20);
                let stale = player.begin();
                let current = player.begin();
                player.play_passage("Do not read.", stale).await.unwrap();
                player.play_passage(&text, current).await.unwrap();
                let received = fs::read_to_string(&input).unwrap();
                assert_eq!(received.lines().collect::<Vec<_>>().join(" "), text.trim());
                assert!(received.lines().count() > 1);

                fs::write(&input, "").unwrap();
                fs::write(pause, "").unwrap();
                let generation = player.begin();
                let task = ctx.spawn_local({
                    let player = player.clone();
                    async move { player.play_passage(&text, generation).await }
                });
                for _ in 0..200 {
                    if fs::metadata(&input).unwrap().len() > 0 {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(5)).await;
                }
                assert!(!player.current.borrow().is_empty());
                player.stop();
                task.await.unwrap().unwrap();
                assert_eq!(fs::read_to_string(input).unwrap().lines().count(), 1);
                assert!(player.current.borrow().is_empty());
            })
        })
        .unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display and espeak-ng, run separately"]
    fn gtk_reads_selected_sentence_to_wav() {
        use crate::ui::{selectable_label, source_speech_button};
        use adw::{gtk, prelude::*};
        adw::init().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let player = Rc::new(local_player(
            dir.path(),
            r#"
            cat > "$0.chunk"
            cat "$0.chunk" >> "$0.input"
            exec espeak-ng "$@" -w "$0.wav" < "$0.chunk"
        "#,
        ));
        let overlay = adw::ToastOverlay::new();
        let label = selectable_label(None);
        label.set_markup("Café. <b>Read this sentence!</b> Skip the rest.");
        let button = source_speech_button(&label, &player, &overlay);
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        row.append(&label);
        row.append(&button);
        overlay.set_child(Some(&row));
        let window = gtk::Window::new();
        window.set_child(Some(&overlay));
        window.present();
        glib::MainContext::default().block_on(async {
            let long = "The processor acknowledges the interrupt. ".repeat(24);
            label.select_region(6, 25);
            for expected in ["Read this sentence!", long.trim()] {
                fs::write(dir.path().join("engine.input"), "").unwrap();
                button.emit_clicked();
                assert!(button.is_active());
                for _ in 0..500 {
                    if !button.is_active() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                assert!(!button.is_active());
                let input = fs::read_to_string(dir.path().join("engine.input")).unwrap();
                assert_eq!(input.lines().collect::<Vec<_>>().join(" "), expected);
                let wav = fs::read(dir.path().join("engine.wav")).unwrap();
                assert_eq!(&wav[..4], b"RIFF");
                assert!(wav.len() > 4096 && wav[44..].iter().any(|&v| v != 0));
                println!(
                    "{} input characters, {} chunks, final WAV {} bytes",
                    expected.len(),
                    input.lines().count(),
                    wav.len()
                );
                label.set_text(long.trim());
                label.select_region(0, 0);
            }
        });
        window.close();
    }
}
