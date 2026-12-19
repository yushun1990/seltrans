# Optional neural reading voice

Seltrans can read passages and notebook contexts with Kokoro's American
English voice `af_heart`. The [sherpa-onnx Kokoro v1.0 voice table](https://k2-fsa.github.io/sherpa/onnx/tts/all/Chinese-English/kokoro-multi-lang-v1_0.html)
maps this voice to speaker 3. Word and phrase dictionary audio stays unchanged.

The model and runtime are installed separately. The commands below use
`uv`, Python 3.12, `curl`, `tar`, `bzip2` and PipeWire's `pw-play` on Linux.
The runtime is pinned to retain English phonemization for unfamiliar words.
Run once as your desktop user with a fresh destination directory.

```bash
set -eu
root="${XDG_DATA_HOME:-$HOME/.local/share}/seltrans/kokoro"
mkdir -p "$root"
uv venv --python 3.12 "$root/venv"
uv pip install --python "$root/venv/bin/python" --only-binary=:all: sherpa-onnx==1.13.8 onnxruntime==1.32.0
archive=$(mktemp)
curl -fL https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/kokoro-int8-multi-lang-v1_0.tar.bz2 -o "$archive"
printf '72c347230107ef8a31098ec4d468a605244beef5f1ed00db97efa13518800653  %s\n' "$archive" | sha256sum -c -
tar -xjf "$archive" -C "$root"
rm -- "$archive"
```

### Faster playback on an existing installation

Install the optional CPU runtime into the existing Kokoro virtual environment
and make sure the Fedora `espeak-ng` package is installed. Keep the existing
model and voices.

```bash
root="${XDG_DATA_HOME:-$HOME/.local/share}/seltrans/kokoro"
uv pip install --python "$root/venv/bin/python" --only-binary=:all: onnxruntime==1.32.0
```

The worker uses eSpeak NG in quiet mode for English phonemes and runs the
same Kokoro model, `af_heart` voice and 0.96 speed through ONNX Runtime.
Existing Sherpa installations still work without these optional components.

Restart the resident and hover over **朗读** on the original English card.
The tooltip should show **Kokoro**. Text stays local during speech synthesis.
At startup the resident loads the model in a private child process, which
uses extra memory even while idle. Closing a view discards its text and
audio and prepares a fresh model for the next lookup.
After an explicit passage lookup, the local worker prepares up to three opening
phrases while you read. Hovering over **朗读** can prepare a selected range
or notebook quote. Playback starts only on click. The last 12 synthesized
phrases stay in memory for replay until the view is left, the selection is
replaced, playback is stopped or the window is hidden. There is no disk cache.
This trades some CPU time and memory while reading for shorter startup.
The fast path starts with a short phrase, keeps punctuation pauses and
shortens extended silence inside unpunctuated phrases. It can hold the first
phrase for up to 120 ms if the next phrase needs more time to finish.
The Sherpa path retains the longer opening and up to 800 ms of buffering.
Immediate clicks still wait for initial synthesis, and slower CPUs can
introduce pauses in long passages. To revert, rename the `kokoro` directory
and restart the resident.
