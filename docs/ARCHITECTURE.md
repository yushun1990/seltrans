# Architecture

## 1. Architecture goal

Keep the first version small while preserving boundaries that matter for correctness, latency, and future replacement of external services.

The system is organized around one explicit user action:

```text
desktop shortcut
    -> selection capture
    -> selection classification
    -> analysis pipeline
    -> native result UI
    -> optional learning persistence
```

## 2. Initial runtime shape

**Accepted ADR:** [0001 — Resident shortcut model](adr/0001-resident-shortcut-model.md).

GNOME launches `seltrans` at graphical login when the per-user XDG autostart entry is installed. Users can also launch it manually. The running application owns GTK, its one reusable result window, current request state, configuration, provider clients, and learning storage. A lightweight per-invocation trigger — the separate `seltrans-trigger` executable — reads the active selection **before any focus change** and sends that exact text to the resident instance over local IPC.

```text
GNOME Alt+Q
    |
    v
lightweight trigger -- read current selection BEFORE changing focus
    |
    +--> IPC request (selection + request id)
              |
              v
      resident seltrans process (started once)
              |
              +--> reuse existing GTK result window
              +--> SelectionClassifier
              +--> AnalysisService
              |       +--> Translation / LLM provider
              |       +--> Dictionary provider
              |       +--> Speech provider (on demand)
              +--> LearningRepository (SQLite)
```

The trigger is the separate `seltrans-trigger` binary built from the GUI-free `seltrans-core` crate (selection, classification, domain vocabulary, IPC transport). The resident `seltrans` binary is the only target that depends on GTK/libadwaita, so "the trigger never touches GTK" holds by construction rather than by convention, and CI asserts the trigger binary links no GUI libraries. A per-user Unix-domain socket under `XDG_RUNTIME_DIR`, guarded by an advisory `flock`, provides the simplest robust single-instance mechanism; no general background service framework is necessary.

The resident starts hidden in both modes. The trigger exits with a diagnostic if the resident is unavailable. Closing the window hides it for reuse. Explicit Quit ends the process for the current session.

## 3. Core boundaries

### 3.1 SelectionProvider

Responsibility:

- obtain the text explicitly requested by the user.

Initial implementation:

- execute `wl-paste --primary --no-newline`.

Future implementations may use native Wayland protocols or platform-specific APIs.

This interface must not imply clipboard monitoring.

### 3.2 SelectionClassifier

Responsibility:

- classify the selected text into an interaction mode.

Initial modes:

- `Word`;
- `Passage`.

The classifier should be deterministic where obvious and may use lexical heuristics.

Do not spend an LLM request merely to decide whether a clearly single lexical token is a word.

### 3.3 AnalysisService

Orchestrates translation and learning analysis.

For passage mode it returns:

- translation;
- selected vocabulary;
- expressions/language notes.

For word mode it returns:

- lexical facts;
- contextual meaning;
- examples;
- pronunciation metadata where available.

The service should merge provider results without erasing provenance or confidence.

### 3.4 TranslationProvider

Responsibilities:

- translate passages;
- explain contextual meaning;
- identify difficult/contextually important vocabulary candidates;
- identify expressions, idioms, slang, collocations, and sentence patterns.

Initial provider target:

- OpenAI-compatible endpoint.

The application should request structured output and validate it before use.

### 3.5 DictionaryProvider

Responsibilities:

- canonical headword / lemma when supported;
- IPA;
- parts of speech;
- concise lexical definitions;
- pronunciation-audio metadata where supported.

Dictionary data is distinct from LLM analysis.

The application should not present LLM-generated IPA as authoritative dictionary data.

Word and vocabulary views look up the selected spelling independently in two
offline wordlists in `seltrans-core::pronunciation`. Britfone supplies British
pronunciations in DJ notation and ipa-dict (CMUdict-derived) supplies US IPA.
Passage notes explicitly label British lemma readings if the selected form is
missing. The notebook looks up the canonical word at display time to match
playback. Existing SQLite rows keep their optional US IPA as a fallback.
No schema migration, network fetch or LLM-generated transcription is needed.

### 3.6 SpeechProvider

Responsibilities:

- play or obtain pronunciation audio for a word or sentence.

Potential backends:

- dictionary audio;
- system TTS;
- Piper;
- remote TTS.

For words and phrases, the speech adapter plays US dictionary audio on demand, cached locally
under `$XDG_CACHE_HOME/seltrans/audio/` (via PipeWire `pw-play` / `ffplay` /
`mpg123` / `gst-play-1.0`), degrading automatically when offline to local Piper
neural TTS (if installed) and finally `espeak-ng`. A new selection, click, or
window hide supersedes any active fetch or playback. Missing audio tools or a
dictionary miss leave translation and meanings usable.

The original passage and notebook context buttons read the selected range of
the plain English label or its full text. They bypass dictionary requests and
the audio cache. When [Kokoro](KOKORO.md) and `pw-play` are available, the
resident preloads the model in a private Python child at startup. This idle
child receives no text. On an explicit passage invocation it prepares up to
three opening phrases in memory while translation runs.
Hovering over a reading control can prepare a different selection or notebook
quote. This uses only the text in the view. It never reads the clipboard.
A click starts the PipeWire player. The child reads normalized single-line
requests from stdin, sends length-prefixed 24 kHz mono float PCM blocks, and
marks completion with a zero length. Each phrase has at most 80 characters.
With the optional Python ONNX Runtime and eSpeak NG executable, the child
passes English text to the phonemizer via stdin in quiet mode. It feeds
the token IDs and length-specific style vector to the same Kokoro model.
This path prefers a short opening clause and can buffer up to 120 ms.
It shortens extended quiet spans inside phrases without internal punctuation.
The Sherpa path keeps balanced phrases and up to 800 ms of initial buffering.
Both trim edge padding, preserve pauses at punctuation, queue two phrases
ahead and retain the latest 12 in memory for replay. Cached continuations
need no buffering. The worker has no listening socket or
persistent audio files. Stop, replacement and window hide dispose of any
worker that received text, including its cache. A clean model preloads in
its place for the next lookup. Shutdown releases the idle model as well.
Runtime failures are surfaced to avoid repeating the passage in a different
voice. Without this installation the core splits text into chunks of up to
400 characters for local Piper or eSpeak NG, preferring sentence boundaries.
Temporary Piper WAVs are removed after playback. Stop, page changes, a new
selection and window hide invalidate queued chunks and interrupt both
synthesis and playback. IPC, configuration and notebook storage stay unchanged.

### 3.7 LearningRepository

Responsibilities:

- persist learning items;
- query/search items;
- deduplicate or associate repeated observations;
- persist review history later.

Initial backend:

- SQLite (`SqliteLearningRepository` in `seltrans-core::notebook`, using bundled `rusqlite` with `PRAGMA user_version = 1`, `foreign_keys = ON`, and `journal_mode = WAL`).
- Deduplicates by normalized `(kind, canonical_key)` while preserving multiple `learning_item_contexts` per saved item.
- Storage errors degrade gracefully in the resident window without interrupting selection or translation.

## 4. Domain model

The core model should use `LearningItem`, not `WordEntry`.

Conceptual Rust shape:

```rust
enum LearningItemKind {
    Word,
    PhrasalVerb,
    Idiom,
    Collocation,
    Expression,
    SentencePattern,
}

struct LearningItem {
    id: LearningItemId,
    kind: LearningItemKind,
    canonical: String,
    surface: String,
    meaning: String,
    contextual_meaning: Option<String>,
    source_text: Option<String>,
    source_translation: Option<String>,
    example: Option<String>,
    pronunciation: Vec<Pronunciation>,
}
```

This is a conceptual contract, not a frozen persistence schema.

### Pronunciation

```rust
struct Pronunciation {
    locale: String,          // e.g. en-US / en-GB
    ipa: Option<String>,
    audio: Option<AudioRef>,
}
```

The model must permit missing pronunciation facts instead of fabricating them.

## 5. Passage analysis model

A passage result should separate vocabulary from expressions.

```rust
struct PassageAnalysis {
    translation: String,
    vocabulary: Vec<VocabularyNote>,
    expressions: Vec<ExpressionNote>,
}
```

The source text is not part of the analysis result: the caller already
holds the selection that produced it, and the provider never echoes it
back.

Vocabulary is intentionally selective.

Expressions may contain:

- phrasal verb;
- idiom;
- slang;
- collocation;
- contextual meaning;
- sentence pattern;
- technical usage.

Each note should carry enough source span/context to render it meaningfully and save it as a learning item.

## 6. Structured LLM output

Do not parse prose heuristically if the provider can return structured JSON.

The LLM response contract should be versioned.

Conceptual payload:

```json
{
  "schema_version": 1,
  "translation": "...",
  "vocabulary": [
    {
      "surface": "acknowledged",
      "lemma": "acknowledge",
      "contextual_meaning": "响应/确认",
      "reason": "context-specific technical meaning"
    }
  ],
  "expressions": [
    {
      "surface": "not so much A as B",
      "kind": "sentence_pattern",
      "meaning": "与其说是 A，不如说是 B",
      "explanation": "..."
    }
  ]
}
```

Single-word queries have a dedicated prompt and a version 1 response containing
`senses` rows with a part of speech and a Chinese meaning. Both modes reuse the
same provider client, timeouts, and invocation sequence fence. Passage schema,
configuration and the trigger IPC format are unchanged.

The application validates size, required fields, and enum values.

Validation is split by criticality: the translation itself is validated
strictly and its failure rejects the response, while individual
vocabulary/expression notes are converted leniently — a malformed row or
an unknown `kind` is dropped instead of costing the user the translation
(degradable partial provider failure).

Do not let provider output directly become SQL rows or GTK widgets.

## 7. Data provenance

Some fields are facts; some are model interpretations.

The architecture should preserve that distinction.

Examples:

- IPA -> dictionary source;
- pronunciation audio -> dictionary/TTS provider;
- translation -> LLM provider;
- contextual meaning -> LLM analysis;
- review state -> local user data.

This becomes important when providers disagree or one provider is unavailable.

## 8. Local persistence

Use XDG locations.

Expected data directory:

```text
$XDG_DATA_HOME/seltrans/
```

Fallback:

```text
~/.local/share/seltrans/
```

Initial database:

```text
vocabulary.db
```

Expected high-level tables later:

- learning_items;
- learning_item_contexts;
- pronunciations;
- review_state;
- review_events.

Do not freeze the exact schema before the first vertical slice proves the UI/domain needs.

## 9. Configuration and secrets

Expected configuration:

```text
$XDG_CONFIG_HOME/seltrans/config.toml
```

Fallback:

```text
~/.config/seltrans/config.toml
```

Prefer API keys from an OS secret store (GNOME Keyring / Freedesktop Secret
Service via `SecretStore` in `seltrans-core::secrets`, piping secrets over
`secret-tool` stdin with an in-memory session cache) or environment variables.
Saving settings in the GUI (`settings_ui.rs`) atomically creates
`$XDG_CONFIG_HOME/seltrans/config.toml` (`0600`) without writing secrets to
TOML or SQLite, supports non-destructive connection testing, and hot-swaps the
active resident `TranslationProvider` without restarting `seltrans`.

Example config may reference (see [config.example.toml](config.example.toml)):

```toml
provider = "openai-compatible"

[providers.openai-compatible]
base_url = "https://example.invalid/v1"
model = "model-name"
api_key_env = "SELTRANS_API_KEY"
timeout_secs = 60
```

Never commit real keys. A missing or invalid config degrades translation to
an in-window error; it must not break the resident selection flow.

## 10. UI architecture

GTK4/libadwaita is the initial UI stack.

The main result view should be data-driven from domain response objects.

### Word view

Sections:

- headword;
- IPA/pronunciation;
- parts of speech and meanings;
- current-context meaning;
- example/source context;
- save action.

### Passage view

Sections:

- original;
- translation;
- vocabulary;
- expressions/language notes.

Detailed lexical information should be expandable rather than making the primary passage view excessively dense.

## 11. Concurrency

Network calls must not block the GTK main thread.

Likely implementation options:

- Tokio runtime integrated with application tasks;
- GLib async bridging where appropriate.

The exact runtime arrangement should be chosen during implementation, not assumed by the product spec. M2 chose the second shape: provider calls are
synchronous methods on `seltrans-core` types, executed on a per-request
worker thread, with outcomes delivered back to the GTK main context through
a channel and fenced by invocation sequence. This keeps the core crate free
of an async runtime while the UI thread never blocks.

Cancellation matters: if the user closes a result or triggers a new analysis, stale network results should not overwrite newer UI state.

## 12. Latency strategy

The resident-instance model is mandatory from the first interactive vertical slice. Measure the *warm invocation path* separately from the one-time application startup and provider/network latency.

On each warm `Alt+Q`:

- capture the current selection **before** the result window receives focus;
- send it through local IPC to the existing process;
- reuse GTK state and the same result window;
- show the new source/visible loading state promptly;
- perform network analysis asynchronously using reusable clients;
- never let an older response overwrite a newer invocation.

A very small short-lived trigger process is acceptable. Re-launching GTK/application initialization for each shortcut is not. If startup/on-demand activation feels slow, require a manual once-per-session start rather than compromising this flow.

A resident HTTP client, connection reuse and dictionary caches are implementation concerns to be measured and tuned; the single-instance invariant is not optional.

## 13. Failure isolation

Provider failures should degrade independently where possible.

Examples:

- translation succeeds, dictionary fails -> show translation without IPA;
- dictionary succeeds, TTS fails -> show IPA and meanings, disable playback;
- provider response malformed -> show actionable provider error;
- selection empty -> fail before network work.

## 14. Security / privacy

- no implicit clipboard monitoring;
- no telemetry by default;
- no plaintext API keys in repository examples;
- send only user-selected text to remote analysis providers;
- local learning database remains local by default.

## 15. Proposed source layout

This is directional, not frozen. The current workspace already separates the
GUI-free core from the application:

```text
crates/
  seltrans-core/           # no GUI dependencies; builds seltrans-trigger
    src/
      lib.rs
      classifier.rs
      config.rs            # XDG config.toml loading and validation
      analysis.rs          # TranslationProvider trait + domain results/errors
      openai.rs            # OpenAI-compatible HTTP provider (the only HTTP dialect)
      secrets.rs           # OS secret store (GNOME Keyring via secret-tool stdin) + session cache
      domain.rs
      selection.rs
      ipc.rs
      bin/seltrans-trigger.rs
  seltrans/                # GTK4/libadwaita resident application
    src/
      main.rs
      ui.rs
      settings_ui.rs       # In-window AI provider onboarding, connection test, and hot-reload
      notebook_ui.rs       # In-window personal SQLite notebook view
    # later: storage/ (GUI-free where possible, likely in core)
```

Prefer narrow provider traits and domain-level results over provider-specific types leaking across the application. New non-UI logic belongs in `seltrans-core` (or a sibling core crate) so the warm path and future CLI tooling stay GUI-free.

## 16. Architectural guardrails

Do not:

- couple GTK widgets directly to HTTP response JSON;
- couple SQLite rows directly to provider payloads;
- make LLM output authoritative phonetic data;
- introduce a second full GUI process on every shortcut;
- allow the selection to be replaced by changing focus before capture;
- treat a one-shot UI as the production interaction model;
- monitor the clipboard continuously;
- implement every provider before the first end-to-end flow works;
- turn v0.1 into a general-purpose language-learning platform.

Build vertical slices.
