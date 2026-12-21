# SPDX-License-Identifier: GPL-2.0-only
import unittest

from dependencies import parse, reach, reopen


class DependencyTests(unittest.TestCase):
    def test_cycle_with_exit_and_diamond(self):
        rows = parse("""| a | work | b | allocate | - |
| b | wait | a | reclaim | - |
| c | wait | a b | consumer | - |
| d | wait | c | indirect | - |
| e | work | - | independent | - |""")
        self.assertEqual(reach(rows, ["b"]), {"a", "b", "c", "d"})
        self.assertEqual(reach(rows, ["c"]), {"c", "d"})
        with self.assertRaises(ValueError):
            reach(rows, ["missing"])

    def test_closed_cycle_reopens_together(self):
        text = """| a | closed | b | first | docs/evidence/foundation-audit/README.md |
| b | closed | a | second | docs/evidence/foundation-audit/README.md |"""
        self.assertEqual(reach(parse(text), ["a"]), {"a", "b"})
        stale = text.replace("closed", "recheck", 1)
        self.assertEqual(reach(parse(stale, review=True), ["a"]), {"a", "b"})
        with self.assertRaisesRegex(ValueError, "reopen"):
            parse(stale)

    def test_reopen_preserves_proof_and_unaffected_rows(self):
        text = """| a | closed | - | producer | docs/evidence/foundation-audit/README.md |
| b | closed | a | consumer | docs/evidence/foundation-audit/README.md |
| c | work | - | separate | - |"""
        selected = reach(parse(text), ["a"])
        changed = reopen(text, selected)
        self.assertEqual(changed, text.replace("closed", "recheck"))
        self.assertEqual(reopen(changed, selected), changed)
        self.assertEqual(parse(changed)["b"][0], "recheck")

    def test_reject_lost_or_stalled_work(self):
        for bad in ("| a | wait | b | A | - |",
                    "| a | wait | b | A | - |\n| b | wait | a | B | - |",
                    "| a | wait | - | A | - |",
                    "| a | closed | - | A | - |",
                    "| a | work | - | A | - |\n| a | work | - | B | - |"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                parse(bad)
