#!/usr/bin/env python3
"""notes.py's parsing and layout. Each check has a control: the same input with the property broken must fail it."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import notes  # noqa: E402

MERGE_LOG = (
    "\x1eaaa bbb\x1fMerge pull request #151 from Ma1achy/claude/x\x1fRegion D on the CPU (TASK-M2-68)\n"
    "\x1eccc ddd\x1fMerge pull request #146 from Ma1achy/claude/y\x1fField ramps, thanks @someone\n"
    "\x1eeee\x1fFix the thing (#99)\x1f\n"
    "\x1effff\x1fAn ordinary commit on main\x1f\n"
)


class Notes(unittest.TestCase):
    def test_merges_and_squashes_become_titled_prs(self):
        self.assertEqual(
            notes.parse_log(MERGE_LOG),
            [(151, "Region D on the CPU"), (146, "Field ramps, thanks @​someone"), (99, "Fix the thing")],
        )

    def test_control_a_plain_commit_is_not_a_pr(self):
        # Control: a one-parent commit whose subject is not "(#N)" must not be listed.
        self.assertNotIn("An ordinary commit on main", [t for _, t in notes.parse_log(MERGE_LOG)])

    def test_control_a_mention_is_broken(self):
        self.assertNotIn("@someone", notes.plain_title("hi @someone"))
        self.assertIn("@someone", "hi @someone")  # the control: an unbroken title would notify

    def test_layout_has_the_three_links_and_every_pr(self):
        text = notes.notes("o/r", "indev-20261201-abcdef0", "a" * 40, "2026-12-01", "indev-20261130-1234567", [(7, "A")])
        self.assertIn("- A (#7)", text)
        self.assertIn("/blob/" + "a" * 40 + "/plan/KNOWN.md", text)
        self.assertIn("issues/new?template=feedback.yml&build=indev-20261201-abcdef0", text)

    def test_control_empty_range_says_so(self):
        text = notes.notes("o/r", "t", "a" * 40, "d", "indev-prev", [])
        self.assertIn("No pull requests were merged since `indev-prev`", text)
        self.assertNotIn("- ", text.split("## Known gaps")[0])


if __name__ == "__main__":
    unittest.main()
