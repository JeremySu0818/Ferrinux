#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Print the current obligation and source excerpts, or check a staged migration."""
import argparse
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


def load(key, upstream, rust, test, head, receipt):
    ref = pin()
    rows = parse(git("show", f"{head}:{REGISTER}"))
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
    print("Read the live diff, caller, tests and nearest raw evidence before editing.")
    sys.stdout.flush()
    with receipt.open("a") as out:
        print(head, ref, key, file=out)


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
    prefix = f"{head} {ref} "
    loaded = {line[len(prefix):] for line in receipt.read_text().splitlines()
              if line.startswith(prefix)} if receipt.exists() else set()
    active = re.search(r"^python3 tools/tests/context\.py ([a-z0-9-]+) ",
                       git("show", f"{head}:PROGRESS.md"), re.M)
    if not loaded or (active and active[1] not in loaded):
        raise ValueError("Missing current context. Read AGENTS.md and run the PLAN.md context command.")
    if "PROGRESS.md" in changed or any(p.startswith("rust/") for p in changed):
        command = re.search(r"^python3 tools/tests/context\.py (\S+) (\S+) (\S+) (\S+)$",
                            git("show", ":PROGRESS.md"), re.M)
        if not command or command[1] not in parse(git("show", ":" + REGISTER), review=True):
            raise ValueError("PROGRESS.md needs a context command with a registered ID")
        for spec, repo, rev, prefix_path in ((command[2], REF, ref, ""),
                                             (command[3], ROOT, "", "rust/"),
                                             (command[4], ROOT, "", "rust/")):
            excerpt(repo, rev, spec, prefix_path, display=False)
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
        for field in (f"Reference {ref}", f"Revision {head}", "Gaps none"):
            if field not in section.splitlines():
                raise ValueError(f"{key}: missing {field}")
        for field in ("Configuration", "Upstream", "Consumer", "Failure", "Command", "Result"):
            if not re.search(rf"^{field} \S", section, re.M):
                raise ValueError(f"{key}: missing {field}")
        log = re.search(r"^Log (docs/evidence/\S+)$", section, re.M)
        if not log or ".." in Path(log[1]).parts or log[1] == proof or not int(
                git("cat-file", "-s", ":" + log[1])):
            raise ValueError(f"{key}: need a separate nonempty tracked raw log")
        if any(p.startswith("rust/") for p in changed):
            raise ValueError("Commit the tested implementation before its closure review")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("inputs", nargs="*", help="ID upstream:start-end rust:start-end test:start-end")
    args = parser.parse_args()
    head = git("rev-parse", "HEAD").strip()
    receipt = ROOT / git("rev-parse", "--git-path", "ferrinux-context").strip()
    if args.check:
        check(head, receipt)
    elif len(args.inputs) == 4:
        load(*args.inputs, head, receipt)
    else:
        parser.error("See PLAN.md and PROGRESS.md for the context command")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
