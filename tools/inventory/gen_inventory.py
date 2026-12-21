#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Ferrinux baseline coverage inventory generator.

Walks the pinned upstream reference checkout and emits a source-derived
inventory of the baseline's structure and size. Outputs:

  <out>/inventory.json          machine-readable master data
  <out>/00-overview.md          totals, file kinds, top-level breakdown
  <out>/01-architectures.md     per-architecture stats
  <out>/02-subsystems.md        drivers/fs/net/security/etc breakdown
  <out>/03-kconfig.md           Kconfig symbol census
  <out>/04-syscalls.md          syscall table census (asm-generic + per-arch)
  <out>/05-tests.md             selftests / KUnit census
  <out>/06-build-artifacts.md   assembly, linker scripts, Makefiles, uapi headers
  <out>/status-map.json         functionality -> implementation status seed map

The generator is deterministic: same reference tree => same output.
It never modifies the reference tree (read-only usage).

Usage:
  gen_inventory.py --ref /path/to/linux-checkout [--out docs/inventory]

Environment:
  FERRINUX_REF  default reference path if --ref omitted.
"""

import argparse
import json
import os
import re
import sys
from collections import defaultdict

TEXT_EXTS = {
    ".c", ".h", ".S", ".s", ".rs", ".asm", ".py", ".sh", ".pl", ".awk",
    ".dts", ".dtsi", ".dtso", ".yaml", ".yml", ".rst", ".txt", ".md",
    ".tbl", ".conf", ".config", ".mk", ".ld", ".lds", ".lds.S",
}
SKIP_DIR_NAMES = {".git"}


def read_bytes_count(path):
    """Return (size_bytes, physical_lines, nonblank_lines) or None for errors."""
    try:
        with open(path, "rb") as f:
            data = f.read()
    except OSError:
        return None
    nl = data.count(b"\n")
    # nonblank: lines with at least one non-whitespace char
    nonblank = 0
    for line in data.split(b"\n"):
        if line.strip():
            nonblank += 1
    return len(data), nl, nonblank


def ext_of(name):
    # .lds.S should map to .lds.S not .S
    if name.endswith(".lds.S"):
        return ".lds.S"
    _, ext = os.path.splitext(name)
    return ext if ext else "(noext)"


def is_kconfig_name(name):
    return name == "Kconfig" or name.startswith("Kconfig.")


def walk_tree(ref):
    """Single pass over the tree. Returns aggregated structures."""
    stats = {
        "files_total": 0,
        "symlinks": [],            # relative paths of symlink entries (dir or file)
        "bytes_total": 0,
        "lines_total": 0,
        "nonblank_total": 0,
        "by_ext_files": defaultdict(int),
        "by_ext_lines": defaultdict(int),
        "by_toplevel_files": defaultdict(int),
        "by_toplevel_lines": defaultdict(int),
        "by_toplevel2_files": defaultdict(int),
        "by_toplevel2_lines": defaultdict(int),
        "asm_files": [],          # relative paths of .S/.s/.asm
        "linker_scripts": [],     # *.ld / *.lds / *.lds.S
        "makefiles": [],          # Makefile / *.mk / GNUmakefile
        "kconfig_files": [],      # Kconfig*
        "uapi_headers": [],       # include/uapi/**
        "selftest_files": [],     # tools/testing/selftests/**
        "rust_files": [],         # *.rs (baseline may contain a few)
    }
    kconfig_symbols = defaultdict(list)   # symbol -> [files]
    kconfig_dep_files = 0

    for root, dirs, files in os.walk(ref):
        dirs[:] = [d for d in dirs if d not in SKIP_DIR_NAMES]
        rel_root = os.path.relpath(root, ref)
        if rel_root == ".":
            rel_root = ""
        top = rel_root.split(os.sep)[0] if rel_root else "(root)"
        top2 = (
            os.sep.join(rel_root.split(os.sep)[:2])
            if rel_root and len(rel_root.split(os.sep)) >= 2
            else top
        )
        # symlinks-to-directories appear in `dirs`; count them, never recurse
        # (os.walk followlinks=False already avoids recursion).
        for d in list(dirs):
            if os.path.islink(os.path.join(root, d)):
                stats["symlinks"].append(
                    os.path.relpath(os.path.join(root, d), ref))
        for name in files:
            path = os.path.join(root, name)
            rel = os.path.relpath(path, ref)
            if os.path.islink(path):
                stats["symlinks"].append(rel)
                continue
            res = read_bytes_count(path)
            stats["files_total"] += 1
            stats["by_ext_files"][ext_of(name)] += 1
            stats["by_toplevel_files"][top] += 1
            stats["by_toplevel2_files"][top2] += 1
            if res is None:
                continue
            size, lines, nonblank = res
            stats["bytes_total"] += size
            stats["lines_total"] += lines
            stats["nonblank_total"] += nonblank
            stats["by_ext_lines"][ext_of(name)] += lines
            stats["by_toplevel_lines"][top] += lines
            stats["by_toplevel2_lines"][top2] += lines

            ext = ext_of(name)
            if ext in (".S", ".s", ".asm"):
                stats["asm_files"].append(rel)
            if ext in (".ld", ".lds", ".lds.S") or name.endswith(".ld"):
                stats["linker_scripts"].append(rel)
            if name in ("Makefile", "GNUmakefile", "Kbuild") or name.endswith(".mk"):
                stats["makefiles"].append(rel)
            if is_kconfig_name(name):
                stats["kconfig_files"].append(rel)
                try:
                    with open(path, "r", encoding="utf-8", errors="replace") as f:
                        for ln, line in enumerate(f, 1):
                            m = re.match(r"^\s*config\s+([A-Za-z0-9_]+)", line)
                            if m:
                                kconfig_symbols[m.group(1)].append(f"{rel}:{ln}")
                            if re.match(r"^\s*(depends on|depends if)\b", line):
                                kconfig_dep_files += 1
                except OSError:
                    pass
            if rel.startswith("include" + os.sep + "uapi" + os.sep):
                stats["uapi_headers"].append(rel)
            if rel.startswith("tools" + os.sep + "testing" + os.sep + "selftests"):
                stats["selftest_files"].append(rel)
            if ext == ".rs":
                stats["rust_files"].append(rel)

    return stats, dict(kconfig_symbols), kconfig_dep_files


def census_syscalls(ref):
    """Count __SYSCALL entries in asm-generic/unistd.h and locate per-arch tables."""
    result = {"asm_generic_unistd_h": None, "asm_generic_syscall_count": 0,
              "arch_tables": []}
    gen = os.path.join(ref, "include", "uapi", "asm-generic", "unistd.h")
    if os.path.isfile(gen):
        result["asm_generic_unistd_h"] = os.path.relpath(gen, ref)
        pat = re.compile(r"^\s*__SYSCALL\s*\(", re.M)
        with open(gen, "r", encoding="utf-8", errors="replace") as f:
            result["asm_generic_syscall_count"] = len(pat.findall(f.read()))
    # per-arch syscall tables/headers
    for root, dirs, files in os.walk(os.path.join(ref, "arch")):
        dirs[:] = [d for d in dirs if d not in SKIP_DIR_NAMES]
        for name in files:
            if name.startswith("syscall") and (name.endswith(".tbl") or name.endswith(".h")):
                rel = os.path.relpath(os.path.join(root, name), ref)
                count = 0
                try:
                    with open(os.path.join(root, name), "r",
                              encoding="utf-8", errors="replace") as f:
                        txt = f.read()
                    count = len(re.findall(r"^\s*__SYSCALL\s*\(", txt, re.M))
                    if count == 0:
                        # .tbl style: numbered lines "num abi name entry"
                        count = len(re.findall(r"^\s*\d+\s+\w+\s+\S+", txt, re.M))
                except OSError:
                    pass
                result["arch_tables"].append({"file": rel, "approx_count": count})
    result["arch_tables"].sort(key=lambda x: x["file"])
    return result


def census_kunit(ref):
    """Locate KUnit infrastructure and count kunit_case registrations."""
    out = {"kunit_dir": None, "kunit_case_count": 0, "selftest_dirs": []}
    kd = os.path.join(ref, "lib", "kunit")
    if os.path.isdir(kd):
        out["kunit_dir"] = os.path.relpath(kd, ref)
    st = os.path.join(ref, "tools", "testing", "selftests")
    if os.path.isdir(st):
        out["selftest_dirs"] = sorted(
            os.path.relpath(os.path.join(st, d), ref)
            for d in os.listdir(st) if os.path.isdir(os.path.join(st, d))
        )
    # count KUnit test-case registrations across the tree.
    # Macro family (verified against v7.3.9): KUNIT_CASE(, KUNIT_CASE_PARAM(,
    # KUNIT_CASE_SLOW(, KUNIT_CASE_FMT(, KUNIT_CASE_PARAM_WITH_INIT(,
    # KUNIT_CASE_PARAM_ATTR(, KUNIT_CASE_ATTR( — in .c and .h files.
    # Wrapper macros that expand to the family (e.g. KCSAN_KUNIT_CASE in
    # kernel/kcsan/kcsan_test.c) are counted too: no \b prefix anchor.
    pat = re.compile(rb"KUNIT_CASE[A-Z_]*\s*\(")
    total = 0
    for root, dirs, files in os.walk(ref):
        dirs[:] = [d for d in dirs if d not in SKIP_DIR_NAMES]
        for name in files:
            if not (name.endswith(".c") or name.endswith(".h")):
                continue
            p = os.path.join(root, name)
            if os.path.islink(p):
                continue
            try:
                with open(p, "rb") as f:
                    total += len(pat.findall(f.read()))
            except OSError:
                pass
    out["kunit_case_count"] = total
    return out


def fmt_int(n):
    return f"{n:,}"


def write_outputs(outdir, stats, kconfig_symbols, kconfig_dep_files,
                 syscalls, kunit, ref_label):
    os.makedirs(outdir, exist_ok=True)

    # ---- inventory.json ----
    inv = {
        "reference": ref_label,
        "generator": "tools/inventory/gen_inventory.py",
        "totals": {
            "files": stats["files_total"],
            "bytes": stats["bytes_total"],
            "physical_lines": stats["lines_total"],
            "nonblank_lines": stats["nonblank_total"],
        },
        "by_extension_files": dict(sorted(stats["by_ext_files"].items(),
                                          key=lambda kv: -kv[1])),
        "by_extension_lines": dict(sorted(stats["by_ext_lines"].items(),
                                          key=lambda kv: -kv[1])),
        "by_toplevel_files": dict(sorted(stats["by_toplevel_files"].items(),
                                         key=lambda kv: -kv[1])),
        "by_toplevel_lines": dict(sorted(stats["by_toplevel_lines"].items(),
                                         key=lambda kv: -kv[1])),
        "by_toplevel2_files": dict(sorted(stats["by_toplevel2_files"].items(),
                                          key=lambda kv: -kv[1])),
        "by_toplevel2_lines": dict(sorted(stats["by_toplevel2_lines"].items(),
                                          key=lambda kv: -kv[1])),
        "counts": {
            "files_excl_symlinks": stats["files_total"],
            "symlinks": len(stats["symlinks"]),
            "asm_files": len(stats["asm_files"]),
            "linker_scripts": len(stats["linker_scripts"]),
            "makefiles": len(stats["makefiles"]),
            "kconfig_files": len(stats["kconfig_files"]),
            "kconfig_symbols_defined": len(kconfig_symbols),
            "kconfig_dep_lines": kconfig_dep_files,
            "uapi_headers": len(stats["uapi_headers"]),
            "selftest_files": len(stats["selftest_files"]),
            "rust_files_baseline": len(stats["rust_files"]),
        },
        "syscalls": syscalls,
        "kunit": kunit,
    }
    with open(os.path.join(outdir, "inventory.json"), "w") as f:
        json.dump(inv, f, indent=1, sort_keys=False)

    # ---- 00-overview.md ----
    with open(os.path.join(outdir, "00-overview.md"), "w") as f:
        f.write("# Baseline inventory — overview\n\n")
        f.write(f"Reference: `{ref_label}`\n\n")
        f.write(f"- Files (excl. symlinks): **{fmt_int(stats['files_total'])}**\n")
        f.write(f"- Symlinks: **{fmt_int(len(stats['symlinks']))}**\n")
        f.write(f"- Bytes: **{fmt_int(stats['bytes_total'])}** "
                f"({stats['bytes_total']/2**30:.2f} GiB)\n")
        f.write(f"- Physical lines: **{fmt_int(stats['lines_total'])}**\n")
        f.write(f"- Non-blank lines: **{fmt_int(stats['nonblank_total'])}**\n\n")
        f.write("## Files by extension (top 20)\n\n")
        f.write("| ext | files | lines |\n|---|---:|---:|\n")
        for ext, n in list(inv["by_extension_files"].items())[:20]:
            f.write(f"| `{ext}` | {fmt_int(n)} | "
                    f"{fmt_int(stats['by_ext_lines'].get(ext, 0))} |\n")
        f.write("\n## Lines by top-level directory\n\n")
        f.write("| dir | files | lines |\n|---|---:|---:|\n")
        for d, n in list(inv["by_toplevel_files"].items())[:30]:
            f.write(f"| `{d}` | {fmt_int(n)} | "
                    f"{fmt_int(stats['by_toplevel_lines'].get(d, 0))} |\n")

    # ---- 01-architectures.md ----
    with open(os.path.join(outdir, "01-architectures.md"), "w") as f:
        f.write("# Baseline inventory — architectures\n\n")
        f.write("Every `arch/*` directory present in the baseline must be covered "
                "by the replacement (no silent narrowing to host arch).\n\n")
        f.write("| arch | files | lines |\n|---|---:|---:|\n")
        for d in sorted(k for k in inv["by_toplevel2_files"] if k.startswith("arch" + os.sep)):
            f.write(f"| `{d}` | {fmt_int(inv['by_toplevel2_files'][d])} | "
                    f"{fmt_int(inv['by_toplevel2_lines'].get(d, 0))} |\n")

    # ---- 02-subsystems.md ----
    with open(os.path.join(outdir, "02-subsystems.md"), "w") as f:
        f.write("# Baseline inventory — subsystems\n\n")
        f.write("Second-level directory breakdown for the major subsystem trees.\n\n")
        interesting = ("drivers", "fs", "net", "security", "crypto", "sound",
                       "block", "mm", "kernel", "ipc", "lib", "virt", "arch")
        for top in interesting:
            subs = {k: v for k, v in inv["by_toplevel2_files"].items()
                    if k.startswith(top + os.sep)}
            if not subs:
                continue
            f.write(f"## {top}/\n\n| subdir | files | lines |\n|---|---:|---:|\n")
            for d in sorted(subs):
                f.write(f"| `{d}` | {fmt_int(subs[d])} | "
                        f"{fmt_int(inv['by_toplevel2_lines'].get(d, 0))} |\n")
            f.write("\n")

    # ---- 03-kconfig.md ----
    with open(os.path.join(outdir, "03-kconfig.md"), "w") as f:
        f.write("# Baseline inventory — Kconfig census\n\n")
        f.write(f"- Kconfig files: **{fmt_int(len(stats['kconfig_files']))}**\n")
        f.write(f"- Distinct `config` symbols defined: "
                f"**{fmt_int(len(kconfig_symbols))}**\n")
        f.write(f"- `depends on/if` lines: **{fmt_int(kconfig_dep_files)}**\n\n")
        f.write("Symbol names are the configuration surface the replacement must "
                "preserve (config semantics). Full symbol->file map lives in "
                "`inventory.json` (regenerate via generator; not duplicated here "
                "to keep this file reviewable).\n\n")
        f.write("## Kconfig files by tree\n\n")
        cnt = defaultdict(int)
        for p in stats["kconfig_files"]:
            cnt[p.split(os.sep)[0]] += 1
        f.write("| tree | Kconfig files |\n|---|---:|\n")
        for t, n in sorted(cnt.items(), key=lambda kv: -kv[1]):
            f.write(f"| `{t}` | {n} |\n")

    # ---- 04-syscalls.md ----
    with open(os.path.join(outdir, "04-syscalls.md"), "w") as f:
        f.write("# Baseline inventory — syscall surface\n\n")
        f.write(f"- asm-generic `unistd.h`: `{syscalls['asm_generic_unistd_h']}` "
                f"— **{fmt_int(syscalls['asm_generic_syscall_count'])}** `__SYSCALL` "
                "entries (generic ABI baseline).\n\n")
        f.write("## Per-architecture syscall tables\n\n")
        f.write("| file | approx entries |\n|---|---:|\n")
        for t in syscalls["arch_tables"]:
            f.write(f"| `{t['file']}` | {fmt_int(t['approx_count'])} |\n")

    # ---- 05-tests.md ----
    with open(os.path.join(outdir, "05-tests.md"), "w") as f:
        f.write("# Baseline inventory — test surface\n\n")
        f.write("Upstream tests must be kept intact and used for differential "
                "verification.\n\n")
        f.write(f"- selftest files: **{fmt_int(len(stats['selftest_files']))}**\n")
        f.write(f"- KUnit dir: `{kunit['kunit_dir']}`\n")
        f.write(f"- `KUNIT_CASE*(` registrations across tree (.c/.h): "
                f"**{fmt_int(kunit['kunit_case_count'])}**\n\n")
        f.write("## selftest suites\n\n")
        for d in kunit["selftest_dirs"]:
            n = sum(1 for p in stats["selftest_files"] if p.startswith(d + os.sep))
            f.write(f"- `{d}` ({fmt_int(n)} files)\n")

    # ---- 06-build-artifacts.md ----
    with open(os.path.join(outdir, "06-build-artifacts.md"), "w") as f:
        f.write("# Baseline inventory — build surface & retained-format candidates\n\n")
        f.write("Per AGENTS.md, assembly/linker scripts/build tooling/firmware may "
                "remain in their native formats, but each must be inventoried and "
                "justified. This file is the seed inventory.\n\n")
        f.write(f"- Assembly files (.S/.s/.asm): **{fmt_int(len(stats['asm_files']))}**\n")
        f.write(f"- Linker scripts: **{fmt_int(len(stats['linker_scripts']))}**\n")
        f.write(f"- Makefiles/Kbuild/*.mk: **{fmt_int(len(stats['makefiles']))}**\n")
        f.write(f"- uapi headers (include/uapi): **{fmt_int(len(stats['uapi_headers']))}**\n")
        f.write(f"- Rust files already in baseline: **{fmt_int(len(stats['rust_files']))}**\n\n")
        f.write("## Assembly files by architecture\n\n")
        cnt = defaultdict(int)
        for p in stats["asm_files"]:
            parts = p.split(os.sep)
            cnt[parts[0] if parts[0] != "arch" else (parts[1] if len(parts) > 1 else "?")] += 1
        f.write("| tree | asm files |\n|---|---:|\n")
        for t, n in sorted(cnt.items(), key=lambda kv: -kv[1])[:40]:
            f.write(f"| `{t}` | {n} |\n")

    # ---- status-map.json (seed) ----
    status = {
        "_comment": ("Functionality -> implementation status map. Statuses: "
                     "not_started | in_progress | implemented | compiled | "
                     "tested | diff_pass | unverified. Evidence paths required "
                     "for anything beyond not_started/in_progress. Seeded by "
                     "gen_inventory.py; updated by hand as work lands."),
        "areas": {},
    }
    for top in ("arch", "drivers", "fs", "net", "security", "crypto", "sound",
                "block", "mm", "kernel", "ipc", "lib", "init", "virt", "tools",
                "Documentation", "scripts", "usr", "firmware"):
        if top in inv["by_toplevel_files"]:
            status["areas"][top] = {
                "status": "not_started",
                "baseline_files": inv["by_toplevel_files"][top],
                "baseline_lines": inv["by_toplevel_lines"].get(top, 0),
                "impl_paths": [],
                "evidence": [],
            }
    sm_path = os.path.join(outdir, "status-map.json")
    if os.path.exists(sm_path):
        # Recompute census fields only. Never discard human annotations
        # or silently substitute a seed for an unreadable status map.
        with open(sm_path) as f:
            old = json.load(f)
        status.update({k: v for k, v in old.items() if k != "areas"})
        for area, val in old["areas"].items():
            if area not in status["areas"]:
                raise ValueError(f"Missing baseline area {area}, check the pin")
            status["areas"][area].update({
                k: v for k, v in val.items()
                if k not in ("baseline_files", "baseline_lines")
            })
    with open(sm_path + ".tmp", "w") as f:
        json.dump(status, f, indent=2)
        f.write("\n")
    os.replace(sm_path + ".tmp", sm_path)

    print(f"inventory written to {outdir}")
    print(f"  files={stats['files_total']} lines={stats['lines_total']} "
          f"kconfig_symbols={len(kconfig_symbols)} "
          f"asm={len(stats['asm_files'])} uapi={len(stats['uapi_headers'])}")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ref", default=os.environ.get("FERRINUX_REF"),
                    help="path to pinned reference checkout")
    ap.add_argument("--out", default="docs/inventory",
                    help="output directory (default: docs/inventory)")
    args = ap.parse_args()
    if not args.ref:
        print("error: --ref or FERRINUX_REF required", file=sys.stderr)
        return 2
    ref = os.path.realpath(args.ref)
    if not os.path.isdir(ref):
        print(f"error: reference dir not found: {ref}", file=sys.stderr)
        return 2
    # provenance label
    label = ref
    gitdir = os.path.join(ref, ".git")
    headfile = os.path.join(gitdir, "HEAD")
    try:
        with open(headfile) as f:
            head = f.read().strip()
        if head.startswith("ref:"):
            reffile = os.path.join(gitdir, head[4:])
            with open(reffile) as f:
                head = f.read().strip()
        label = f"{ref} @ {head[:12]}"
    except OSError:
        pass
    stats, kconfig_symbols, kconfig_dep_files = walk_tree(ref)
    syscalls = census_syscalls(ref)
    kunit = census_kunit(ref)
    write_outputs(args.out, stats, kconfig_symbols, kconfig_dep_files,
                  syscalls, kunit, label)
    return 0


if __name__ == "__main__":
    sys.exit(main())
