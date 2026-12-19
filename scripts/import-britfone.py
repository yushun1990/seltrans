"""Convert Britfone's main CSV to the bundled DJ-style British wordlist."""
import hashlib
from pathlib import Path
import sys

SOURCE_SHA256 = "59f197e98520856d1cc88e380beb54e4314d8712efc4d588b6778819c502d920"
OUTPUT = Path(__file__).resolve().parents[1] / "crates/seltrans-core/data/britfone/en_GB.txt"
SYMBOLS = str.maketrans({"ɹ": "r", "ɛ": "e", "ɐ": "ʌ", "g": "ɡ"})
VOWELS = set("aɪ aʊ eɪ i iː uː æ ʌ ɑː ɒ ɔɪ ɔː ə əʊ e eə ɜː ɪ ɪə ʊ ʊə".split())
ONSETS = set("""
    b d dʒ f ɡ h j k l m n p r s t tʃ v w z ð ʃ ʒ θ
    pl bl kl ɡl fl sl pr br tr dr kr ɡr fr θr ʃr
    tw dw kw ɡw sw hw pj bj tj dj kj ɡj fj vj hj mj nj lj sj
    sp st sk sm sn spl spr str skr skw spj stj skj
""".split())


def transcribe(raw):
    # Britfone marks vowels. Put stress before the longest valid syllable
    # onset, treating affricates and diphthongs as single phonemes.
    tokens = raw.translate(SYMBOLS).split()
    phones = [token.lstrip("ˈˌ") for token in tokens]
    nuclei = [i for i, phone in enumerate(phones) if phone in VOWELS]
    if len(nuclei) > 1:
        if raw.count("ˈ") != 1:
            return None  # Ambiguous primary stress in the source.
        start = 0
        for i in nuclei:
            if tokens[i] != phones[i]:
                while start < i and "".join(phones[start:i]) not in ONSETS:
                    start += 1
                phones[start] = tokens[i][0] + phones[start]
            start = i + 1
    return "/" + "".join(phones) + "/"


def main(source):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        raise SystemExit("Expected the pinned britfone.main.3.0.1.csv")
    entries = {}
    for line in data.decode("utf-8").splitlines():
        key, raw = line.split(", ")
        word = key.partition("(")[0].lower()
        if "_" in word or word.startswith("'"):
            continue
        ipa = transcribe(raw)
        if ipa and ipa not in entries.setdefault(word, []):
            entries[word].append(ipa)
    with OUTPUT.open("w", encoding="utf-8", newline="\n") as output:
        for word, variants in sorted(entries.items()):
            print(word, ", ".join(variants), sep="\t", file=output)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
