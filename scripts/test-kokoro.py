"""Run with python3 scripts/test-kokoro.py. No voice or audio device required."""
from array import array
from pathlib import Path
import runpy
import unittest
from unittest.mock import Mock, patch


worker = runpy.run_path(Path(__file__).resolve().parents[1] / "crates/seltrans/src/kokoro.py")
parts = worker["parts"]
trim_edges = worker["trim_edges"]


class KokoroTests(unittest.TestCase):
    def test_fast_opening_and_lookahead(self):
        text = ("Have you ever noticed how much easier it is to remember a word "
                "when you hear it in a story?")
        self.assertEqual(list(parts(text, fast=True)), [
            "Have you ever noticed", "how much easier it is",
            "to remember a word", "when you hear it in a story?",
        ])
        passage = " ".join([text] * 6)
        chunks = list(parts(passage, fast=True))
        self.assertEqual(" ".join(chunks), passage)
        self.assertEqual(chunks[:3], list(parts(passage[:256], fast=True))[:3])
        self.assertEqual(list(parts("What is your name?", fast=True)), ["What is your name?"])

    def test_fast_opening_preserves_punctuation(self):
        text = "If you want to understand how the system works, start with the simplest possible example."
        self.assertEqual(list(parts(text, fast=True)), [
            "If you want to understand", "how the system works,", "start with the simplest possible example."
        ])
        self.assertEqual(worker["phonemes"]("It's 3.14, isn't it?", str.upper),
                         "IT'S 3.14, ISN'T IT?")

    def test_fast_remaining_phrases_fit_the_opening(self):
        text = "The processor acknowledges an interrupt before moving on to the next task."
        self.assertEqual(list(parts(text, fast=True)), [
            "The processor", "acknowledges an interrupt", "before moving on to the next task."
        ])
        for length in (24, 26, 35, 45, 81, 256):
            token = "x" * length
            chunks = list(parts(token, fast=True))
            self.assertEqual("".join(chunks), token)
            self.assertTrue(all(0 < len(chunk) <= 80 for chunk in chunks))

    def test_sherpa_fallback_without_optional_runtime(self):
        load = worker["load_voice"]
        with patch.dict(load.__globals__, load_direct=Mock(side_effect=ImportError),
                        load_sherpa=Mock(return_value="sherpa")), patch("shutil.which", return_value="espeak-ng"):
            self.assertEqual(load(Path(".")), ("sherpa", False))

    def test_short_sentences_and_clauses(self):
        first = "Listen to this sentence."
        clause = "If you want to understand how the system works,"
        rest = "start with the simplest possible example."
        self.assertEqual(list(parts(f"{first} {clause} {rest}")), [first, clause, rest])

    def test_balanced_opening(self):
        text = ("Have you ever noticed how much easier it is to remember a word "
                "when you hear it in a story?")
        opening, rest = parts(text)
        self.assertEqual(f"{opening} {rest}", text)
        self.assertLess(abs(len(opening) - len(rest)), 10)

    def test_only_edges_trimmed(self):
        silence = array("f", [0]) * 7200
        speech = array("f", [-0.002]) * 240 + silence + array("f", [0.01]) * 120
        padded = silence + speech + silence
        for part, tail_ms in [("word", 25), ("word,", 110), ("word.”", 240)]:
            with self.subTest(part=part):
                self.assertEqual(trim_edges(padded, part),
                                 silence[:480] + speech + silence[:tail_ms * 24])
        self.assertEqual(trim_edges(speech, "word"), speech)

    def test_direct_audio_keeps_consonants_and_short_pauses(self):
        quiet = array("f", [0]) * 240
        sound = array("f", [-0.002]) * 240
        samples = quiet * 15 + sound + quiet * 15 + sound + quiet * 8 + sound + quiet * 15
        worker["shorten_silence"](samples)
        self.assertEqual(samples, quiet * 15 + sound + quiet * 6 + sound + quiet * 8 + sound + quiet * 15)


if __name__ == "__main__":
    unittest.main()
