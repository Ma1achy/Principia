#!/usr/bin/env python3
"""refuse_local_only.sh: a folder with a local-only file is refused, a clean one passes. The refusals are the controls."""
import os
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "refuse_local_only.sh")
PACKAGE = os.path.join(HERE, "package.sh")


def run(folder):
    return subprocess.run(["bash", SCRIPT, folder], capture_output=True, text=True)


def make(root, *paths):
    for p in paths:
        full = os.path.join(root, p)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        open(full, "w").close()


class Refuse(unittest.TestCase):
    def test_a_clean_stage_passes(self):
        with tempfile.TemporaryDirectory() as d:
            make(d, "principia", "prin", "README-indev.txt", "docs/incoming/ok.md")
            self.assertEqual(run(d).returncode, 0)

    def test_control_atlas_params_anywhere_is_refused(self):
        for path in ["atlas-params.json", "deep/er/atlas-params.json", "Atlas-Params.JSON"]:
            with tempfile.TemporaryDirectory() as d:
                make(d, "principia", path)
                result = run(d)
                self.assertEqual(result.returncode, 1, path)
                self.assertIn("refused", result.stderr)

    def test_control_local_docs_are_refused(self):
        for path in ["docs/incoming/_local/paper.pdf", "x/docs/incoming/_local/a/b.txt"]:
            with tempfile.TemporaryDirectory() as d:
                make(d, path)
                self.assertEqual(run(d).returncode, 1, path)

    def test_control_a_tracked_file_is_refused_even_when_deleted_from_the_tree(self):
        with tempfile.TemporaryDirectory() as d:
            make(d, "a/atlas-params.json", "keep")
            for cmd in (["init", "-q"], ["add", "-A"]):
                subprocess.run(["git", "-C", d, *cmd], check=True)
            os.remove(os.path.join(d, "a/atlas-params.json"))
            self.assertEqual(run(d).returncode, 1)

    def test_package_refuses_a_checkout_with_a_local_only_file(self):
        # package.sh runs the check on its stage and on the checkout before it archives.
        with tempfile.TemporaryDirectory() as d:
            bin_dir = os.path.join(d, "target/release")
            os.makedirs(bin_dir)
            for n in ("gui", "prin"):
                make(d, f"target/release/{n}")
            bad = os.path.join(d, "atlas-params.json")
            open(bad, "w").close()
            out = subprocess.run(
                ["bash", PACKAGE, "linux-x86_64", "", "tar.gz", "indev-1-abc", "abc", "20260101", "o/r", bad, os.path.join(d, "out")],
                cwd=d, capture_output=True, text=True,
            )
            self.assertNotEqual(out.returncode, 0)
            self.assertIn("refused", out.stderr)
            self.assertFalse(os.path.exists(os.path.join(d, "out")) and os.listdir(os.path.join(d, "out")))
            # The control's counterpart: the same call without the file packs.
            os.remove(bad)
            ok = os.path.join(d, "NOTICES")
            open(ok, "w").write("x")
            out = subprocess.run(
                ["bash", PACKAGE, "linux-x86_64", "", "tar.gz", "indev-1-abc", "abc", "20260101", "o/r", ok, os.path.join(d, "out")],
                cwd=d, capture_output=True, text=True,
            )
            self.assertEqual(out.returncode, 0, out.stderr)


if __name__ == "__main__":
    unittest.main()
