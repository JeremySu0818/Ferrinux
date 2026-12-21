#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Find affected obligations, including previously closed consumers and cycles."""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[2]
TRACKER = ROOT / "docs/inventory/dependency-tracking.md"


def parse(text, root=ROOT, *, review=False):
    rows = {}
    for line in text.splitlines():
        if not line.startswith("|") or line.startswith(("| ID |", "|---")):
            continue
        cells = [value.strip() for value in line[1:-1].split("|")]
        if not line.endswith("|") or len(cells) != 5 or not all(cells):
            raise ValueError(f"Malformed dependency row: {line}")
        key, state, needs, gate, proof = cells
        if not re.fullmatch("[a-z][a-z0-9-]*", key) or key in rows:
            raise ValueError(f"Invalid or duplicate ID: {key}")
        if state not in {"work", "wait", "recheck", "closed"}:
            raise ValueError(f"{key}: unknown state {state}")
        if state == "closed" and not review and (
            not proof.startswith("docs/evidence/") or ".." in Path(proof).parts
            or not (root / proof).is_file()
        ):
            raise ValueError(f"{key}: missing closure evidence")
        rows[key] = (state, set() if needs == "-" else set(needs.split()), gate)
    if not rows:
        raise ValueError("Empty dependency inventory")
    for key, (state, needs, _) in rows.items():
        missing = needs - rows.keys()
        if missing:
            raise ValueError(f"{key}: unknown prerequisites {sorted(missing)}")
        if review:
            continue
        unresolved = {dep for dep in needs if rows[dep][0] != "closed"}
        if state == "closed" and unresolved:
            raise ValueError(f"{key}: reopen after changes to {sorted(unresolved)}")
        if state == "wait" and not unresolved:
            raise ValueError(f"{key}: prerequisites resolved, revisit now")
        if state == "wait" and not any(rows[x][0] in {"work", "recheck"}
                                        for x in reach(rows, [key], upstream=True)):
            raise ValueError(f"{key}: no active prerequisite, choose a cycle entry")
    return rows


def reach(rows, seeds, upstream=False):
    """Include the seeds and visit each reachable node once."""
    graph = {key: set() for key in rows}
    for consumer, (_, needs, _) in rows.items():
        for dep in needs:
            if upstream:
                graph[consumer].add(dep)
            else:
                graph[dep].add(consumer)
    todo = list(seeds)
    seen = set()
    while todo:
        key = todo.pop()
        if key not in graph:
            raise ValueError(f"Unknown dependency: {key}")
        if key not in seen:
            seen.add(key)
            todo.extend(graph[key])
    return seen


def reopen(text, selected):
    """Invalidate results in place while preserving historical proof links."""
    lines = text.splitlines(keepends=True)
    for i, line in enumerate(lines):
        fields = line.split("|")
        if line.startswith("|") and len(fields) == 7 and fields[1].strip() in selected:
            fields[2] = " recheck "
            lines[i] = "|".join(fields)
    return "".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ids", nargs="*", help="changed IDs, omit for actionable rows")
    parser.add_argument("--reopen", action="store_true",
                        help="mark the listed inputs and all consumers for review")
    args = parser.parse_args()
    if args.reopen and not args.ids:
        parser.error("--reopen requires at least one changed ID")
    try:
        text = TRACKER.read_text()
        rows = parse(text, review=bool(args.ids))
        selected = reach(rows, args.ids) if args.ids else {
            k for k, (state, _, _) in rows.items() if state in {"work", "recheck"}
        }
        if args.reopen:
            updated = reopen(text, selected)
            rows = parse(updated, review=True)
            if updated != text:
                TRACKER.write_text(updated)
    except ValueError as error:
        parser.error(str(error))
    for key in rows:
        if key in selected:
            state, _, gate = rows[key]
            print(f"{key} [{state}] {gate}")


if __name__ == "__main__":
    main()
