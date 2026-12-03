# seltrans

> A context-aware English reading and learning assistant for Linux (Fedora / GNOME / Wayland) that translates selected text, highlights noteworthy words and expressions inline, plays clear dictionary pronunciation, and turns reading discoveries into a local personal notebook.

seltrans is **not just a translator**. Translation is the entry point; the core loop is:

```text
Reading -> Understand -> Discover -> Capture -> Remember
```

Select any English word, sentence, or paragraph in your browser, PDF reader, editor, or terminal, press a single desktop shortcut (`Alt+Q`), understand it in context, and save what is worth remembering — without clipboard monitoring or cold-starting a GUI window on every lookup.

---

## Screenshots

### Passage Mode — Inline Highlights, Translation & Reading Notes

Original text stays anchored on top with automatic color-coded bold highlights (**blue** for selective vocabulary, **amber** for expressions and phrases), followed by a natural Simplified Chinese translation, selective vocabulary notes, and exhaustive expression notes.

![Passage Mode](docs/assets/screenshots/passage-mode.png)

### Focus View — Auto-Collapsing Passage Header on Scroll

Scrolling down through the vocabulary and expression lists smoothly collapses the original text and translation into a single-line sticky bar, freeing the full window height to review language notes. Click the bar (or scroll up at the top of the list) to expand it back.

![Passage Mode Collapsed](docs/assets/screenshots/passage-collapsed.png)

### Word Mode — Offline US IPA, Real-Human Pronunciation & POS Meanings

Single-word selections automatically open a clean lexical view with offline US IPA (`ipa-dict` / CMUdict), real-human US dictionary audio playback (cached locally, with offline Piper / `espeak-ng` fallback), common Simplified Chinese meanings grouped by part of speech, and one-key save (`Ctrl+S`).

![Word Mode](docs/assets/screenshots/word-mode.png)

### Personal Learning Notebook (`单词本`)

Save not only single words, but also **phrasal verbs, idioms, collocations, expressions, and sentence patterns** to a local SQLite database (`~/.local/share/seltrans/vocabulary.db`). Repeated saves across different passages deduplicate automatically while preserving every original reading context with inline highlights, live search (`Ctrl+F`), category filters, pronunciation playback, and instant Undo on delete.

![Personal Learning Notebook](docs/assets/screenshots/notebook.png)

---

## Product Principles

- **Explicit invocation only.** seltrans never monitors or translates on clipboard/selection changes.
- **One shortcut everywhere.** GNOME owns the global shortcut (`Alt+Q`); `seltrans-trigger` captures the Wayland primary selection *before* focus shifts to the popup.
- **Resident single-instance window.** Repeated `Alt+Q` sends text over a private Unix socket to the already-running GTK4/libadwaita process and reuses one result window — no repeated GTK cold starts.
- **Automatic Word vs. Passage mode.** Single words open the lexical card; multi-word passages open contextual translation and reading analysis.
- **Vocabulary is selective; expressions are exhaustive.** Common words are not mechanically dumped, while phrasal verbs, idioms, slang, collocations, non-literal meanings, and sentence patterns are surfaced thoroughly.
- **Dictionary facts and LLM reasoning stay separate.** Offline US IPA comes from `ipa-dict` (CMUdict-derived); LLMs never invent authoritative phonetics.
- **Local-first learning data.** Your notebook lives in local SQLite under `$XDG_DATA_HOME/seltrans/vocabulary.db`, with no cloud account required.

---

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Alt+Q` *(GNOME global)* | Capture current primary selection and analyze in the resident window |
| `Ctrl+C` | Copy highlighted text, or copy the translation / word definitions when nothing is selected |
| `Ctrl+S` | Save / remove current word in Word mode |
| `Ctrl+B` | Open or close the personal notebook (`单词本`) |
| `Ctrl+F` | Focus the search bar inside the personal notebook |
| `Ctrl+R` | Retry the current translation / lookup request |
| `Esc` | Return from Notebook to the previous reading page, or hide the window |
| `Ctrl+Q` | Quit the resident `seltrans` process |

---

## Installation (Fedora / GNOME / Wayland)

### Prerequisites

```bash
sudo dnf install rust cargo gcc gtk4-devel libadwaita-devel wl-clipboard pipewire-utils espeak-ng pkgconf-pkg-config rpm-build desktop-file-utils
```

### Option 1: Build and install Fedora RPM (Recommended)

```bash
./scripts/build-rpm.sh
sudo dnf install ./target/rpm/RPMS/$(uname -m)/seltrans-*.rpm
```

This installs `/usr/bin/seltrans`, `/usr/bin/seltrans-trigger`, the GNOME desktop launcher entry, `/usr/share/seltrans/install-autostart.py`, docs, and `ipa-dict` licenses.

### Option 2: Build from source

```bash
cargo build --release --locked
```

This builds `target/release/seltrans` (the resident GTK4/libadwaita app) and `target/release/seltrans-trigger` (the GUI-free Wayland trigger).

---

## Configuration & Setup

### 1. Configure your OpenAI-compatible provider (e.g. DeepSeek)

Copy [docs/config.example.toml](docs/config.example.toml) to `~/.config/seltrans/config.toml`:

```toml
provider = "openai-compatible"

[providers.openai-compatible]
base_url = "https://api.deepseek.com/v1"
model = "deepseek-chat"
api_key_env = "DEEPSEEK_API_KEY"
timeout_secs = 60
```

Export your API key in the environment that starts `seltrans` (never store plaintext keys inside `config.toml` or SQLite).

### 2. Bind `Alt+Q` in GNOME

Open **Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts** and add:

- **Name**: `seltrans`
- **Command**: `/usr/bin/seltrans-trigger` *(or `/absolute/path/to/seltrans/target/release/seltrans-trigger` if built from source)*
- **Shortcut**: `Alt+Q`

### 3. Start automatically at GNOME login

```bash
python3 scripts/install-autostart.py
```

At your next graphical login, Seltrans starts with its window hidden. If you use a wrapper script to export your API key before launching `seltrans`, pass `--launcher /absolute/path/to/launcher`. To disable login startup, run `python3 scripts/install-autostart.py --disable`. See [docs/M1.md](docs/M1.md) for current-session startup details.

---

## Local Data & Privacy

| Path | Purpose |
| --- | --- |
| `$XDG_CONFIG_HOME/seltrans/config.toml` (`~/.config/seltrans/config.toml`) | Provider endpoint, model, timeout, and API-key env var name |
| `$XDG_DATA_HOME/seltrans/vocabulary.db` (`~/.local/share/seltrans/vocabulary.db`) | Local SQLite personal learning notebook (items + reading contexts) |
| `$XDG_CACHE_HOME/seltrans/audio/` (`~/.cache/seltrans/audio/`) | Cached US dictionary MP3 pronunciation recordings |
| `$XDG_RUNTIME_DIR/seltrans/` | Private single-instance Unix socket and advisory lock |

Only explicitly selected text is sent to your configured LLM endpoint, and pronunciation audio is fetched only when you explicitly click a play button (with automatic offline fallback to local Piper TTS if installed, or `espeak-ng`).

---

## Current Architecture & Status

```text
Start `seltrans` once per session (at login or manually)
Alt+Q -> lightweight GUI-free `seltrans-trigger` reads primary selection
  -> local Unix socket IPC to the running `seltrans` instance
  -> reuse and update the single GTK4/libadwaita result window
  -> deterministic Word vs. Passage classifier
  -> Passages: async structured analysis (translation + inline highlights
     + selective vocabulary + exhaustive expressions + collapsible header)
  -> Words: part-of-speech Chinese meanings + offline US IPA
  -> Speech: cached dictionary US MP3 -> optional local Piper -> eSpeak NG
  -> Notebook: explicit save/unsave to local SQLite with context history & search
```

Milestones **M1** (resident IPC shell), **M2** (passage translation), **M3** (reading analysis & UI polish), **M4** (single-word lexical view & pronunciation), and **M5** (personal SQLite notebook) are implemented on the current branch; **M8** (FSRS spaced repetition review) is planned next.

---

## Repository Documents

- [Product requirements](docs/PRODUCT.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Roadmap](docs/ROADMAP.md)
- [UI wireframe reference](docs/UI_REFERENCES.md)
- [M1 Fedora setup and acceptance](docs/M1.md)
- [M2 passage translation setup and acceptance](docs/M2.md)
- [M3 reading analysis setup and acceptance](docs/M3.md)
- [Provider config example](docs/config.example.toml)
- [ADR 0001: resident shortcut model](docs/adr/0001-resident-shortcut-model.md)

## Non-goals for v0.1

- OCR / screenshot translation
- browser extensions
- automatic clipboard monitoring
- full Anki replacement
- cloud accounts / sync
- custom global-shortcut daemon
- dozens of translation providers
- learning analytics dashboards
