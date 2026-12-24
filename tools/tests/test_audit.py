# SPDX-License-Identifier: GPL-2.0-only
"""Range coverage and isolation using disposable repositories."""
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from dependencies import ROOT


class AuditTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name)
        self.git("init", "-q", "-b", "trunk")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "core.hooksPath", ".githooks")
        for name in ("audit.py", "impl.py", "dependencies.py"):
            path = Path("tools/tests") / name
            (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / path, self.repo / path)
        self.base = self.commit("rust/src/input.rs", "before")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, text=True).strip()

    def commit(self, name, body):
        path = self.repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if body is None:
            path.unlink()
        else:
            path.write_text(body)
        self.git("add", "--", name)
        self.git("commit", "-qm", "change")
        return self.git("rev-parse", "HEAD")

    def audit(self, *args, ok=True):
        run = subprocess.run([sys.executable, "-B", "tools/tests/audit.py", self.base, "HEAD", *args],
                             cwd=self.repo, capture_output=True, text=True)
        self.assertEqual(run.returncode == 0, ok, run.stderr)
        return run.stdout

    def test_history_and_boundaries(self):
        self.commit("prompts/hidden", "unsafe fn private() {}")
        first = self.commit("unusual path", "fn wait() {}")
        last = self.commit("unusual path", None)
        self.commit("Kconfig", "config EXAMPLE")
        self.commit("docs/evidence/a/raw.log", "result")
        self.commit("maps/area.toml", "input")
        self.commit("tools/oracle/sim/run", "input")
        self.commit("tools/build.sh", "build")
        self.commit("docs/design/notes.md", "notes")
        self.commit("rust/src/input.rs", "after")
        before = (self.repo / ".git/index").read_bytes()
        report = self.audit("--list", "all")
        self.assertIn("9 engineering commits, 8 paths, 7 net changes", report)
        for group in ("kernel", "build", "other", "evidence", "validation",
                      "contracts", "tooling", "guidance"):
            self.assertIn(group + " 1", report)
        self.assertIn(f'history "unusual path" {first[:12]} {last[:12]}', report)
        self.assertNotIn("hidden", report)
        summary = self.audit()
        self.assertIn("concurrency", summary)
        self.assertNotIn("rust-soundness", summary)
        self.assertNotIn("input.rs", self.audit("--list", "build"))
        self.assertEqual(before, (self.repo / ".git/index").read_bytes())
        self.assertFalse(list((self.repo / ".git").glob("ferrinux-context*")))

    def test_merge(self):
        self.git("switch", "-qc", "side")
        side = self.commit("rust/fs/fs.rs", "pub fn fs() {}")
        self.git("switch", "-q", "trunk")
        self.commit("docs/design/x.md", "notes")
        self.git("merge", "--no-ff", "-qm", "merge", "side")
        report = self.audit("--list", "all")
        self.assertIn("3 engineering commits, 2 paths", report)
        self.assertIn(side[:12], report)

    def test_export(self):
        self.commit("rust/src/input.rs", "after")
        (self.repo / "rust/src/input.rs").write_text("local edit")
        report = self.audit("--scratch", "rust")
        dest = Path(report.split("Scratch ")[1].strip())
        self.addCleanup(shutil.rmtree, dest)
        for tree, content in (("base", "before"), ("target", "after")):
            self.assertEqual((dest / tree / "rust/src/input.rs").read_text(), content)
        self.assertEqual((self.repo / "rust/src/input.rs").read_text(), "local edit")
        for invalid in ("prompts", ".", "../other", "*", "rust/foo"):
            self.audit("--scratch", invalid, ok=False)
