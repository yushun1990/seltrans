# UI References

## Initial wireframe

![seltrans four-surface wireframe](assets/seltrans-wireframe.svg)

The wireframe presents four conceptual views:

1. **Passage Mode** — original, natural translation, a small list of selected difficult words, and useful expressions/language notes.
2. **Word Mode** — headword/lemma, UK/US pronunciation, definitions, contextual meaning, source sentence, examples, and one-click save.
3. **Notebook** — saved words, idioms, phrasal verbs, expressions and patterns with reading context and review status.
4. **Review** — a recall-first learning card with spaced repetition.

This is a **directional UX reference**, not a final GTK layout or exact screen specification. The SVG is a vector rendering of the four-panel concept and can be adapted to libadwaita design conventions.

## Important interaction details not visible in the wireframe

- User selects text in Papers, Firefox, terminal, or editor, then presses **Alt+Q**.
- The hidden resident starts at graphical login if the XDG autostart entry is installed, or on manual launch.
- After that, repeated shortcuts send selected text to the resident app over IPC.
- **The same existing result window** is refreshed; do not cold-start GTK or create one window per invocation.
- Selection capture precedes moving focus to the result window.
- Paragraph mode keeps vocabulary selective, while showing meaningful idioms, slang, phrasal verbs, collocations and unusual sentence patterns.
- Passages open on a two-region reading page without top tabs: original text first (with color-coded bold inline highlights for discovered vocabulary and expressions) and Chinese translation directly below, followed by an independent scrollable notes area for 重点词汇 and 表达与用法. Scrolling down through the notes smoothly collapses the top original/translation cards into a single-line summary bar (clickable to expand, or auto-expanded when scrolling up at the top of the notes list), giving maximum reading space to the word and expression lists. Each text card offers a copy action, `Ctrl+C` copies the highlighted text or the primary result, `Ctrl+R` retries, `Esc` returns from Notebook to Reading or hides the window, and the main menu includes an explicit Quit.
- The original passage and each saved context have a 朗读 / 停止 button. Selecting part of the English text limits playback to that range. A linked control remains visible when the passage collapses.
- Single-word queries display common Chinese meanings grouped by part of speech alongside an explicit `收藏` action (`Ctrl+S`). Word view, passage vocabulary, and literal expressions offer US pronunciation playback (real-human dictionary recordings cached locally under `$XDG_CACHE_HOME/seltrans/audio`, automatically falling back offline to local Piper neural TTS when installed or `espeak-ng`), with offline British DJ and US transcriptions where available. The word and vocabulary playback buttons specify US audio.
- Only explicit user saves (`☆` / `★`) create learning items in local SQLite (`$XDG_DATA_HOME/seltrans/vocabulary.db`), retaining reading context and deduplicating across passages; no passive clipboard logging.
- The **单词本** surface is integrated into the same resident window via the header-bar button or `Ctrl+B`, offering live search (`Ctrl+F`), kind filter chips, pronunciation playback, expandable highlighted context quotes, and delete with Undo.
- The **设置** (`Settings`) surface is integrated into the same resident window (`Ctrl+,`, header gear icon, main menu, welcome-page card, and error-card setup button) with two focused groups: **API 请求配置** (a provider summary row that opens a modal dialog with a geometric brand-logo grid for DeepSeek, OpenAI, Qwen, SiliconFlow, Kimi, Zhipu, Ollama, and Custom endpoints, auto-filling URL/model, GNOME Keyring API key storage, connection testing, and request-timeout adjustment) and **快捷键配置** (interactive key-recorder rows for the GNOME global trigger shortcut and customizable window shortcuts stored in `[shortcuts]`). Theme configuration and Review (spaced repetition) remain planned extensions.

- The application ships its own Freedesktop hicolor brand icon (`io.github.yushun1990.seltrans`, plus `io.github.yushun1990.seltrans-symbolic`) featuring a continuous-curvature obsidian squircle with a crisp alabaster open reading page on the left and three ascending cyan-to-emerald knowledge leaves fanning upward on the right. It is used by the `.desktop` launcher, login autostart entry, GTK window icon, welcome `AdwStatusPage` (with an in-memory Cairo vector fallback when run outside an installed icon prefix), and the `关于 Seltrans` (`AdwAboutWindow`) dialog in the main menu.

See [ADR 0001](adr/0001-resident-shortcut-model.md) and [Product Requirements](PRODUCT.md).
