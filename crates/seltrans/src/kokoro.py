"""Local Kokoro worker. One stdin line per request, length-prefixed PCM replies."""
from array import array
from collections import deque
from concurrent.futures import ThreadPoolExecutor, wait
from functools import lru_cache
from itertools import islice
from pathlib import Path
from time import monotonic
import re
import shutil
import struct
import subprocess
import sys
import textwrap


# Speaker 3 is af_heart in the multilingual Kokoro v1.0 voice table.
SPEAKER = 3
SPEED = 0.96


def load_sherpa(root):
    import sherpa_onnx as sherpa

    voice = sherpa.OfflineTtsKokoroModelConfig(
        model=str(root / "model.int8.onnx"),
        voices=str(root / "voices.bin"),
        tokens=str(root / "tokens.txt"),
        data_dir=str(root / "espeak-ng-data"),
        lang="en-us",
    )
    config = sherpa.OfflineTtsConfig(
        model=sherpa.OfflineTtsModelConfig(kokoro=voice, num_threads=4),
        silence_scale=0.6,
    )
    if not config.validate():
        sys.exit("Invalid Kokoro model configuration")

    engine = sherpa.OfflineTts(config)

    def generate(part):
        audio = engine.generate(text=part, sid=SPEAKER, speed=SPEED)
        if audio.sample_rate != 24000:
            raise ValueError("Invalid Kokoro sample rate")
        return array("f", audio.samples)

    return generate


def phonemes(text, pronounce):
    # eSpeak's IPA output omits punctuation. Preserve clause boundaries
    # without splitting numbers, contractions or dotted abbreviations.
    chunks = re.split(r'([,;:—.!?])(?=\s|$)', text)
    result = []
    for i in range(0, len(chunks), 2):
        if chunks[i].strip():
            result.append(" ".join(pronounce(chunks[i].strip()).split()))
        if i + 1 < len(chunks):
            mark = chunks[i + 1]
            result.append({":": ",", "—": ";"}.get(mark, mark))
            if mark not in "?!":
                result.append(" ")
    return "".join(result)


def load_direct(root, espeak):
    import numpy as np
    import onnxruntime as ort

    ort.disable_telemetry_events()
    options = ort.SessionOptions()
    options.intra_op_num_threads = 4
    options.inter_op_num_threads = 1
    session = ort.InferenceSession(
        str(root / "model.int8.onnx"), options, providers=["CPUExecutionProvider"]
    )
    table = (root / "tokens.txt").read_text(encoding="utf-8").splitlines()
    tokens = {key: int(value) for key, value in (line.rsplit(" ", 1) for line in table)}
    voices = np.memmap(root / "voices.bin", dtype="<f4", mode="r").reshape(-1, 510, 256)
    styles = voices[SPEAKER]
    speed = np.array([SPEED], np.float32)

    def pronounce(text):
        # Only request phonemes. All audio is synthesized by Kokoro.
        return subprocess.check_output(
            [espeak, f"--path={root}", "-q", "--ipa", "-v", "en-us", "--stdin"],
            input=text, encoding="utf-8", timeout=3,
        )

    if not pronounce("hello").strip():
        raise ValueError("Kokoro phoneme data unavailable")

    def generate(part):
        ids = [tokens[c] for c in phonemes(part, pronounce) if c in tokens]
        if not ids or len(ids) >= len(styles):
            raise ValueError("Invalid Kokoro token count")
        # Style rows use the unpadded token count. The model input includes
        # the boundary tokens, which are not part of the style index.
        audio, = session.run(["audio"], {
            "tokens": np.array([[0, *ids, 0]], np.int64),
            "style": styles[len(ids):len(ids) + 1],
            "speed": speed,
        })
        return array("f", audio.tobytes())

    return generate


def load_voice(root):
    if espeak := shutil.which("espeak-ng"):
        try:
            return load_direct(root, espeak), True
        except (ImportError, OSError, RuntimeError, ValueError, subprocess.SubprocessError):
            pass
    return load_sherpa(root), False


LOOKAHEAD = 2
CLAUSE_STARTS = set("and but when how before after because that which while to".split())
KEEP_WITH_NEXT = CLAUSE_STARTS | set("a an the of for with on in at from by every".split())


def parts(text, fast=False):
    # Grow phrase length as the queue fills. The second phrase must fit
    # inside the short opening even if the CPU slows down during playback.
    limits = iter([(24, 20, 22), (34, 24, 30), (44, 25, 34)] if fast else [])
    limit = next(limits, None)
    for sentence in re.split(r"(?<=[.!?])\s+(?=[A-Z0-9])", text):
        while len(sentence) > (limit[0] if limit else 52):
            if limit:
                _, target, upper = limit
                ceiling = min(upper + 3, len(sentence) - 12)
            else:
                count = (len(sentence) + 44) // 45
                target = min(43, round(len(sentence) / count * 1.12))
                ceiling = upper = min(target + 12, len(sentence) - 21)
            window = sentence[:80]
            candidates = []
            for match in re.finditer(r" (\S+)", window):
                pos = match.start()
                punctuation = sentence[pos - 1] in ",;:—"
                lower = min(18, target - 8) if fast and punctuation else target - 8
                if not max(12, lower) <= pos <= ceiling:
                    continue
                score = abs(pos - target) + (9 if pos > upper else 0)
                if punctuation:
                    score -= 20
                elif sentence[:pos].rsplit(" ", 1)[-1].lower() in KEEP_WITH_NEXT:
                    score += 12
                elif match[1].lower() in CLAUSE_STARTS:
                    score -= 7
                candidates.append((score, pos))
            if not candidates:
                if limit:
                    limit = next(limits, None)
                    continue
                yield from textwrap.wrap(sentence, width=80, break_on_hyphens=False)
                break
            _, end = min(candidates)
            yield sentence[:end]
            sentence = sentence[end + 1:]
            limit = next(limits, None)
        else:
            yield sentence
        limit = next(limits, None)


def trim_edges(samples, part, threshold=0.0006):
    # Kokoro pads both ends. Remove only quiet 5 ms frames. Leave a guard
    # around speech and a longer tail after punctuation for natural phrasing.
    frame = 120
    left, right = 0, len(samples)
    while left + frame < right and max(map(abs, samples[left:left + frame])) < threshold:
        left += frame
    while right - frame > left and max(map(abs, samples[right - frame:right])) < threshold:
        right -= frame
    tail_ms = 25
    if part.rstrip('”"’\')]').endswith((".", "?", "!")):
        tail_ms = 240
    elif part.endswith((",", ";", ":", "—")):
        tail_ms = 110
    return samples[max(left - 480, 0):right + tail_ms * 24]


def shorten_silence(samples):
    # Direct ONNX output lacks Sherpa's silence scaling. In an unpunctuated
    # phrase keep 30 ms on each side of a quiet stretch longer than 100 ms.
    # Leading and trailing silence are handled separately by trim_edges.
    frame = 120
    previous = None
    cuts = []
    for pos in range(0, len(samples), frame):
        if max(map(abs, samples[pos:pos + frame])) < 0.001:
            continue
        if previous is not None and pos - previous > 20 * frame:
            cuts.append((previous + 6 * frame, pos - 6 * frame))
        previous = pos + frame
    for left, right in reversed(cuts):
        del samples[left:right]


def synthesize(part):
    start = monotonic()
    samples = generate(part)
    if not samples:
        raise ValueError("Invalid Kokoro audio")
    if fast and not re.search(r"[,;:—.!?…]\s", part):
        shorten_silence(samples)
    # Direct inference includes the model's low-amplitude padding.
    pcm = trim_edges(samples, part, 0.001 if fast else 0.0006).tobytes()
    end = monotonic()
    return pcm, end - start, end


# A single inference thread lets playback drain a ready first clause while
# the next one is still computing. Bound both lookahead and replay retention.
@lru_cache(maxsize=12)
def ready(part):
    return worker.submit(synthesize, part)


def stream(text, out):
    chunks = iter(parts(text, fast))
    queue = deque((part, ready(part)) for part in islice(chunks, LOOKAHEAD + 1))
    first = True
    while queue:
        part, pending = queue.popleft()
        pcm, elapsed, finished = pending.result()
        if first and queue and not part.endswith((".", "?", "!")):
            # On a slow CPU give synthesis a small head start, bounded by
            # the estimated shortfall. Never delay a cached continuation.
            following, upcoming = queue[0]
            spoken = len(pcm) / (24000 * 4)
            predicted = elapsed * len(following) / len(part)
            delay = predicted - spoken - (monotonic() - finished)
            if delay > 0 and not upcoming.done():
                # Leave time for PipeWire to start even on a busy machine.
                budget = max(0, min(0.12, 0.84 - elapsed)) if fast else 0.8
                wait([upcoming], timeout=min(budget, delay))
        first = False
        out.write(struct.pack("<I", len(pcm)))
        out.write(pcm)
        out.flush()
        following = next(chunks, None)
        if following:
            queue.append((following, ready(following)))
    out.write(bytes(4))
    out.flush()


if __name__ == "__main__":
    generate, fast = load_voice(Path(sys.argv[1]))
    worker = ThreadPoolExecutor(max_workers=1)
    out = sys.stdout.buffer
    for line in sys.stdin.buffer:
        text = line[1:].decode("utf-8").strip()
        if line.startswith(b"P"):
            for part in islice(parts(text, fast), LOOKAHEAD + 1):
                ready(part)
        elif text:
            stream(text, out)
