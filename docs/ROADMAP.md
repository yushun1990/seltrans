# Roadmap

The roadmap is organized as vertical slices. A milestone should produce a usable behavior, not merely another abstraction layer.

## Current priority — Release and real-user validation

seltrans already has a useful reading-to-notebook workflow. The immediate product goal is to make that workflow easy for other Linux users to discover, install, configure, and use in daily reading.

The initial audience remains Chinese-speaking learners who read English technical documentation, books, articles, and papers on Fedora / GNOME / Wayland.

Positioning: **Turn everyday reading into language learning.** Translation is the entry point, not the entire product.

The release and adoption track (R1–R3) below complements the engineering milestones (M0–M9); it does not renumber or replace them. Prioritize R1 before adding nonessential capabilities. M8 remains the next major learning feature and may proceed alongside early user validation; it is not a prerequisite for the first public release. Use real-user feedback to prioritize M6, M7, M9 and later expansion.

## M0 — Repository bootstrap

- [x] Product vision and requirements
- [x] Architecture boundaries
- [x] Initial roadmap
- [x] Minimal Rust crate
- [x] CI: format / check / test (workflow added; green run pending)
- [x] Development prerequisites for Fedora documented
- [x] Initial UI wireframe and interaction ADR recorded

Exit condition: a clean baseline repository that agents and humans can build on without re-inventing product intent.

## M1 — Selection to native window

Implementation proposed in the M1 PR; Fedora desktop acceptance is still pending.
See [M1 setup and manual acceptance](M1.md).

Goal:

```text
start seltrans once -> select text -> Alt+Q -> send selection to existing GTK window
```

Tasks:

- [x] SelectionProvider trait
- [x] `wl-paste --primary --no-newline` backend
- [x] resident GTK application and a lightweight CLI/trigger invocation path
- [x] local IPC (private Unix socket)
- [x] capture selection before focus shifts to the popup
- [x] reuse the same result window on every repeated invocation (code path; desktop check pending)
- [x] manual-resident startup behavior and clear not-running error
- [ ] integration tests for repeated triggers, stale provider results, window reuse (manual checks pending)
- [x] empty-selection error
- [x] word/passage classifier
- [x] GTK4/libadwaita application shell
- [x] provider loading/result/error states (delivered in M2)
- [x] documented GNOME `Alt+Q` custom-shortcut setup

Exit condition: after one manual start, repeated shortcuts show the current selection in the same GTK window, without repeating GUI initialization or creating duplicate windows.

## M2 — Passage translation

Implementation proposed in the M2 PR; Fedora desktop acceptance is still pending.
See [M2 setup and manual acceptance](M2.md).

Goal:

```text
select passage -> Alt+Q -> Chinese translation
```

Tasks:

- [x] config loading
- [x] OpenAI-compatible provider
- [x] API key from environment
- [x] async request without blocking GTK
- [x] timeout/cancellation (per-request timeout; stale completions fenced by invocation sequence)
- [x] structured response validation
- [x] original + translation view

Exit condition: useful passage translation works end to end (code complete; desktop check pending).

## M3 — Reading analysis

Implementation proposed in the M3 PR; Fedora desktop acceptance is still pending.
See [M3 setup and manual acceptance](M3.md).

Goal:

```text
passage -> translation + selected difficult words + useful expressions
```

Tasks:

- [x] structured analysis schema v1
- [x] selective vocabulary extraction
- [x] idioms
- [x] slang
- [x] phrasal verbs
- [x] collocations
- [x] contextual meanings
- [x] sentence patterns
- [x] technical/non-literal usages
- [x] compact passage UI

Guardrail:

> Vocabulary is selective; expressions are exhaustive.

Exit condition: the result teaches useful language without dumping every token (code complete; desktop check pending).

## Post-M3 — Result window polish

Presentation-only slice taken before M4: the resident window should read
as a finished GNOME app rather than a debug view.

- [x] first-run status page explaining the select-then-Alt+Q flow
- [x] card-based source/translation sections inside an `AdwClamp` reading column
- [x] boxed-list vocabulary/expression rows with kind pills
- [x] error banner with one-click retry; empty-selection notice
- [x] window subtitle reflecting passage/word mode
- [x] per-user graphical login startup with the resident window hidden
- [x] single-page passage reading flow with inline keyword/expression highlights and copy actions

Exit condition: analysis, fencing and resident behavior unchanged; only
presentation and error surfacing changed.

## M4 — Single-word experience

Goal:

```text
select one word -> detailed lexical/context view
```

Tasks:

- lemma normalization
- DictionaryProvider boundary
- [x] offline US IPA from ipa-dict
- [x] offline British DJ transcriptions from Britfone in word, passage vocabulary and notebook views
- [x] common Chinese meanings grouped by part of speech
- contextual meaning from analysis provider
- examples
- [x] on-demand US pronunciation playback (cached dictionary audio with local Piper / eSpeak NG offline fallback)

Exit condition: single-word lookup is fast and materially better than generic translation.

## M5 — Personal notebook

Goal:

```text
result -> save useful item -> find it later with original context
```

Tasks:

- [x] SQLite repository (`$XDG_DATA_HOME/seltrans/vocabulary.db`)
- [x] XDG data path
- [x] LearningItem model (`SavedLearningItem`, `SavedContext`, `SaveDraft`)
- [x] item kinds beyond words (words, phrasal verbs, idioms, collocations, expressions, sentence patterns)
- [x] save action (`☆` / `★` in word mode, passage vocabulary, and passage expressions; `Ctrl+S` in word mode)
- [x] duplicate handling (dedup by `(kind, canonical_key)` with safe context unsave)
- [x] context history (multiple reading passages preserved per item with highlighted quotes)
- [x] notebook browse/search UI (in-window `单词本` view with `Ctrl+B`, search `Ctrl+F`, kind filter chips, pronunciation, and delete with Undo)

Exit condition: saved knowledge is durable and retains why it mattered.

## M6 — Pronunciation and speech polish

- dictionary audio where available
- SpeechProvider abstraction
- [x] optional local Kokoro neural sentence playback with Piper and eSpeak NG support
- [x] local sentence and passage playback with a stop control in reading and saved contexts
- playback state/error UX

Exit condition: pronunciation is dependable enough for daily learning use.

## M7 — Personal difficulty model

- known/learning/mastered state
- avoid repeatedly surfacing mastered vocabulary
- combine lexical difficulty + user history + context
- tune selection density

Exit condition: analysis becomes visibly personalized to the learner.

## M8 — Review

- FSRS integration
- review state
- review events
- words + expressions + patterns
- daily review UX

Exit condition: saved reading discoveries can be retained through spaced repetition.

## M9 — Latency optimization

Measure and tune the already resident architecture; **do not defer residency or IPC until M9**.

Potential work:

- persistent HTTP client reuse
- dictionary cache
- warm-request performance instrumentation
- prewarmed model/provider connection where possible

Exit condition: common invocations feel immediate, without unnecessary architectural complexity.

## R1 — First public release and Fedora onboarding (P0)

Goal:

```text
discover seltrans -> install without a compiler -> configure -> first successful Alt+Q -> save a learning item
```

Tasks:

- [x] Choose a project license and add LICENSE; audit attribution and redistribution terms for bundled dependencies, IPA data, and other distributed assets.
- [x] Publish a tagged v0.1.0 GitHub Release with release notes, prebuilt Fedora RPMs for verified architectures (`fc44` `x86_64` RPM + Linux `x86_64` tarball), and checksums (`SHA256SUMS`).
- [ ] Automate release builds and validate packages on clean supported Fedora installations; document supported Fedora versions and architectures rather than promising untested compatibility.
- [ ] Set up a Fedora COPR repository for DNF installation and updates; verify actual install/upgrade instructions before publishing them.
- [x] Simplify first-run provider setup: guide users through endpoint, model, credentials and connection testing; explain that users supply their own provider and may incur API costs. Keep secrets in environment variables or an OS secret store, not plaintext configuration or the learning database.
- [ ] Guide users through GNOME shortcut setup, including conflicts, and optional login startup. Keep GNOME responsible for global shortcuts; preserve the resident app and lightweight trigger contract.
- [ ] Provide actionable errors for missing credentials, unavailable selection, provider failure, and a non-running resident.
- [ ] Complete outstanding desktop acceptance for M1–M5 on the declared platform; verify repeated selection, rapid invocations, word/passage modes, pronunciation, notebook persistence, update and uninstall behavior. Preserve learning data across upgrades and ordinary uninstall.
- [ ] Put a 20–30 second demo GIF/video and a concise install/quick-start section near the top of the README. Show selection, Alt+Q, contextual notes, pronunciation and saving an expression with its reading context.
- [ ] Add a Chinese README, link language versions, improve GitHub repository description/topics, and document privacy, platform limits, provider setup, and how to report bugs.

Exit condition: a new user on a supported Fedora/GNOME/Wayland system can install a published binary package, configure a supported provider, translate a passage, look up a word and save a learning item without building from source or reading architecture documents. The maintainer has verified the advertised installation paths.

## R2 — Early users and feedback (P0)

Goal: validate the product through actual repeated use rather than stars alone.

Tasks:

- [ ] Invite early Chinese-speaking Linux users through V2EX and relevant Linux communities; then share the demo in r/Fedora and r/gnome, following each community's posting rules.
- [ ] State the current English-to-Simplified-Chinese scope, supported desktop environment, and bring-your-own-provider requirement clearly in announcements.
- [ ] Provide a lightweight issue/feedback template covering desktop environment, Fedora version, installation, provider setup and reading workflow; ask users to redact selections, credentials and personal information.
- [ ] Prioritize onboarding blockers, selection reliability, translation quality, warm-invocation responsiveness and notebook usability based on reported friction.
- [ ] Ask willing early users for follow-up feedback after one week and one month; use aggregate public release downloads and voluntary feedback, not default telemetry.
- [ ] Treat ten external users who report sustained daily or near-daily use over a month as an aspirational validation target, not a release gate or a claim of measured adoption.

Exit condition: external users can independently install and use seltrans, recurring feedback identifies the most valuable improvements, and the maintainer can distinguish installation problems from product-value problems.

## R3 — Broader distribution and reach (P1/P2)

Tasks:

- [ ] After R1/R2, share a polished release with GNOME Discourse, relevant Rust/Linux communities, and Show HN where appropriate.
- [ ] Approach Linux software media and directories (e.g. OMG! Linux, It's FOSS, LinuxLinks, Awesome Linux Software) once the release meets their current submission requirements.
- [ ] P1: evaluate configurable target language and UI localization based on demonstrated demand; keep the initial English-to-Chinese workflow working. Validate prompts, rendered notes and notebook/review behavior for any newly advertised language.
- [ ] P2: prototype Flathub/Flatpak packaging and verify sandbox-compatible primary selection, global shortcut invocation, resident IPC, startup, audio and data access before committing to distribution. Do not introduce broad sandbox permissions or compromise explicit invocation just to ship a package.
- [ ] P2: evaluate other distributions and desktop environments (including KDE/Wayland) against the selection/shortcut/resident-window contract; advertise support only after end-to-end acceptance.

Exit condition: distribution and supported-language/platform coverage expand only where the actual user workflow remains reliable and maintenance cost is justified.

Suggested rollout (relative, not fixed deadlines): week 1 release and onboarding; week 2 invite early users; week 3 resolve feedback-driven blockers; week 4 begin broader outreach if release readiness is proven. The month-long retention check follows the first cohort. Do not delay an otherwise ready release for optional packaging, localization or media coverage.

## Later / optional

- native Wayland selection backend
- OCR / screenshot translation
- browser integration
- import/export
- Anki interoperability
- additional desktop environments (see R3 for validation)
- other source/target languages (see R3 for target-language expansion)
- sync

These should not delay the core English-reading workflow.
