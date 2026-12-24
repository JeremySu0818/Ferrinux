# SPDX-License-Identifier: GPL-2.0-only
"""Deliver bounded review material and bind the workspace run to staged inputs."""
import gzip
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

from dependencies import ROOT

SKILL = ROOT / "docs/engineering/ferrinux-impl"
CORE = ("SKILL", "linux-semantics", "counterexamples")
REVIEW = ("scope", "adversarial-review", "verification")
RISKS = {
    "rust-soundness": r"unsafe|\*(?:const|mut)\b|\bptr\b|_ptr\b|\bpin\b|unpin|repr\s*\(|"
                      r"cell\b|transmute|raw_parts|maybeuninit|\bunion\b|\bextern\b|"
                      r"layout|align_of|size_of|container_of|\bclone\b|\bdrop\b|volatile",
    "concurrency": r"atomic|(?<!b)lock|irq|preempt|rcu|barrier|fence|ordering::|mutex|spin_|"
                   r"\bcpu|per_?cpu|callback|queue|wake|wait|async|await|\bsync\b|"
                   r"\bsend\b|dma|mmio|interrupt|timer|concurrent|\bfn\s*\(",
    "failure-recovery": r"\?|\b(err|result|option|none)\b|error|fail|retry|rollback|"
                        r"alloc|free|release|acquire|cancel|timeout|partial|overflow|"
                        r"try_|unwrap|expect\(|panic!|assert\w*!|cleanup|\bgoto\b",
}
INPUTS = ("rust", "tools", "tests")


PATHS = ("--", ".", ":(top,exclude)prompts/**")
# Keep generated logs out of risk matching, but always inventory them.
RISK_PATHS = (*PATHS, ":(top,exclude)docs/evidence/**", ":(top,exclude)dist/**",
              ":(top,exclude)docs/**/*.md", ":(top,exclude)*.md")


def risks(source):
    return {name for name, pattern in RISKS.items() if re.search(pattern, source, re.I)}


def area(name):
    """Group for navigation only. Preserve unfamiliar paths and all file types."""
    path = Path(name)
    if name.startswith(("docs/evidence/", "dist/")):
        return "evidence"
    if name.startswith(("docs/inventory/", "maps/")):
        return "contracts"
    if name.startswith("docs/") or path.name in {"AGENTS.md", "PROGRESS.md", "PLAN.md"}:
        return "guidance"
    if ({"tests", "benches", "examples", "oracle"}.intersection(path.parts)
            or path.name.endswith("_test.rs")):
        return "validation"
    if (path.name.startswith(("Kconfig", "Kbuild", "Makefile", "Cargo."))
            or path.name == "build.rs" or path.suffix in {".config", ".lds", ".ld"}):
        return "build"
    if name.startswith("rust/"):
        return "kernel"
    if name.startswith(("tools/", ".githooks/")):
        return "tooling"
    return "other"


def groups(names):
    result = {}
    for name in sorted(names):
        result.setdefault(area(name), []).append(name)
    return result


def changes(patch):
    return "\n".join(line for line in patch.splitlines() if line.startswith(("+", "-")))


def page(name):
    path = SKILL / ("SKILL.md" if name == "SKILL" else f"references/{name}.md")
    if path.resolve() != path:
        raise ValueError(f"Indirect skill path: {path}")
    body = path.read_text()
    if not body.strip() or len(body.splitlines()) > 120:
        raise ValueError(f"Expected 1-120 lines in {path}")
    return body


def deliver(names):
    for name in names:
        print(f"\n--- {name} ---\n{page(name)}")
    sys.stdout.flush()


def fingerprint():
    return hashlib.sha256(json.dumps([page(n) for n in (*CORE, *RISKS, *REVIEW)]).encode()).hexdigest()


def start(receipt, head, ref, source):
    path = receipt.with_suffix(".impl.skills")
    identity = [head, ref, fingerprint()]
    prior = json.loads(path.read_text()) if path.exists() else {}
    required = risks(source)
    if prior.get("identity") == identity:
        required.update(prior["required"])
    receipt.with_suffix(".review").unlink(missing_ok=True)
    deliver(CORE)
    print("Before editing run python3 tools/tests/context.py --skills",
          "(automatic risks:", ", ".join(sorted(required)) or "none", ")")
    sys.stdout.flush()
    path.write_text(json.dumps(dict(identity=identity, required=sorted(required), loaded=[])))


def skills(git, receipt, head, ref, extra=None, review=False):
    path = receipt.with_suffix(".impl.skills")
    state = json.loads(path.read_text()) if path.exists() else {}
    if state.get("identity") != [head, ref, fingerprint()]:
        raise ValueError("Reload python3 tools/tests/context.py for the current skill")
    if git("diff", "--name-only", "--", SKILL.relative_to(ROOT).as_posix()):
        raise ValueError("Stage the skill version used for this review")
    patch = git("diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-renames",
                "-U0", *RISK_PATHS)
    required = set(state["required"]) | risks(changes(patch))
    loaded = set(state["loaded"])
    if extra is not None:
        required.update(extra)
        if required - RISKS.keys():
            raise ValueError(f"Unknown risk. Choose from {sorted(RISKS)}")
        if required - loaded:
            receipt.with_suffix(".review").unlink(missing_ok=True)
        state["required"] = sorted(required)
        # A manual request can explicitly refresh material already delivered.
        names = sorted((required - loaded) | set(extra))
        if names:
            deliver(names)
        rust = git("diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-renames",
                   "-U0", "--", "rust")
        if re.search(r"debug_assert|#\[cfg|cfg!|wrapping_|saturating_|checked_|overflow", rust):
            print("Profile-sensitive change. Compare release and debug effects in affected crates.")
        if re.search(r"repr\s*\(|align_of|size_of|extern|ioctl|syscall|endian|_bytes\(", rust):
            print("Interface change. Check target layout, bytes and errors through a real caller.")
        print("Risk pages:", ", ".join(sorted(required)) or "none",
              "— inspect indirect callers and add missed risks.")
        sys.stdout.flush()
        state["loaded"] = sorted(loaded | required)
        state["assessed"] = True
        path.write_text(json.dumps(state))
        return
    if not state.get("assessed") or required - loaded:
        raise ValueError("Run python3 tools/tests/context.py --skills before proceeding: "
                         + ", ".join(sorted(required - loaded)))
    if review:
        names = git("diff", "--cached", "--name-only", "--no-renames", "-z", *PATHS)
        print("Review scope", {k: len(v) for k, v in groups(set(names.split("\0")) - {""}).items()})
        deliver(REVIEW)


def inputs(git):
    if (git("diff", "--name-only", "--", *INPUTS)
            or git("ls-files", "--others", "--exclude-standard", "--", *INPUTS)):
        raise ValueError("Stage all tested source and tooling changes first")
    return git("diff", "--cached", "--raw", "--no-abbrev", "--no-renames", "--", *INPUTS)


def exercise(git, receipt, head, ref, log):
    record = receipt.with_suffix(".impl.workspace")
    record.unlink(missing_ok=True)
    target = ROOT / log
    if (not log.startswith("docs/evidence/") or target.resolve() != target
            or target.relative_to(ROOT).as_posix() != log or ".." in Path(log).parts):
        raise ValueError("Use a fresh path under docs/evidence/")
    snapshot = inputs(git)
    target.parent.mkdir(parents=True, exist_ok=True)
    command = ["cargo", "test", "--workspace", "--locked"]
    raw = target.with_suffix("") if target.suffix == ".gz" else target
    if target.exists() or raw.resolve() != raw:
        raise ValueError("Use a fresh workspace log path")
    with raw.open("xb") as out:
        out.write(f"Base {head}\nReference {ref}\n{snapshot}\ncd rust && {' '.join(command)}\n".encode())
        out.flush()
        run = subprocess.run(command, cwd=ROOT / "rust", stdout=out, stderr=subprocess.STDOUT)
        out.write(f"\nExit {run.returncode}\n".encode())
    with raw.open("rb") as stream:
        counts = [int(m[1]) for line in stream
                  if (m := re.match(rb"test result: ok\. (\d+) passed;", line))]
        if raw != target:
            stream.seek(0)
            with target.open("xb") as file, gzip.GzipFile(fileobj=file, mode="wb", mtime=0) as out:
                shutil.copyfileobj(stream, out)
            raw.unlink()
    print(f"{log} (exit {run.returncode})")
    run.check_returncode()
    if not sum(counts):
        raise ValueError("No passing workspace tests observed")
    if inputs(git) != snapshot or git("rev-parse", "HEAD").strip() != head:
        raise ValueError("Tested inputs changed during workspace run")
    digest = git("hash-object", "--", log).strip()
    record.write_text(json.dumps([head, ref, snapshot, log, digest]))
    print(sum(counts), "passed. Inspect and stage the original log before --review.")


def tested(git, receipt, head, ref):
    path = receipt.with_suffix(".impl.workspace")
    if not path.exists():
        raise ValueError("Run context.py --exercise docs/evidence/UNIT/RUN.log")
    base, pin, snapshot, log, digest = json.loads(path.read_text())
    if [base, pin, snapshot] != [head, ref, inputs(git)]:
        raise ValueError("Tested inputs changed. Repeat --exercise with a fresh log")
    if git("ls-files", "--stage", "--", ":(literal)" + log).split()[:2] != ["100644", digest]:
        raise ValueError("Stage the original workspace log")
