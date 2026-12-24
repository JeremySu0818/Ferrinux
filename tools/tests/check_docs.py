#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Check bounded entry points, archive fidelity, unit maps and generated indexes."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib

from dependencies import TRACKER, parse

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs"
HISTORY = DOCS / "history/af5a7cc"
INVENTORY = DOCS / "inventory"


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def workspace():
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--format-version", "1"],
        cwd=ROOT / "rust",
    ))
    packages = {p["id"]: p for p in meta["packages"]}
    entry = next(k for k, p in packages.items() if p["name"] == "kernel-x86-64")
    edges = {
        node["id"]: [dep["pkg"] for dep in node["deps"]
                     if any(k["kind"] is None for k in dep["dep_kinds"])]
        for node in meta["resolve"]["nodes"]
    }
    seen = set()
    queue = [entry]
    while queue:
        key = queue.pop()
        if key not in seen:
            seen.add(key)
            queue.extend(edges[key])
    rows = ["package\tmanifest\tnormal_dependency_of_kernel_x86_64\tintegration_test_targets"]
    for key in sorted(meta["workspace_members"], key=lambda k: packages[k]["name"]):
        p = packages[key]
        manifest = Path(p["manifest_path"]).relative_to(ROOT)
        tests = sum("test" in t["kind"] for t in p["targets"])
        role = "entry" if key == entry else "yes" if key in seen else "no"
        rows.append(f'{p["name"]}\t{manifest}\t{role}\t{tests}')
    return "\n".join(rows) + "\n"


def evidence():
    rows = ["# Evidence by unit", "", "Search by unit or label. Each link opens the "
            "unit notes or the artifact directory. Results apply only to the recorded scope.", ""]
    for path in sorted((DOCS / "evidence").iterdir()):
        if path.is_dir():
            target = "README.md" if (path / "README.md").is_file() else ""
            rows.append(f"- [{path.name}]({path.name}/{target})")
    return "\n".join(rows) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="refresh generated indexes")
    args = parser.parse_args()
    startup = [ROOT / name for name in ("AGENTS.md", "PROGRESS.md", "PLAN.md")]
    size = sum(p.stat().st_size for p in startup)
    require(size <= 12 * 1024, f"Startup exceeds 12 KiB ({size} bytes)")
    for name, (pattern, expected) in json.loads((HISTORY / "archive.json").read_text()).items():
        parts = sorted(ROOT.glob(pattern))
        content = b"".join(p.read_bytes() for p in parts)
        require(hashlib.sha256(content).hexdigest() == expected, f"Changed snapshot: {name}")
    units = tomllib.loads((ROOT / "maps/upstream-map.toml").read_text())["unit"]
    require(len({u["id"] for u in units}) == len(units), "Duplicate map unit")
    areas = json.loads((INVENTORY / "status-map.json").read_text())["areas"]
    for name, area in areas.items():
        if (ROOT / "rust" / name).is_dir() and any((ROOT / "rust" / name).rglob("Cargo.toml")):
            require(area["status"] != "not_started", f"Review stale area: {name}")
    for path, text in [(INVENTORY / "workspace.tsv", workspace()),
                       (DOCS / "evidence/index.md", evidence())]:
        if args.write:
            path.write_text(text)
        require(path.read_text() == text, f"Stale {path.name}, regenerate with --write")
    try:
        dependencies = parse(TRACKER.read_text())
    except ValueError as error:
        raise SystemExit(str(error)) from error
    pages = startup + [TRACKER, ROOT / "README.md", DOCS / "index.md", HISTORY / "index.md",
                       DOCS / "evidence/index.md", INVENTORY / "08-functional-obligations.md",
                       INVENTORY / "foundations.md", INVENTORY / "10-integration-classification.md"]
    pages.extend(sorted((DOCS / "engineering").glob("*.md")))
    pages.extend(sorted((DOCS / "engineering/ferrinux-impl").rglob("*.md")))
    pages.extend(INVENTORY / n for n in ("07-implementation-classification.md",
                                         "09-audit-2026-12-21.md",
                                         "09-recurrence-audit-f24-f27.md"))
    pages.append(DOCS / "evidence/foundation-audit/README.md")
    for page in pages:
        for link in re.findall(r'\]\(([^)]+)\)', page.read_text()):
            if "://" not in link:
                require((page.parent / link.split("#")[0]).exists(), f"{page}: missing {link}")
    print(f"PASS: {size} startup bytes, {len(units)} map units, {len(dependencies)} dependencies, archives, indexes and links")


if __name__ == "__main__":
    main()
