#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Print the current obligation and source excerpts, or check a staged migration."""
import argparse
import json
import os
import tempfile
import shlex
from pathlib import Path
import re
import subprocess
import sys

import impl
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
    if display:
        print(f"\n{rev} {spec}")
        for n in range(first, last + 1):
            print(f"{n:5} {lines[n-1]}")
    return "\n".join(lines[first-1:last])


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
    print("Active obligation", key)
    for name in sorted(affected | rows[key][1]):
        state, needs, gate = rows[name]
        print(name, state, "needs", sorted(needs), gate)
    source = [excerpt(REF, ref, upstream, ""), excerpt(ROOT, head, rust, "rust/"),
              excerpt(ROOT, head, test, "rust/")]
    impl.start(receipt, head, ref, "\n".join(source))
    print("STOP before edits. State the upstream branch, Rust mismatch, owner and")
    print("one input distinguishing the two. Inspect the live diff and raw evidence.")
    print("Compare BOTH the internal memory path and external results on the same inputs.")
    print("Keep incomplete gates open. Follow docs/engineering/context.md.")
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


def observations(path):
    """Compare typed values, without treating false, 0 and 0.0 as equal."""
    cases = {}
    with path.open() as source:
        for line in source:
            row = json.loads(line)
            if not isinstance(row, dict) or set(row) != {"input", "internal", "external"}:
                raise ValueError(f"{path.name}: expected input, internal and external")
            case = json.dumps(row["input"], sort_keys=True, allow_nan=False)
            if case in cases:
                raise ValueError(f"{path.name}: duplicate input {case}")
            events = row["internal"].get("path") if isinstance(row["internal"], dict) else None
            if not isinstance(events, list) or not events or not all(isinstance(e, dict) and e for e in events):
                raise ValueError(f"{path.name}: missing internal path events")
            cases[case] = {}
            for side in ("internal", "external"):
                if not isinstance(row[side], dict) or not row[side]:
                    raise ValueError(f"{path.name}: missing {side} state")
                cases[case][side] = json.dumps(row[side], sort_keys=True, allow_nan=False)
    return cases


def compare(command, target, key, ref, head):
    with tempfile.TemporaryDirectory() as temp, target.open("xb") as output:
        linux, rust = (Path(temp) / side for side in ("linux", "rust"))
        env = dict(os.environ, FERRINUX_LINUX_OBSERVATIONS=str(linux),
                   FERRINUX_RUST_OBSERVATIONS=str(rust), FERRINUX_ID=key,
                   FERRINUX_REFERENCE=ref, FERRINUX_REVISION=head)
        result = subprocess.run(command, cwd=ROOT, env=env, stdout=output, stderr=subprocess.STDOUT)
        output.write(f"\nExit {result.returncode}\n".encode())
        for path in (linux, rust):
            if path.is_file() and not path.is_symlink():
                output.write(f"\nObservations {path.name}\n".encode())
                output.write(path.read_bytes())
        print(f"{target.relative_to(ROOT)} (exit {result.returncode})")
        result.check_returncode()
        if any(p.is_symlink() or not p.is_file() for p in (linux, rust)) or linux.samefile(rust):
            raise ValueError("Missing separate Linux and Rust observations. See docs/engineering/context.md")
        expected, actual = observations(linux), observations(rust)
        if expected.keys() != actual.keys():
            raise ValueError("Linux and Rust ran different inputs")
        for case in expected:
            for side in ("internal", "external"):
                if expected[case][side] != actual[case][side]:
                    raise ValueError(f"Linux and Rust disagree on {side} for {case}")
        if len({tuple(result.values()) for result in expected.values()}) < 2:
            raise ValueError("Vary inputs until at least two observable outcomes differ")


def verify(key, log, command, head, receipt):
    ref = pin()
    if key not in loaded_ids(receipt, head, ref):
        raise ValueError(f"Load {key} before verification")
    record = receipt.with_suffix("." + key)
    record.unlink(missing_ok=True)
    impl.skills(git, receipt, head, ref, review=True)
    if not log.startswith("docs/evidence/") or ".." in Path(log).parts:
        raise ValueError("Write the raw log under docs/evidence/")
    target = ROOT / log
    if not target.resolve().is_relative_to(ROOT / "docs/evidence"):
        raise ValueError("Log path escapes evidence directory")
    if git("status", "--porcelain", "--", "rust", "tools", "tests"):
        raise ValueError("Commit implementation and test tools before verification")
    if git("status", "--porcelain", "--untracked-files=no", repo=REF):
        raise ValueError("Reference has tracked changes")
    program = Path(command[0])
    if (program.parts[:1] not in (("tools",), ("tests",)) or ".." in program.parts
            or (ROOT / program).resolve() != ROOT / program
            or not git("ls-tree", head, "--", program.as_posix()).startswith("100755 blob ")):
        raise ValueError("Run a committed executable under tools/ or tests/ directly")
    target.parent.mkdir(parents=True, exist_ok=True)
    compare(command, target, key, ref, head)
    if (git("rev-parse", "HEAD").strip() != head or pin() != ref
            or git("status", "--porcelain", "--untracked-files=no", repo=REF)):
        raise ValueError("Revision changed during verification")
    if git("status", "--porcelain", "--", "rust", "tools", "tests"):
        raise ValueError("Source changed during verification")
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


def review_index(head, receipt, review, ref):
    impl.skills(git, receipt, head, ref, review=review)
    if git("diff", "--cached", "--no-renames", "--name-only", "--", "rust"):
        impl.tested(git, receipt, head, ref)
    # Bind the review to staged paths, object IDs and modes.
    paths = ("--", ".", ":(top,exclude)prompts/**")
    staged = git("diff", "--cached", "--raw", "--no-abbrev", "--no-renames", *paths)
    path = receipt.with_suffix(".review")
    if review:
        key = handoff(head)[0]
        print(key, parse(git("show", f"{head}:{REGISTER}"))[key][2])
        print(git("diff", "--cached", "--stat", "--no-renames", *paths))
        print("Check each new constant against Linux. Verify the production caller and varied inputs.")
        sys.stdout.flush()
        path.write_text(head + "\n" + staged)
    elif not path.exists() or path.read_text() != head + "\n" + staged:
        raise ValueError("Review the staged diff and run python3 tools/tests/context.py --review")


def check(head, receipt, review=False):
    names = git("diff", "--cached", "--name-only", "-z", "--no-renames", "--",
                *impl.INPUTS, REGISTER, "PROGRESS.md", "docs/evidence", "docs/design")
    changed = set(names.split("\0")) - {""}
    if not changed:
        return
    ref = pin()
    loaded = loaded_ids(receipt, head, ref)
    if "PROGRESS.md" in changed or any(p.startswith("rust/") for p in changed):
        key, upstream, rust, test = handoff("")
        previous = handoff(head)[0]
        rows = parse(git("show", ":" + REGISTER), review=True)
        if key != previous and previous in rows and rows[previous][0] != "closed":
            if key not in reach(rows, [previous], upstream=True) or rows[key][0] == "closed":
                raise ValueError(f"{key} must be an unresolved prerequisite of {previous}")
            if not re.search(rf"^Blocked {previous} on {key} \S", git("show", ":PROGRESS.md"), re.M):
                raise ValueError(f"Keep {previous} active or document Blocked {previous} on {key} <cause>")
        if key not in rows:
            raise ValueError("PROGRESS.md needs a registered ID")
        excerpt(REF, ref, upstream, "", display=False)
        excerpt(ROOT, "", rust, "rust/", display=False)
        excerpt(ROOT, "", test, "rust/", display=False)
    if REGISTER not in changed:
        if any(p.split("/")[0] in impl.INPUTS for p in changed) or review:
            review_index(head, receipt, review, ref)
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
        sites = {}
        for field in ("Upstream", "Implementation", "Consumer"):
            source = re.search(rf"^{field} (\S+) (\w+)\b", section, re.M)
            if not source:
                raise ValueError(f"{key}: cite {field} path:start-end symbol")
            spec, symbol = source.groups()
            if field == "Upstream":
                code = excerpt(REF, ref, spec, "", display=False)
            else:
                path = Path(spec.rsplit(":", 1)[0])
                if path.suffix != ".rs" or {"tests", "examples", "benches"}.intersection(path.parts):
                    raise ValueError(f"{key}: {field} requires production Rust")
                code = excerpt(ROOT, head, spec, "rust/", display=False)
            if not re.search(rf"\b{re.escape(symbol)}\b", code):
                raise ValueError(f"{key}: {symbol} absent from {field} excerpt")
            sites[field] = (spec, symbol)
        if sites["Implementation"] == sites["Consumer"]:
            raise ValueError(f"{key}: identify a separate production caller")
        for field in ("Configuration", "Counterexample", "Failure", "Internal", "External", "Constants", "Result"):
            if not re.search(rf"^{field} [^<\s]", section, re.M):
                raise ValueError(f"{key}: missing {field}")
        log = fields[3].removeprefix("Log ")
        if log not in changed or log == proof or git("rev-parse", ":" + log).strip() != digest:
            raise ValueError(f"{key}: stage the original unmodified verification log")
        if git("diff", "--cached", "--name-only", "--", "rust", "tools", "tests"):
            raise ValueError("Commit the tested implementation before its closure review")

    review_index(head, receipt, review, ref)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--skills", action="store_true", help="load required risk pages plus optional names")
    mode.add_argument("--exercise", metavar="LOG", help="run workspace tests against staged inputs")
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--review", action="store_true", help="review staged changes before commit")
    mode.add_argument("--verify", nargs=2, metavar=("ID", "LOG"))
    parser.add_argument("inputs", nargs="*", help="ID upstream:start-end rust:start-end test:start-end")
    args = parser.parse_args()
    head = git("rev-parse", "HEAD").strip()
    receipt = ROOT / git("rev-parse", "--git-path", "ferrinux-context").strip()
    if args.skills or args.exercise:
        ref = pin()
        loaded_ids(receipt, head, ref)
        if args.skills:
            impl.skills(git, receipt, head, ref, extra=args.inputs)
        elif args.inputs:
            parser.error("--exercise takes one log path")
        else:
            impl.skills(git, receipt, head, ref)
            impl.exercise(git, receipt, head, ref, args.exercise)
    elif args.check or args.review:
        check(head, receipt, args.review)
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
