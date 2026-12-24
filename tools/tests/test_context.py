# SPDX-License-Identifier: GPL-2.0-only
"""Exercise the installed check against disposable repositories and real indexes."""
import gzip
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
        skill = "docs/engineering/ferrinux-impl"
        shutil.copytree(ROOT / skill, self.root / skill)
        git(self.root, "add", skill)
        for path in ("tools/tests/context.py", "tools/tests/dependencies.py", "tools/tests/impl.py"):
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / path, self.root / path)
            git(self.root, "add", path)
        for path, body in {
            ".gitignore": "__pycache__/\ntarget/\n",
            "rust/Cargo.toml": '[package]\nname="probe"\nversion="0.1.0"\nedition="2021"\n',
            "rust/src/lib.rs": '#[test] fn doubles() { assert_eq!(2 * 3, 6) }',
            self.tracker: self.row, "docs/provenance.md": f"| Commit | `{self.pin}` |",
            "AGENTS.md": "rules", "PROGRESS.md": self.command, "PLAN.md": "plan",
            "rust/a.rs": "fn implementation() {}\nfn caller() { implementation() }", "rust/test.rs": "test",
        }.items():
            self.stage(path, body)
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root / "rust", check=True)
        git(self.root, "add", "rust/Cargo.lock")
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

    def context(self, *args, ok=True):
        run = subprocess.run(["python3", "tools/tests/context.py", *args], cwd=self.root,
                             text=True, capture_output=True)
        self.assertEqual(run.returncode == 0, ok, run.stdout + run.stderr)
        return run.stdout if ok else run.stderr

    def exercise(self, name):
        log = "docs/evidence/unit/" + name
        self.context("--exercise", log)
        git(self.root, "add", log)
        return log

    def load(self, assess=True):
        output = subprocess.check_output(self.command.split()[:2], cwd=self.root, text=True)
        for section in ("rules", "plan", self.command):
            self.assertEqual(output.splitlines().count(section), 1)
        self.assertEqual(output.count("Process input"), 1)
        for expected in (self.pin, self.head, "implementation", "test"):
            self.assertIn(expected, output)

        self.assertIn("--- linux-semantics ---", output)
        self.assertNotIn("--- concurrency ---", output)
        if assess:
            self.context("--skills")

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
        self.reject("Run context.py --exercise")
        self.exercise("first.log")
        self.reject("Review the staged diff")
        self.review()
        self.stage("rust/a.rs", "revised")
        self.reject("Tested inputs changed")
        log = self.exercise("second.log.gz")
        with gzip.open(self.root / log, "rt") as stream:
            self.assertIn("1 passed", stream.read())
        self.reject("Review the staged diff")
        self.review()
        git(self.root, "commit", "-qm", "implementation")
        self.stage("rust/a.rs", "next")
        self.reject("Missing current context")

    def test_risk_delivery(self):
        self.load(assess=False)
        self.stage("rust/device.rs", "fn publish() {}")
        self.reject("--skills")
        self.assertNotIn("--- concurrency ---", self.context("--skills"))
        self.stage("rust/device.rs", "unsafe fn start_dma() { transfer()? }")
        self.assertIn("--skills", self.context("--review", ok=False))
        output = self.context("--skills")
        for name in ("rust-soundness", "concurrency", "failure-recovery"):
            self.assertIn(f"--- {name} ---", output)
            self.assertNotIn(f"--- {name} ---", self.context("--skills"))
        self.assertIn("Unknown risk", self.context("--skills", "unknown", ok=False))
        self.assertIn("--- concurrency ---", self.context("--skills", "concurrency"))
        self.load(assess=False)
        self.assertIn("--skills", self.context("--exercise", "docs/evidence/a.log", ok=False))
        self.context("--skills")
        self.stage("docs/engineering/ferrinux-impl/references/concurrency.md", "new material")
        self.assertIn("Reload", self.context("--review", ok=False))

    def test_removed_risk_and_manual_addition(self):
        self.load()
        self.stage("rust/src/lib.rs", "#[test] fn doubles() {}")
        self.assertIn("failure-recovery", self.context("--review", ok=False))
        output = self.context("--skills", "rust-soundness")
        self.assertIn("--- rust-soundness ---", output)
        self.assertIn("--- failure-recovery ---", output)
        self.assertNotIn("--- concurrency ---", output)

    def test_failed_or_empty_run_invalidates_success(self):
        self.load()
        self.stage("rust/src/lib.rs", "#[test] fn sum() { assert_eq!(1+1, 2) }")
        self.context("--skills")
        log = self.exercise("pass.log")
        self.assertIn("--- adversarial-review ---", self.context("--review"))
        original = (self.root / log).read_text()
        self.stage(log, "fake")
        self.reject("original workspace log")
        self.stage(log, original)
        (self.root / "rust/src/lib.rs").write_text("unstaged")
        self.reject("Stage all tested")
        self.stage("rust/src/lib.rs", "#[test] fn sum() { assert_eq!(1+1, 3) }")
        self.context("--exercise", "docs/evidence/fail.log", ok=False)
        self.assertIn("FAILED", (self.root / "docs/evidence/fail.log").read_text())
        self.stage("rust/src/lib.rs", "#[test] fn sum() { assert_eq!(1+1, 2) }")
        self.reject("Run context.py --exercise")
        self.stage("rust/src/lib.rs", "")
        self.assertIn("No passing", self.context("--exercise", "docs/evidence/empty.log", ok=False))

    def test_build_only_scope(self):
        self.load()
        self.stage("Kconfig", "config WIDGET")
        self.reject("Review the staged diff")
        report = self.context("--review")
        self.assertIn("'build': 1", report)
        self.assertIn("--- scope ---", report)
        git(self.root, "commit", "-qm", "build only")

    def test_tool_change_requires_review(self):
        self.load()
        self.stage("tools/check.py", "def poll_irq(): pass")
        self.reject("--skills")
        self.assertIn("--- concurrency ---", self.context("--skills"))
        self.reject("Review the staged diff")
        self.review()
        self.load()
        self.reject("Review the staged diff")
        self.review()
        git(self.root, "commit", "-qm", "reviewed tool")

    def test_operator_isolation_and_profile_hint(self):
        self.load()
        self.stage("prompts/private.md", "unsafe async fn hidden_irq() {}")
        self.stage("rust/資料.rs", "debug_assert!(size_of::<T>() > 0)")
        self.reject("--skills")
        output = self.context("--skills")
        self.assertNotIn("--- concurrency ---", output)
        self.assertIn("release and debug", output)
        self.assertIn("target layout", output)
        self.exercise("run.log.gz")
        review = self.context("--review")
        self.assertNotIn("private.md", review)
        git(self.root, "commit", "-qm", "profile change")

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
        receipt = "\n".join(result.stdout.splitlines()[-4:])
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
