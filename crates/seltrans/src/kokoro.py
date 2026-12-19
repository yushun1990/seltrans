"""Local Kokoro worker. One stdin line per request, length-prefixed PCM replies."""
from array import array
from collections import deque
from concurrent.futures import ThreadPoolExecutor, wait
from functools import lru_cache
from itertools import islice
from pathlib import Path
from time import monotonic
import re
import struct
import sys
import textwrap


def load_voice(root):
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

    return sherpa.OfflineTts(config)


LOOKAHEAD = 2
CLAUSE_STARTS = set("and but when how before after because that which while to".split())
KEEP_WITH_NEXT = CLAUSE_STARTS | set("a an the of for with on in at from by".split())


def parts(text):
    # Balance the time spent speaking a phrase against the work required
    # for the next one. Don't split short sentences or strand a tiny suffix.
    for sentence in re.split(r"(?<=[.!?])\s+(?=[A-Z0-9])", text):
        while len(sentence) > 52:
            count = (len(sentence) + 44) // 45
            target = min(43, round(len(sentence) / count * 1.12))
            window = sentence[:80]
            candidates = []
            for match in re.finditer(r" (\S+)", window):
                pos = match.start()
                if not target - 8 <= pos <= min(target + 12, len(sentence) - 21):
                    continue
                score = abs(pos - target)
                if sentence[pos - 1] in ",;:—":
                    score -= 20
                elif sentence[:pos].rsplit(" ", 1)[-1].lower() in KEEP_WITH_NEXT:
                    score += 12
                elif match[1].lower() in CLAUSE_STARTS:
                    score -= 7
                candidates.append((score, pos))
            if not candidates:
                yield from textwrap.wrap(sentence, width=80, break_on_hyphens=False)
                break
            _, end = min(candidates)
            yield sentence[:end]
            sentence = sentence[end + 1:]
        else:
            yield sentence


def trim_edges(samples, part):
    # Kokoro pads both ends. Remove only quiet 5 ms frames. Leave a guard
    # around speech and a longer tail after punctuation for natural phrasing.
    frame = 120
    left, right = 0, len(samples)
    while left + frame < right and max(map(abs, samples[left:left + frame])) < 0.0006:
        left += frame
    while right - frame > left and max(map(abs, samples[right - frame:right])) < 0.0006:
        right -= frame
    tail_ms = 25
    if part.rstrip('”"’\')]').endswith((".", "?", "!")):
        tail_ms = 240
    elif part.endswith((",", ";", ":", "—")):
        tail_ms = 110
    return samples[max(left - 480, 0):right + tail_ms * 24]


def synthesize(part):
    start = monotonic()
    # Speaker 3 is af_heart in sherpa-onnx's Kokoro multilingual v1.0.
    audio = tts.generate(text=part, sid=3, speed=0.96)
    if audio.sample_rate != 24000 or not len(audio.samples):
        raise ValueError("Invalid Kokoro audio")
    pcm = trim_edges(array("f", audio.samples), part).tobytes()
    end = monotonic()
    return pcm, end - start, end


# A single inference thread lets playback drain a ready first clause while
# the next one is still computing. Bound both lookahead and replay retention.
@lru_cache(maxsize=12)
def ready(part):
    return worker.submit(synthesize, part)


def stream(text, out):
    chunks = iter(parts(text))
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
                wait([upcoming], timeout=min(0.8, delay))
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
    tts = load_voice(Path(sys.argv[1]))
    worker = ThreadPoolExecutor(max_workers=1)
    out = sys.stdout.buffer
    for line in sys.stdin.buffer:
        text = line[1:].decode("utf-8").strip()
        if line.startswith(b"P"):
            for part in islice(parts(text), LOOKAHEAD + 1):
                ready(part)
        elif text:
            stream(text, out)
