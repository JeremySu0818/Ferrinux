#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Print the current obligation and source excerpts, or check a staged migration."""
import argparse
import json
import shlex
from pathlib import Path
import re
import subprocess
import sys

from dependencies import ROOT, TRACKER, parse, reach

REF = ROOT.parent / "ferrinux-ref/linux"
REGISTER = TRACKER.relative_to(ROOT).as_posix()
START = ("AGENTS.md", "PROGRESS.md", "PLAN.md")


def git(*args, repo=ROOT):
    return subprocess.check_output(["git", *args], cwd=repo, text=True)


def pin():
    expected = re.search(r"\| Commit \| `([0-9a-f]{40})`", (ROOT / "docs/provenance.md").read_text())
    if not expected or git("rev-parse", "HEAD", repo=REF).strip() != expected[1]:
        raise ValueError("Reference HEAD differs from docs/provenance.md")
    return expected[1]


def excerpt(repo, rev, spec, prefix, display=True):
    path, span = spec.rsplit(":", 1)
    first, last = map(int, span.split("-"))
    if not path.startswith(prefix) or ".." in Path(path).parts or path.startswith("/"):
        raise ValueError(f"Expected {prefix} source path")
    lines = git("show", f"{rev}:{path}", repo=repo).splitlines()
    if not 1 <= first <= last <= len(lines) or last - first >= 120:
        raise ValueError(f"Invalid range (1–120 lines per excerpt): {spec}")
    if not display:
        return
    print(f"\n{rev} {spec}")
    for n in range(first, last + 1):
        print(f"{n:5} {lines[n-1]}")


def handoff(rev):
    commands = re.findall(r"^python3 tools/tests/context\.py (\S+) (\S+) (\S+) (\S+)$",
                          git("show", f"{rev}:PROGRESS.md"), re.M)
    if len(commands) != 1:
        raise ValueError("PROGRESS.md needs exactly one active context command")
    return commands[0]


def load(key, upstream, rust, test, head, receipt):
    ref = pin()
    rows = parse(git("show", f"{head}:{REGISTER}"))
    active = handoff(head)
    if key == active[0] and (key, upstream, rust, test) != active:
        raise ValueError("Wrong active excerpts. Run python3 tools/tests/context.py without arguments")
    affected = reach(rows, [key])
    for name in START:
        print((ROOT / name).read_text())
    print("Active obligation", key, rows[key][2])
    for name in sorted(affected | rows[key][1]):
        state, needs, gate = rows[name]
        print(name, state, "needs", sorted(needs), gate)
    excerpt(REF, ref, upstream, "")
    excerpt(ROOT, head, rust, "rust/")
    excerpt(ROOT, head, test, "rust/")
    print("STOP before edits. State the upstream branch, Rust mismatch, owner and")
    print("one input distinguishing the two. Inspect the live diff and raw evidence.")
    print("Before closure compare the same input on both paths, including failure and recovery.")
    print("Keep this gate open for any missing behavior:", rows[key][2])
    sys.stdout.flush()
    with receipt.open("a") as out:
        print(head, ref, key, upstream, rust, test, file=out)


def loaded_ids(receipt, head, ref):
    active = handoff(head)
    records = receipt.read_text().splitlines() if receipt.exists() else []
    current = [line.split()[2:] for line in records
               if line.startswith(f"{head} {ref} ") and len(line.split()) == 6]
    if list(active) not in current:
        raise ValueError("Missing current context. Run python3 tools/tests/context.py and read the output.")
    return {row[0] for row in current}


def verify(key, log, command, head, receipt):
    ref = pin()
    if key not in loaded_ids(receipt, head, ref):
        raise ValueError(f"Load {key} before verification")
    if not log.startswith("docs/evidence/") or ".." in Path(log).parts:
        raise ValueError("Write the raw log under docs/evidence/")
    target = ROOT / log
    if not target.resolve().is_relative_to(ROOT / "docs/evidence"):
        raise ValueError("Log path escapes evidence directory")
    if git("status", "--porcelain", "--", "rust", "tools"):
        raise ValueError("Commit implementation and test tools before verification")
    record = receipt.with_suffix("." + key)
    record.unlink(missing_ok=True)
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("xb") as output:
        result = subprocess.run(command, cwd=ROOT, stdout=output, stderr=subprocess.STDOUT)
    print(f"{log} (exit {result.returncode})")
    result.check_returncode()
    if git("rev-parse", "HEAD").strip() != head or pin() != ref:
        raise ValueError("Revision changed during verification")
    if not target.stat().st_size or git("status", "--porcelain", "--", "rust", "tools"):
        raise ValueError("Empty output or source changed during verification")
    fields = [f"Reference {ref}", f"Revision {head}", f"Command {shlex.join(command)}", f"Log {log}"]
    record.write_text(json.dumps([fields, git("hash-object", "--", log).strip()]))
    print("\n".join(fields))


def check_rows(old, new, loaded):
    for key, (_, needs, gate) in old.items():
        if key not in new or new[key][2] != gate or not needs <= new[key][1]:
            raise ValueError(f"{key}: preserve the original gate and prerequisites")
    for key, (state, _, _) in new.items():
        if state == "closed" and (key not in old or old[key][0] != "closed"):
            if key not in loaded:
                raise ValueError(f"{key}: load this obligation before closure")
            yield key


def check(head, receipt):
    changed = set(git("diff", "--cached", "--name-only", "--no-renames", "--",
                      "rust", REGISTER, "PROGRESS.md", "docs/evidence", "docs/design").splitlines())
    if not changed:
        return
    ref = pin()
    loaded = loaded_ids(receipt, head, ref)
    if "PROGRESS.md" in changed or any(p.startswith("rust/") for p in changed):
        key, upstream, rust, test = handoff("")
        previous = handoff(head)[0]
        rows = parse(git("show", ":" + REGISTER), review=True)
        if key != previous and rows.get(previous, ("",))[0] != "closed":
            if not re.search(rf"^Blocked {previous} on {key} \S", git("show", ":PROGRESS.md"), re.M):
                raise ValueError(f"Keep {previous} active or document Blocked {previous} on {key} <cause>")
        if key not in rows:
            raise ValueError("PROGRESS.md needs a registered ID")
        excerpt(REF, ref, upstream, "", display=False)
        excerpt(ROOT, "", rust, "rust/", display=False)
        excerpt(ROOT, "", test, "rust/", display=False)
    if REGISTER not in changed:
        return
    staged = git("show", ":" + REGISTER)
    old = parse(git("show", f"{head}:{REGISTER}"), review=True)
    new = parse(staged)
    for key in check_rows(old, new, loaded):
        proof = next(line.split("|")[5].strip() for line in staged.splitlines()
                     if line.startswith("|") and line.split("|")[1].strip() == key)
        if proof not in changed:
            raise ValueError(f"{key}: stage fresh closure evidence with the register")
        body = git("show", ":" + proof)
        marker = f"## Acceptance {key}\n"
        if marker not in body:
            raise ValueError(f"{proof}: missing {marker.strip()}")
        section = body.split(marker, 1)[1].split("\n## ", 1)[0]
        record = receipt.with_suffix("." + key)
        if not record.exists():
            raise ValueError(f"{key}: run context.py --verify before closing")
        fields, digest = json.loads(record.read_text())
        if fields[:2] != [f"Reference {ref}", f"Revision {head}"]:
            raise ValueError(f"{key}: stale verification")
        for field in [*fields, "Gaps none"]:
            if field not in section.splitlines():
                raise ValueError(f"{key}: missing {field}")
        for field in ("Configuration", "Upstream", "Consumer", "Counterexample", "Failure", "Result"):
            if not re.search(rf"^{field} [^<\s]", section, re.M):
                raise ValueError(f"{key}: missing {field}")
        log = fields[3].removeprefix("Log ")
        if log not in changed or log == proof or git("rev-parse", ":" + log).strip() != digest:
            raise ValueError(f"{key}: stage the original unmodified verification log")
        if git("diff", "--cached", "--name-only", "--", "rust", "tools"):
            raise ValueError("Commit the tested implementation before its closure review")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--verify", nargs=2, metavar=("ID", "LOG"))
    parser.add_argument("inputs", nargs="*", help="ID upstream:start-end rust:start-end test:start-end")
    args = parser.parse_args()
    head = git("rev-parse", "HEAD").strip()
    receipt = ROOT / git("rev-parse", "--git-path", "ferrinux-context").strip()
    if args.check:
        check(head, receipt)
    elif args.verify and args.inputs:
        verify(*args.verify, args.inputs, head, receipt)
    elif not args.verify and not args.inputs:
        load(*handoff(head), head, receipt)
    elif not args.verify and len(args.inputs) == 4:
        load(*args.inputs, head, receipt)
    else:
        parser.error("See PLAN.md and PROGRESS.md for the context command")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
