# SPDX-License-Identifier: GPL-2.0-only
"""Exercise the installed check against disposable repositories and real indexes."""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from dependencies import ROOT


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()


class ContextTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "work"
        ref = self.root.parent / "ferrinux-ref/linux"
        for repo in (self.root, ref):
            git(temp.name, "init", "-q", str(repo))
            git(repo, "config", "user.name", "Test")
            git(repo, "config", "user.email", "test@example.invalid")
            git(repo, "config", "core.hooksPath", ".githooks")
        (ref / "source.c").write_text("source\n")
        git(ref, "add", "source.c")
        git(ref, "commit", "-qm", "reference")
        self.pin = git(ref, "rev-parse", "HEAD")
        self.tracker = "docs/inventory/dependency-tracking.md"
        self.row = "| files | work | - | Expand descriptors | - |\n"
        self.command = "python3 tools/tests/context.py files source.c:1-1 rust/a.rs:1-1 rust/test.rs:1-1"
        for path in ("tools/tests/context.py", "tools/tests/dependencies.py"):
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / path, self.root / path)
            git(self.root, "add", path)
        for path, body in {
            self.tracker: self.row, "docs/provenance.md": f"| Commit | `{self.pin}` |",
            "AGENTS.md": "rules", "PROGRESS.md": self.command, "PLAN.md": "plan",
            "rust/a.rs": "implementation", "rust/test.rs": "test",
        }.items():
            self.stage(path, body)
        git(self.root, "commit", "-qm", "baseline")
        self.head = git(self.root, "rev-parse", "HEAD")
        (self.root / ".githooks").mkdir()
        shutil.copy(ROOT / ".githooks/pre-commit", self.root / ".githooks")

    def stage(self, path, body):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(body)
        git(self.root, "add", path)

    def load(self):
        output = subprocess.check_output(self.command.split(), cwd=self.root, text=True)
        for expected in ("Expand descriptors", self.pin, self.head, "implementation", "test"):
            self.assertIn(expected, output)

    def reject(self, reason):
        run = subprocess.run(["git", "commit", "-qm", "reject"], cwd=self.root,
                             capture_output=True, text=True)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(reason, run.stderr)

    def test_refresh_after_commit(self):
        self.stage("rust/a.rs", "changed")
        self.reject("Missing current context")
        self.load()
        git(self.root, "commit", "-qm", "implementation")
        self.stage("rust/a.rs", "next")
        self.reject("Missing current context")

    def test_gate_and_handoff(self):
        self.load()
        self.stage(self.tracker, self.row.replace("Expand descriptors", "Accept fixed bound"))
        self.reject("preserve the original gate")
        self.stage(self.tracker, self.row)
        self.stage("PROGRESS.md", self.command.replace("1-1", "1-999"))
        self.reject("Invalid range")

    def test_deleted_range_requires_new_handoff(self):
        self.load()
        self.stage("rust/a.rs", "")
        self.reject("Invalid range")

    def test_closure(self):
        self.load()
        proof = "docs/evidence/files/README.md"
        self.stage(self.tracker, self.row.replace("work", "closed").replace("| - |\n", f"| {proof} |\n"))
        self.stage(proof, "CLOSED")
        self.reject("missing ## Acceptance")
        self.stage(proof, f"""## Acceptance files
Reference {self.pin}
Revision {self.head}
Configuration fixture
Upstream source.c
Consumer rust/a.rs
Failure limit
Command run
Result matches
Log docs/evidence/files/raw.log
Gaps none
""")
        self.reject("raw.log")
        self.stage("docs/evidence/files/raw.log", "fixture result")
        git(self.root, "commit", "-qm", "verified")
