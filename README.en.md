<img src="docs/assets/logo.svg" width="88" height="88" alt="Seltrans logo" />

# Seltrans

**Turn everyday reading into language learning.**

[简体中文](README.md) | English

Seltrans is an AI-assisted English reading and learning companion for the Linux desktop. It is designed for Chinese-speaking readers who regularly work with English documentation, source code discussions, technical books, papers, and articles.

Select a word, sentence, or passage, press `Alt+Q`, and get the help you need without leaving what you are reading. Understand the text, discover useful vocabulary and expressions, and save them together with their original reading context.

**Read → Understand → Discover → Save → Remember**

> Current target: Fedora / GNOME / Wayland · English → Simplified Chinese · Bring your own OpenAI-compatible API.

![Passage mode: highlighted original text, translation and reading notes](docs/assets/screenshots/passage-mode.webp)

[Quick start](#quick-start) · [Features](#features) · [Privacy](#privacy) · [Roadmap](#roadmap) · [Feedback](#feedback)

## Why Seltrans?

A translation can help you finish a paragraph. But what happens when you encounter the same unfamiliar expression tomorrow?

Seltrans is built for people who want to read the original English, not simply replace it with Chinese. Rather than interrupting your reading with a separate dictionary or language-learning session, it helps you discover and collect useful language as you encounter it in real work.

- **Read where you already work.** Use a desktop shortcut from applications that expose the Wayland primary selection, such as compatible browsers, PDF readers, editors, and terminals.
- **Understand language in context.** Learn what a word or expression means in the passage you are actually reading, not just its most common dictionary definition.
- **Build your own learning material.** Save the words, phrases, and patterns you care about, with the context that made them worth saving.

## Quick start

### 1. Install

#### Option A: Prebuilt Fedora RPM (Recommended on Fedora 44 `x86_64`)

Install the prebuilt RPM directly from [GitHub Releases](https://github.com/yushun1990/seltrans/releases/latest) with DNF (pulls `wl-clipboard`, `gtk4`, `libadwaita`, and recommended keyring & speech helpers `libsecret`, `pipewire-utils`, and `espeak-ng`):

```bash
sudo dnf install https://github.com/yushun1990/seltrans/releases/download/v0.1.4/seltrans-0.1.4-1.fc44.x86_64.rpm
```

A portable Linux binary archive (`seltrans-0.1.4-x86_64-unknown-linux-gnu.tar.gz`) and `SHA256SUMS` are also attached to the release (requires `glibc >= 2.39`, `gtk4`, `libadwaita`, and `wl-clipboard`).

#### Option B: Build from source or build a local RPM (other Fedora versions / architectures)

On Fedora, install the build dependencies, clone the repository, and build a local RPM:

```bash
sudo dnf install git rust cargo gcc gtk4-devel libadwaita-devel wl-clipboard pipewire-utils espeak-ng pkgconf-pkg-config rpm-build desktop-file-utils python3

git clone https://github.com/yushun1990/seltrans.git
cd seltrans
./scripts/build-rpm.sh
sudo dnf install ./target/rpm/RPMS/$(uname -m)/seltrans-*.rpm
```

Alternatively, build binaries without installing an RPM:

```bash
cargo build --release --locked
```

This produces `target/release/seltrans` and `target/release/seltrans-trigger`.

### 2. Configure an AI provider

Seltrans uses an OpenAI-compatible chat-completions API for translation and language analysis. You supply the endpoint, model, and credentials; your provider may charge for usage.

#### Graphical setup wizard (Recommended)

Launch **Seltrans** from the GNOME app grid, or run:

```bash
seltrans settings
```

In **AI Provider Settings**:

1. Pick a provider preset (**DeepSeek**, **OpenAI**, **SiliconFlow**, **DashScope**, **Ollama local**, or custom OpenAI-compatible URL);
2. Paste your **API Key** (encrypted in **GNOME Keyring**, never written in plaintext to `config.toml`);
3. Click **Test Connection** to verify your endpoint, model, and key, then click **Save & Activate** — Seltrans automatically creates `~/.config/seltrans/config.toml` and activates the provider immediately without restarting.

#### Manual configuration & environment variable (Optional)

If you prefer manual configuration, create `~/.config/seltrans/config.toml` (see `/usr/share/doc/seltrans/config.example.toml` or [docs/config.example.toml](docs/config.example.toml)):

```toml
provider = "openai-compatible"

[providers.openai-compatible]
base_url = "https://api.deepseek.com/v1"
model = "deepseek-chat"
api_key_env = "DEEPSEEK_API_KEY"
timeout_secs = 60
```

When no key is stored in GNOME Keyring, the resident reads the environment variable named by `api_key_env` (never place plaintext keys inside `config.toml`):

```bash
read -rs -p 'API key: ' DEEPSEEK_API_KEY; echo
export DEEPSEEK_API_KEY
seltrans
```

Running `seltrans` directly keeps its window hidden until triggered; press `Ctrl+,` inside the window anytime to adjust provider settings.

### 3. Set your desktop shortcut

In GNOME, open **Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts** and add:

| Setting | Value |
| --- | --- |
| Name | Seltrans |
| Command | `/usr/bin/seltrans-trigger` |
| Shortcut | `Alt+Q` |

For a source build, use the absolute path to `target/release/seltrans-trigger` instead. Resolve any conflicting shortcuts before proceeding.

Select some English text in your browser, press `Alt+Q`, and try saving a vocabulary item using the star button. Press `Esc` to return to reading.

### 4. Optional: start at login

For an RPM installation:

```bash
python3 /usr/share/seltrans/install-autostart.py
```

For a source checkout or extracted binary archive, run `python3 scripts/install-autostart.py` instead. If your API key is supplied by a launcher script, pass `--launcher /absolute/path/to/launcher` so the resident process receives the credentials at graphical login. Use `--disable` to remove the autostart entry.

See [desktop setup and troubleshooting](docs/M1.md) and the [provider configuration example](docs/config.example.toml). If a lookup fails, check that the resident is running, the selected application supports primary selection, and the configured provider credentials and model are valid.

## Features

### 1. Contextual passage translation

Select a sentence or paragraph to see a natural Chinese translation while keeping the original English in view. Blue highlights mark selected vocabulary; amber highlights mark useful expressions. The original and translation can collapse into a compact header as you scroll through the notes, leaving more room to focus on learning.

Click **朗读** to hear the original passage or select a sentence within it first to hear just that sentence. Click **停止** to stop. The collapsed header and saved notebook contexts also offer playback. Source text uses the optional [Kokoro neural voice](docs/KOKORO.md) (`af_heart`, American English) when installed, otherwise local Piper or `espeak-ng`. The resident preloads the model at startup. For faster first playback, [add ONNX Runtime to an existing Kokoro installation](docs/KOKORO.md#faster-playback-on-an-existing-installation). Kokoro prepares the opening locally after a passage lookup and starts playback only on click. Recent phrases stay in memory for replay until the view is closed or replaced. Hover over the playback button to check the active engine. You can start listening while translation is pending.

### 2. Selective vocabulary, not a word dump

Seltrans picks out relatively difficult, uncommon, technical, or contextually significant words. Notes explain their meaning in the current passage, include the canonical form plus British DJ and US transcriptions when available, and let you listen to pronunciation or save an item for later.

![Vocabulary and contextual meanings below the collapsed passage header](docs/assets/screenshots/vocabulary.webp)

### 3. Learn expressions, not just individual words

Knowing every word in a sentence does not necessarily mean understanding the sentence. Seltrans also identifies phrasal verbs, idioms, collocations, fixed expressions, sentence patterns, and technical usages.

For instance, `meet these challenges` means addressing challenges, not literally meeting them; `with authorization checkpoints` is explained in the context of a discovery protocol.

The guiding principle is **selective vocabulary, thorough expression analysis**. The goal is to surface meaningful language without inventing unnecessary notes or listing every token.

![Usage notes for expressions such as “meet these challenges”](docs/assets/screenshots/expressions.webp)

### 4. A dedicated single-word lookup

Select one word to open a compact dictionary-style view automatically. Get common Chinese meanings grouped by part of speech, offline British DJ and US transcriptions when available, pronunciation playback, and one-click saving. No manual mode switching is needed.

Pronunciation uses cached US dictionary audio where available, with local Piper (if installed) or eSpeak NG fallback. British DJ notation comes from [Britfone](https://github.com/JoseLlarena/Britfone) and US IPA from ipa-dict/CMUdict. Passage notes label British lemma readings when the selected form is missing. Existing notebook entries pick up British transcriptions by headword automatically.

![Word mode: IPA, pronunciation and Chinese definitions](docs/assets/screenshots/word-mode.webp)

### 5. A personal notebook built from real reading

Save more than words: collect phrasal verbs, idioms, collocations, expressions, and sentence patterns. The notebook retains passage contexts, deduplicates repeated items while preserving distinct contexts, supports search and category filters, and allows pronunciation playback and deletion with Undo.

Your learning material is stored in local SQLite, without a Seltrans account. Return to the original context to remember why you saved an item in the first place.

![Personal learning notebook: definitions, search and reading contexts](docs/assets/screenshots/notebook.webp)

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Alt+Q` | Analyze the current primary selection (configured in GNOME) |
| `Ctrl+C` | Copy selected text, or the translation / definitions |
| `Ctrl+S` | Save or remove the current word in Word mode |
| `Ctrl+B` | Open or close the notebook |
| `Ctrl+,` | Open or close AI provider settings |
| `Ctrl+F` | Search the notebook |
| `Ctrl+R` | Retry the current request |
| `Esc` | Return from the notebook or hide the result window |
| `Ctrl+Q` | Quit the resident application |

## Privacy

Seltrans does not watch the clipboard or automatically translate changing selections. Text is captured only when you explicitly invoke the shortcut. The selected text is sent to your configured analysis provider; remote providers may process or retain it according to their own policies. Word and phrase playback may fetch dictionary audio on demand. Reading a passage aloud uses local speech synthesis only. Avoid submitting confidential text to an untrusted endpoint.

| Default location | Purpose |
| --- | --- |
| `~/.config/seltrans/config.toml` | Provider configuration (created automatically on save; stores fallback env-var name, never plaintext secrets) |
| OS Secret Store (GNOME Keyring) | Encrypted API key saved via the graphical setup wizard |
| `~/.local/share/seltrans/vocabulary.db` | Saved learning items and reading contexts |
| `~/.cache/seltrans/audio/` | Cached pronunciation audio |
| `$XDG_RUNTIME_DIR/seltrans/` | Private IPC socket and lock |

The configuration, data, and cache paths respect their corresponding XDG environment variables. Local notebook storage does not mean the AI translation is offline; an accessible configured endpoint is required for analysis.

## Built for the Linux desktop

Seltrans is written in Rust with GTK4 and libadwaita. A lightweight, GUI-free trigger reads the Wayland primary selection before focus changes, then sends it through a private Unix socket to the resident application. The same result window is reused for subsequent lookups.

```text
Select text → Alt+Q → seltrans-trigger → local IPC → resident window
                                                    ├─ Word lookup
                                                    ├─ Passage analysis
                                                    └─ Local notebook
```

GNOME owns the global shortcut; Seltrans does not introduce a separate global-hotkey daemon. See the [architecture](docs/ARCHITECTURE.md) and [resident interaction ADR](docs/adr/0001-resident-shortcut-model.md) for details.

## Roadmap

The reading-to-notebook workflow is implemented. The project is still in early development; Fedora desktop acceptance and release packaging validation remain ongoing.

Next priorities:

- Streamlined first-run configuration for Fedora users and planned COPR repository distribution.
- FSRS-based spaced repetition for words and expressions saved from real reading.
- A personal difficulty model that progressively adapts vocabulary selection to what the learner already knows.
- Continued improvement of pronunciation, desktop compatibility, and responsiveness.

Personalized difficulty selection and spaced repetition are planned features, not features available today. Other desktop environments, additional language pairs, OCR, browser extensions, and cloud synchronization are not currently promised.

See the [full roadmap](docs/ROADMAP.md) and [product requirements](docs/PRODUCT.md).

## Feedback

If you regularly read English technical content on Linux, your experience is especially valuable. Try Seltrans in your ordinary reading workflow and tell us what helps, what interrupts your reading, and what language knowledge is missing or unnecessary.

[Report a bug or suggest an improvement](https://github.com/yushun1990/seltrans/issues). Include your Fedora version, desktop/session type, installation method, and reproduction steps where relevant. Redact API keys, private text, and other sensitive information.

If Seltrans helps you read and learn, consider starring the repository.

## License

Seltrans is released under the [MIT License](LICENSE). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for attribution and licensing details covering bundled `Britfone` and `ipa-dict` / `CMUdict` pronunciation data and third-party dependencies.
