#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Inventory the whole engineering range without writing context receipts."""
import argparse
import json
import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

from dependencies import ROOT
import impl


def git(*args):
    return subprocess.check_output(["git", "--no-optional-locks", *args], cwd=ROOT,
                                   text=True, errors="surrogateescape")


def revision(name):
    if not re.fullmatch(r"[a-fA-F0-9]{7,64}|HEAD", name):
        raise ValueError("Use a commit hash or HEAD")
    return git("rev-parse", "--verify", name + "^{commit}").strip()


def inventory(base, target):
    commits = git("rev-list", "--full-history", "--reverse", "--topo-order",
                  f"{base}..{target}", *impl.PATHS).splitlines()
    history = {}
    for commit in commits:
        paths = git("diff-tree", "--no-commit-id", "--root", "-m", "-r", "--no-renames",
                    "--name-only", "-z", commit, *impl.PATHS)
        for name in set(paths.split("\0")) - {""}:
            history.setdefault(name, []).append(commit)
    net = git("diff", "--name-only", "--no-renames", "-z", base, target, *impl.PATHS)
    endpoint = set(net.split("\0")) - {""}
    for path in endpoint:
        history.setdefault(path, [])
    return commits, history, endpoint


def export(commit, dest, roots):
    with tempfile.TemporaryFile() as stream:
        subprocess.run(["git", "archive", "--format=tar", commit, "--", *roots],
                       cwd=ROOT, stdout=stream, check=True)
        stream.seek(0)
        with tarfile.open(fileobj=stream) as archive:
            for entry in archive:
                if not (entry.isfile() or entry.isdir()) or Path(entry.name).parts[0] not in roots:
                    raise ValueError(f"Unsupported archive entry {entry.name}")
                archive.extract(entry, dest, filter="data")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=revision)
    parser.add_argument("target", type=revision)
    parser.add_argument("--list", metavar="GROUP", help="show paths with commits for a group or all")
    parser.add_argument("--scratch", nargs="+", metavar="ROOT", help="export selected inputs under /tmp")
    args = parser.parse_args()
    base, target = args.base, args.target
    for earlier, later in ((base, target), (target, "HEAD")):
        if subprocess.call(["git", "merge-base", "--is-ancestor", earlier, later], cwd=ROOT):
            raise ValueError("Expected base <= target <= current HEAD")
    commits, history, net = inventory(base, target)
    groups = impl.groups(history)
    print("Base", base, "target", target)
    print(len(commits), "engineering commits,", len(history), "paths,", len(net), "net changes")
    if args.list and args.list != "all" and args.list not in groups:
        parser.error("Choose all or one of " + ", ".join(groups))
    for group, paths in groups.items():
        print(group, len(paths))
        if args.list in (group, "all"):
            for path in paths:
                print("net" if path in net else "history", json.dumps(path, ensure_ascii=False),
                      *(c[:12] for c in history[path]))
    if not args.list:
        print("Use --list GROUP for each group. Trace unchanged producers and consumers too.")
        required = set()
        for commit in commits:
            patch = git("diff-tree", "--no-commit-id", "--root", "-m", "-r", "--no-renames",
                        "--no-ext-diff", "--no-textconv", "-U0", commit, *impl.RISK_PATHS)
            required.update(impl.risks(impl.changes(patch)))
        print("Minimum risk pages across commits:", sorted(required))
        print("Read scope.md. Add risks from contracts, records and unchanged callers.")
    if args.scratch:
        # Restrict archive pathspecs to literal, explicitly selected top-level inputs.
        for name in args.scratch:
            if name == "prompts" or name in (".", "..") or not re.fullmatch(r"[.\w-]+", name):
                raise ValueError("Expected top-level engineering inputs only")
        dest = Path(tempfile.mkdtemp(prefix="ferrinux-audit-", dir="/tmp"))
        print("Scratch", dest)
        for label, commit in (("base", base), ("target", target)):
            export(commit, dest / label, args.scratch)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError, tarfile.TarError) as error:
        sys.exit(str(error))
