# SPDX-License-Identifier: GPL-2.0-only
"""Exercise the installed check against disposable repositories and real indexes."""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from dependencies import ROOT


# Stand-in for a committed differential harness. Faults are selected by
# the test, never by the production checker.
HARNESS = """#!/usr/bin/env python3
import json, os, sys
mode = sys.argv[1]
if mode == 'fail':
    print('observed mismatch')
    sys.exit(7)
if mode == 'print':
    print('fixture result')
    sys.exit(0)
for side in ('LINUX', 'RUST'):
    with open(os.environ['FERRINUX_' + side + '_OBSERVATIONS'], 'w') as out:
        for n in (1, 2):
            if side == 'RUST' and mode == 'skip' and n == 2:
                continue
            size = 1 if mode == 'constant' else n
            row = dict(input=n, internal=dict(path=[dict(allocate=size), dict(free=size)]), external=dict(result=size))
            if side == 'RUST' and mode in ('internal', 'external'):
                row[mode]["mismatch"] = n
            if side == 'RUST' and mode == 'order':
                row['internal']['path'].reverse()
            if mode == 'duplicate':
                row['input'] = 1
            if mode == 'empty':
                row['internal'] = {}
            print(json.dumps(row), file=out)
"""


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
        self.row = "| unit | work | - | Process input | - |\n"
        self.command = "python3 tools/tests/context.py unit source.c:1-1 rust/a.rs:1-1 rust/test.rs:1-1"
        for path in ("tools/tests/context.py", "tools/tests/dependencies.py"):
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / path, self.root / path)
            git(self.root, "add", path)
        for path, body in {
            ".gitignore": "__pycache__/\n",
            self.tracker: self.row, "docs/provenance.md": f"| Commit | `{self.pin}` |",
            "AGENTS.md": "rules", "PROGRESS.md": self.command, "PLAN.md": "plan",
            "rust/a.rs": "fn implementation() {}\nfn caller() { implementation() }", "rust/test.rs": "test",
        }.items():
            self.stage(path, body)
        self.stage("tools/probe", HARNESS)
        (self.root / "tools/probe").chmod(0o755)
        git(self.root, "add", "tools/probe")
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
        output = subprocess.check_output(self.command.split()[:2], cwd=self.root, text=True)
        for section in ("rules", "plan", self.command):
            self.assertEqual(output.splitlines().count(section), 1)
        self.assertEqual(output.count("Process input"), 1)
        for expected in (self.pin, self.head, "implementation", "test"):
            self.assertIn(expected, output)

    def review(self):
        subprocess.check_output(["python3", "tools/tests/context.py", "--review"], cwd=self.root)

    def reject(self, reason):
        run = subprocess.run(["git", "commit", "-qm", "reject"], cwd=self.root,
                             capture_output=True, text=True)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(reason, run.stderr)

    def test_refresh_after_commit(self):
        self.stage("rust/a.rs", "changed")
        self.reject("Missing current context")
        self.load()
        self.reject("Review the staged diff")
        self.review()
        self.stage("rust/a.rs", "revised")
        self.reject("Review the staged diff")
        self.review()
        git(self.root, "commit", "-qm", "implementation")
        self.stage("rust/a.rs", "next")
        self.reject("Missing current context")

    def test_gate_and_handoff(self):
        self.load()
        self.stage(self.tracker, self.row.replace("Process input", "Accept constant"))
        self.reject("preserve the original gate")
        self.stage(self.tracker, self.row)
        self.stage("PROGRESS.md", self.command.replace("1-1", "1-999"))
        self.reject("Invalid range")

    def test_deleted_range_requires_new_handoff(self):
        self.load()
        self.stage("rust/a.rs", "")
        self.reject("Invalid range")

    def test_switch_needs_blocker(self):
        self.load()
        other = "| other | work | - | Other check | - |\n"
        self.stage(self.tracker, self.row.replace("work | -", "work | other") + other)
        next_task = self.command.replace(" unit ", " other ")
        self.stage("PROGRESS.md", next_task)
        self.reject("Keep unit active")
        self.stage("PROGRESS.md", next_task + "\nBlocked unit on other missing producer")
        self.stage(self.tracker, self.row + other)
        self.reject("unresolved prerequisite")
        self.stage(self.tracker, self.row.replace("work | -", "work | other") + other)
        self.review()
        git(self.root, "commit", "-qm", "record dependency")

    def test_wrong_excerpt(self):
        bad = self.command.replace("rust/a.rs", "rust/test.rs")
        result = subprocess.run(bad.split(), cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Wrong active excerpts", result.stderr)

    def verify(self, script, log="raw.log"):
        return subprocess.run(["python3", "tools/tests/context.py", "--verify", "unit",
                               "docs/evidence/unit/" + log, "--", "tools/probe", script],
                              cwd=self.root, capture_output=True, text=True)

    def test_failed_command_retains_log(self):
        self.load()
        self.assertEqual(self.verify("ok", "previous.log").returncode, 0)
        result = self.verify("fail")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("exit 7", result.stdout)
        self.assertEqual((self.root / "docs/evidence/unit/raw.log").read_text(),
                         "observed mismatch\n\nExit 7\n")
        self.assertFalse((self.root / ".git/ferrinux-context.unit").exists())

    def test_no_inline_success(self):
        self.load()
        result = subprocess.run(["python3", "tools/tests/context.py", "--verify", "unit",
                                 "docs/evidence/test.log", "--", "python3", "-c", "print(1)"],
                                cwd=self.root, capture_output=True, text=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("committed executable", result.stderr)

    def test_differential_failures(self):
        self.load()
        for mode, error in (("internal", "on internal"), ("external", "on external"),
                            ("empty", "missing internal"), ("print", "Missing separate"),
                            ("order", "on internal"), ("duplicate", "duplicate input"),
                            ("skip", "different inputs"), ("constant", "Vary inputs")):
            with self.subTest(mode=mode):
                result = self.verify(mode, mode + ".log")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(error, result.stderr)
                self.assertFalse((self.root / ".git/ferrinux-context.unit").exists())

    def test_dirty_reference(self):
        self.load()
        (self.root.parent / "ferrinux-ref/linux/source.c").write_text("drift")
        result = self.verify("ok")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reference has tracked changes", result.stderr)

    def test_closure(self):
        self.load()
        proof = "docs/evidence/unit/README.md"
        self.stage(self.tracker, self.row.replace("work", "closed").replace("| - |\n", f"| {proof} |\n"))
        self.stage(proof, "CLOSED")
        self.reject("missing ## Acceptance")
        result = self.verify("ok")
        self.assertEqual(result.returncode, 0, result.stderr)
        receipt = result.stdout.split("\n", 1)[1]
        self.stage(proof, f"""## Acceptance unit
{receipt}
Configuration fixture
Upstream source.c:1-1 source
Implementation rust/a.rs:1-1 implementation
Consumer rust/a.rs:2-2 caller
Failure limit
Counterexample limit plus one
Internal size matches
External result matches
Constants no new constants
Result matches
Gaps none
""")
        accepted = (self.root / proof).read_text()
        self.stage(proof, accepted.replace("rust/a.rs:1-1 implementation", "rust/test.rs:1-1 absent"))
        self.reject("absent from Implementation")
        self.stage(proof, accepted.replace("rust/a.rs:2-2 caller", "rust/a.rs:1-1 implementation"))
        self.reject("separate production caller")
        self.stage(proof, accepted)
        self.reject("original unmodified")
        original = (self.root / "docs/evidence/unit/raw.log").read_text()
        self.stage("docs/evidence/unit/raw.log", "edited")
        self.reject("original unmodified")
        self.stage("docs/evidence/unit/raw.log", original)
        self.review()
        git(self.root, "commit", "-qm", "verified")
