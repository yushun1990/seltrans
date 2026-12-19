"""Run with python3 scripts/test-kokoro.py. No voice or audio device required."""
from array import array
from pathlib import Path
import runpy
import unittest


worker = runpy.run_path(Path(__file__).resolve().parents[1] / "crates/seltrans/src/kokoro.py")
parts = worker["parts"]
trim_edges = worker["trim_edges"]


class KokoroTests(unittest.TestCase):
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


if __name__ == "__main__":
    unittest.main()
