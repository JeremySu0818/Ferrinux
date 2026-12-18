#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.5a e820 oracle generator — extracts the baseline e820.c fragments
used by the oracle harness from the FROZEN reference tree.

Provenance model (AGENTS.md: the original implementation defines the
specification; differential experiments are the resolution mechanism):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: unique signature substrings (copied from the file by this
    script's constants below — verify-by-count: each anchor must match
    exactly one line, else the generator fails loudly).
  - Extraction: anchor line -> first '{' -> brace-balanced end.
  - Every extracted fragment is recorded (anchor, start/end line,
    sha256 of the fragment text) in provenance.json next to the output.

The oracle is TEST-ONLY tooling: compiled host-side with stub headers
(stub/linux/*.h) + the real lib/sort.c from the frozen tree. It is
never linked into the kernel build (no C enters the replacement
kernel — AGENTS.md implementation constraints).
"""

import argparse
import hashlib
import json
import os
import sys
from datetime import datetime, timezone

# Fragments to extract, in dependency order (C requires definition
# before use). Each entry: (label, anchor substring, pre_lines, source
# file relative to the tree root). `pre_lines` covers signatures whose
# declaration spans multiple lines (the anchor matches the line carrying
# the function name; N preceding lines are part of the declaration).
E820_C = "arch/x86/kernel/e820.c"
SETUP_C = "arch/x86/kernel/setup.c"
FUNCTIONS = [
    ("__e820__range_add", "__e820__range_add(struct e820_table *table", 0, E820_C),
    ("e820__range_add", "void e820__range_add(u64 start", 0, E820_C),
    ("cpcompare", "static int cpcompare(const void *a", 0, E820_C),
    ("e820_type_mergeable", "static bool e820_type_mergeable(enum e820_type type)", 0, E820_C),
    ("e820__update_table", "int e820__update_table(struct e820_table *table)", 0, E820_C),
    ("append_e820_table", "static int append_e820_table(struct boot_e820_entry *entries", 0, E820_C),
    ("e820__memory_setup_default", "char * e820__memory_setup_default(void)", 0, E820_C),
    # --- M-B.5c trim extension (the design-note §6 recorded future work:
    # the C-oracle leg for range_update/range_remove/trim_bios_range).
    # Order: e820_print_type before the range_update/remove fragments that
    # call it; the static __e820__range_update before its wrappers;
    # trim_bios_range (setup.c) LAST (calls all three e820.c entry
    # points). The static's signature spans two lines
    # ("__init static u64" + name line) -> pre_lines=1.
    ("e820_print_type", "void e820_print_type(enum e820_type type)", 0, E820_C),
    ("__e820__range_update", "__e820__range_update(struct e820_table *table", 1, E820_C),
    ("e820__range_update", "u64 e820__range_update(u64 start", 0, E820_C),
    ("e820__range_remove", "void e820__range_remove(u64 start", 0, E820_C),
    ("trim_bios_range", "static void __init trim_bios_range(void)", 0, SETUP_C),
]

# The __initdata statics block (e820.c:304-307) + struct change_member
# (:297-303). Extracted as one block: from the "struct change_member {"
# line through the new_entries declaration line.
STATICS_START_ANCHOR = "struct change_member {"
STATICS_END_ANCHOR = "struct e820_entry\tnew_entries[E820_MAX_ENTRIES];"


def find_unique(lines, anchor, what):
    hits = [i for i, l in enumerate(lines) if anchor in l]
    if len(hits) != 1:
        sys.exit(f"FATAL: anchor for {what} matched {len(hits)} lines "
                 f"(expected 1): {anchor!r}")
    return hits[0]


def brace_balance(lines, start):
    """From `start`, find the first '{' and return the index of the
    line where brace depth returns to 0."""
    depth = 0
    seen_open = False
    for i in range(start, len(lines)):
        for ch in lines[i]:
            if ch == '{':
                depth += 1
                seen_open = True
            elif ch == '}':
                depth -= 1
                if seen_open and depth == 0:
                    return i
    sys.exit(f"FATAL: unbalanced braces from line {start + 1}")


def extract(lines, start, end, label, anchor, source):
    text = "".join(lines[start:end + 1])
    return {
        "label": label,
        "anchor": anchor,
        "source": source,
        "start_line": start + 1,
        "end_line": end + 1,
        "sha256": hashlib.sha256(text.encode()).hexdigest(),
        "text": text,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="/home/jeremy/ferrinux-ref/linux",
                    help="frozen reference tree root")
    ap.add_argument("--out", required=True, help="output directory")
    args = ap.parse_args()

    # Source files are read lazily (dict path -> lines); the frozen tree
    # is only ever read.
    file_lines = {}

    def read_source(rel):
        if rel not in file_lines:
            path = os.path.join(args.ref, rel)
            with open(path, encoding="utf-8") as f:
                file_lines[rel] = f.read().splitlines(keepends=True)
        return file_lines[rel]

    lines = read_source(E820_C)

    items = []

    # Statics block: struct change_member through new_entries decl.
    s = find_unique(lines, STATICS_START_ANCHOR, "statics block start")
    e = find_unique(lines, STATICS_END_ANCHOR, "statics block end")
    if e < s:
        sys.exit("FATAL: statics block end before start")
    items.append(extract(lines, s, e, "statics+change_member",
                         STATICS_START_ANCHOR, E820_C))

    for label, anchor, pre, source in FUNCTIONS:
        src_lines = lines if source == E820_C else read_source(source)
        s = find_unique(src_lines, anchor, label)
        if pre:
            if s < pre:
                sys.exit(f"FATAL: {label} needs {pre} pre-line(s), none available")
            s -= pre
            # Loud guard: the pre-lines must be declaration continuations
            # (contain the storage-class/annotation keywords), never
            # unrelated code — a drift in the frozen source fails here.
            for k in range(s, s + pre):
                if not any(tok in src_lines[k]
                           for tok in ("__init", "static", "inline", "noinline")):
                    sys.exit(f"FATAL: {label} pre-line {k + 1} does not look "
                             f"like a declaration continuation: {src_lines[k]!r}")
        e = brace_balance(src_lines, s + pre)
        items.append(extract(src_lines, s, e, label, anchor, source))

    os.makedirs(args.out, exist_ok=True)
    gen_path = os.path.join(args.out, "oracle_generated.c")
    sources = sorted({it["source"] for it in items})
    with open(gen_path, "w", encoding="utf-8") as f:
        f.write("/* Generated by generate_oracle.py — DO NOT EDIT.\n")
        for src in sources:
            f.write(f" * Source: {os.path.join(args.ref, src)}\n")
        f.write(f" * Tree: frozen reference (v7.3.9, d88db0afbbce), read-only.\n")
        f.write(f" * Generated: {datetime.now(timezone.utc).isoformat()}\n")
        f.write(" * Each fragment below carries its source line range +\n")
        f.write(" * sha256; provenance.json holds the machine-readable record.\n")
        f.write(" */\n\n")
        # The real e820.c gets these declarations from its own include
        # chain (e820.c:12-20); the oracle supplies the stub-header
        # equivalents (test environment only). ULLONG_MAX (used by the
        # M-B.5c trim fragments' overflow clamps, e820.c:484/:560) comes
        # from the real <linux/kernel.h> -> <limits.h> chain; the host
        # libc header provides the equivalent here (bootparam-oracle
        # pattern: the includer supplies the environment).
        f.write("#include <linux/types.h>\n")
        f.write("#include <linux/sort.h>\n")
        f.write("#include <limits.h>\n\n")
        for it in items:
            f.write(f"/* === SOURCE: {it['source']}:"
                    f"{it['start_line']}-{it['end_line']} "
                    f"(anchor: {it['anchor']})\n"
                    f" * sha256(fragment): {it['sha256']} === */\n")
            f.write(it["text"])
            f.write("\n")

    prov = {
        "generator": os.path.abspath(__file__),
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "sources": sources,
        "tree": args.ref,
        "tree_policy": "frozen read-only; extraction reads only",
        "items": [
            {k: v for k, v in it.items() if k != "text"} for it in items
        ],
    }
    prov_path = os.path.join(args.out, "provenance.json")
    with open(prov_path, "w", encoding="utf-8") as f:
        json.dump(prov, f, indent=2)
        f.write("\n")

    print(f"generated {gen_path} ({len(items)} fragments)")
    print(f"provenance  {prov_path}")
    for it in items:
        print(f"  {it['label']}: lines {it['start_line']}-{it['end_line']} "
              f"sha256={it['sha256'][:16]}...")


if __name__ == "__main__":
    main()
