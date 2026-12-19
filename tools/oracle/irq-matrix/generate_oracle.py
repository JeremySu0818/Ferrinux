#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""F.7b irq_matrix oracle generator — stages the FROZEN
kernel/irq/matrix.c (whole file, verbatim minus includes/tracepoints/
debug_show) and derives the BOOT-REPLAY scenario corpus from the
FROZEN arch/x86 sources + the reference .config.

Provenance model (identical to the buddy/spinlock oracles, AGENTS.md):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). Extraction reads only.
  - matrix.c is NOT fragmented: the whole file minus the #include
    lines, the CREATE_TRACE_POINTS define and the seq_file
    irq_matrix_debug_show tail (the harness's shim provides the
    kernel API; fragmenting would break the file's own invariants).
    The exact byte span is recorded (start/end line, sha256).
  - The boot corpus is DERIVED, never hardcoded: the system_vectors
    bitmap membership is parsed from the FROZEN arch/x86/kernel/idt.c
    def_idts/apic_idts tables (vector.c:774-782
    lapic_assign_system_vectors iterates exactly that bitmap —
    traps.c:84 DECLARE_BITMAP, the only setters are the
    idt_setup_from_table(sys=true) calls, idt.c:237/:299), with the
    reference .config resolving every #ifdef gate; the vector
    numbers resolve through asm/traps.h + asm/irq_vectors.h defines.
  - Every artifact (span, config pins, vector table, sha256) is
    recorded in provenance.json.

Boot corpus (the call sequence per the frozen call graph, design note
docs/design/interrupt-subsystem-notes.md §F.7b):
  arch_early_irq_init → lapic_assign_system_vectors (irqinit.c:107):
    assign_system(every system_vectors bit, replace=0)   vector.c:776-777
    assign_system(ISA_IRQ_VECTOR(2), 0)  [cascade, nr_legacy>1] :782
    irq_matrix_online()                                   :785
    assign(ISA_IRQ_VECTOR(i)) for i < 16, i != 2          :788-796
  setup_IO_APIC_irqs pin mappings (15 ioapic-domain ISA mappings —
    pin 2/cascade returns -EINVAL, io_apic.c:977-978): one
    irq_matrix_reserve each (x86_vector_alloc_irqs :621-668 leg).
  (vector_configure_legacy — the 0x30 direct cfg assignment — needs
   NO matrix op; the pre-assign above already secured the bits.)
"""
import argparse
import hashlib
import json
import os
import re
import sys


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def parse_ref_config(path):
    """Parse the reference .config into {CONFIG_X: 0/1} (y/m -> 1)."""
    vals = {}
    for line in read(path).splitlines():
        line = line.strip()
        m = re.match(r"(CONFIG_[A-Z0-9_]+)=([ym]|\"?.*\"?|0|1)", line)
        if m:
            vals[m.group(1)] = 1 if m.group(2) in ("y", "m") else 0
        elif line.startswith("# CONFIG_") and " is not set" in line:
            vals[line.split()[1]] = 0
    return vals


def cut_matrix(ref):
    src = read(os.path.join(ref, "kernel/irq/matrix.c")).splitlines(keepends=True)
    # The seq_file debug_show lives inside a trailing
    # `#ifdef CONFIG_GENERIC_IRQ_DEBUGFS` block (v7.3.9:486-519):
    # cut the WHOLE block (the harness has no irq debugfs) — the
    # #ifdef line must sit within 10 lines of the function anchor
    # (loud failure on drift).
    dbg_line = None
    cut_line = None
    for i, ln in enumerate(src, 1):
        if ln.startswith("#ifdef CONFIG_GENERIC_IRQ_DEBUGFS"):
            cut_line = i
        if ln.startswith("void irq_matrix_debug_show("):
            dbg_line = i
            break
    assert dbg_line is not None, "irq_matrix_debug_show anchor not found"
    assert cut_line is not None and dbg_line - cut_line <= 10, \
        "unexpected GENERIC_IRQ_DEBUGFS block position"
    out, removed = [], []
    for i, ln in enumerate(src, 1):
        if i >= cut_line:
            break
        if ln.lstrip().startswith("#include") or "CREATE_TRACE_POINTS" in ln:
            removed.append((i, ln.rstrip("\n")))
            continue
        out.append(ln)
    # the debug_show function must be the PROC_FS-block TAIL (v7.3.9:
    # its body ends the file); verify only comments/preproc remain
    tail = "".join(src[dbg_line - 1:])
    depth = 0
    end = None
    started = False
    for k, ch in enumerate(tail):
        if ch == "{":
            depth += 1
            started = True
        elif ch == "}":
            depth -= 1
            if started and depth == 0:
                end = k
                break
    assert end is not None
    rest = tail[end + 1:]
    assert all((not l.strip()) or l.strip().startswith(("*", "/*", "*/", "#"))
               for l in rest.splitlines()), "code after debug_show"
    return "".join(out), removed, dbg_line, len(src)


VECTOR_DEFS = {}


def load_vector_defs(ref):
    for p in ("arch/x86/include/asm/irq_vectors.h",
              "arch/x86/include/asm/trapnr.h"):
        for name, val in re.findall(
                r"#define\s+((?:X86_TRAP_[A-Z0-9_]+|[A-Z0-9_]+_VECTOR))\s+"
                r"(0x[0-9a-fA-F]+|\d+|[A-Z][A-Z0-9_]*)",
                read(os.path.join(ref, p))):
            if re.fullmatch(r"(0x[0-9a-fA-F]+|\d+)", val):
                VECTOR_DEFS[name] = int(val, 0)
            else:  # symbolic alias — keep the FIRST definition (the
                   # CONFIG_X86_LOCAL_APIC branch, which the pin
                   # asserts; the #else twin is dead on this config)
                alias = VECTOR_DEFS.setdefault("@alias", {})
                alias.setdefault(name, val)
    aliases = VECTOR_DEFS.pop("@alias", {})
    for name, target in aliases.items():
        seen = set()
        while target in aliases:
            assert target not in seen, "alias cycle"
            seen.add(target)
            target = aliases[target]
        VECTOR_DEFS[name] = VECTOR_DEFS[target]
    # ISA_IRQ_VECTOR(irq) = ((FIRST_EXTERNAL_VECTOR + 16) & ~15) + irq
    assert VECTOR_DEFS["FIRST_EXTERNAL_VECTOR"] == 0x20
    # The LOCAL_APIC branch of FIRST_SYSTEM_VECTOR (pinned by the
    # CONFIG_X86_LOCAL_APIC assertion above).
    assert VECTOR_DEFS["FIRST_SYSTEM_VECTOR"] == VECTOR_DEFS[
        "POSTED_MSI_NOTIFICATION_VECTOR"], "FIRST_SYSTEM_VECTOR drift"
    ISA_BASE = (VECTOR_DEFS["FIRST_EXTERNAL_VECTOR"] + 16) & ~15
    return ISA_BASE


def parse_idt_tables(ref, cfg):
    """Parse def_idts/apic_idts from the FROZEN idt.c honoring the
    reference-config #ifdef gates. Returns the ordered vector lists."""
    src = read(os.path.join(ref, "arch/x86/kernel/idt.c"))

    def table(name):
        i = src.index(f"{name}[]")
        i = src.index("{", i)
        j = src.index("};", i)
        return src[i:j]

    def vectors(tbl):
        frames = []  # (outer_active, this_branch_active, any_taken_before)
        cond = True
        vecs = []

        def gate(expr):
            expr = expr.strip()
            m = re.fullmatch(r"(?:defined\((\w+)\)|IS_ENABLED\((\w+)\))",
                             expr)
            if m:
                key = m.group(1) or m.group(2)
            else:
                assert re.fullmatch(r"\w+", expr), f"gate {expr!r}"
                key = expr
            return cfg.get(key, 0) == 1

        for ln in tbl.splitlines():
            # Normalize "# if ..." (the kernel style permits the
            # space; idt.c uses `# if IS_ENABLED(CONFIG_KVM)`).
            ln = re.sub(r"^#\s+", "#", ln.strip())
            m = re.match(r"#ifdef\s+(\w+)(.*)$", ln) or \
                re.match(r"#ifndef\s+(\w+)(.*)$", ln)
            if m:
                neg = ln.startswith("#ifndef")
                v = gate(m.group(1))
                v = (not v) if neg else v
                v = cond and v
                frames.append((cond, v, v))
                cond = v
                continue
            m = re.match(r"#if\s+(.+)$", ln)
            if m:
                v = cond and gate(m.group(1).strip())
                frames.append((cond, v, v))
                cond = v
                continue
            m = re.match(r"#elif\s+(.+)$", ln)
            if m:
                outer, _prev, anyt = frames.pop()
                v = outer and (not anyt) and gate(m.group(1).strip())
                frames.append((outer, v, anyt or v))
                cond = v
                continue
            if ln.startswith("#else"):
                outer, _prev, anyt = frames.pop()
                v = outer and not anyt
                frames.append((outer, v, anyt or v))
                cond = v
                continue
            if ln.startswith("#endif"):
                outer, _v, _any = frames.pop()
                cond = outer
                continue
            if not cond:
                continue
            m = re.match(r"[A-Z]+\(\s*([A-Za-z0-9_]+)\s*,", ln)
            if m:
                vecs.append(VECTOR_DEFS[m.group(1)])
        assert not frames, "unbalanced preprocessor in idt table"
        return vecs

    vectors_list = vectors(table("def_idts"))
    # ia32_idt installs under idt_setup_from_table(sys=true) when
    # ia32_enabled() (cpu feature — TRUE on the frozen VM family's
    # qemu64 class); gated here on CONFIG_IA32_EMULATION (recorded).
    if cfg.get("CONFIG_IA32_EMULATION") == 1:
        vectors_list += vectors(table("ia32_idt"))
    return vectors_list, vectors(table("apic_idts"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument(
        "--config",
        default="/home/jeremy/ferrinux-ref/builds/"
                "defconfig-20261217T021654Z/.config")
    args = ap.parse_args()

    cfg = parse_ref_config(args.config)
    # Config pins the corpus depends on (loud failure on drift).
    for c in ("CONFIG_X86_LOCAL_APIC", "CONFIG_X86_IO_APIC", "CONFIG_SMP",
              "CONFIG_IRQ_WORK", "CONFIG_X86_64"):
        if cfg.get(c) != 1:
            sys.exit(f"FATAL: {c} not enabled in the reference config")

    os.makedirs(args.out, exist_ok=True)
    matrix_src, removed, dbg_line, nlines = cut_matrix(args.ref)
    mpath = os.path.join(args.out, "matrix_frozen.c")
    with open(mpath, "w") as f:
        f.write(matrix_src)

    isa_base = load_vector_defs(args.ref)
    defv, apicv = parse_idt_tables(args.ref, cfg)
    sysvecs = sorted(set(defv + apicv))

    # Boot-replay corpus (chronological matrix ops before ..TIMER).
    boot = []
    boot.append("# --- frozen VM family: q35 smp=4 (machine pin, "
                "tools/qemu/run_kernel.sh defaults) ---")
    boot.append("cpus 4")
    boot.append("# --- boot replay: lapic_assign_system_vectors "
                "(vector.c:774-799, irqinit.c:107) ---")
    boot.append(f"alloc_matrix {256} {0x20} {VECTOR_DEFS['FIRST_SYSTEM_VECTOR']}")
    for v in sysvecs:
        boot.append(f"assign_system {v} replace=0")
    CASCADE = 2  # PIC_CASCADE_IR
    boot.append(f"assign_system {isa_base + CASCADE} replace=0")
    boot.append("online")
    NR_LEGACY = 16
    for i in range(NR_LEGACY):
        if i != CASCADE:
            boot.append(f"assign {isa_base + i}")
    # F.7b-live-2: the REAL setup_IO_APIC_irqs -> init_IO_APIC_traps
    # chain — DERIVED FROM A LIVE EXPERIMENT on the instrumented
    # reference kernel (FEXPR boot log:
    # docs/evidence/f7b-live2-era2-experiment-20261219/), superseding
    # the pre-experiment "5 MP_INT entries" model. Experiment-proven
    # platform facts (reference q35 VM, this harness, SeaBIOS MPSpec
    # MP table):
    #  (a) mp_irqs[] holds SIXTEEN mp_INT entries: idx0 = isa0->gsi2
    #      (srcbus-override), identity isa1..isa15 -> same-numbered
    #      pins (SeaBIOS order: 0,5,9,10,11,1,3,4,6,7,8,12,13,14,15);
    #      find_irq_entry(pin2) returns the isa0 entry first, so the
    #      cascade is never allocated (trap snapshot: irq2 chip=XT-PIC
    #      cfg=NULL).
    #  (b) virq0 is ALREADY ACTIVATED at setup_IO_APIC time
    #      (setup_default_timer_irq precedes — FEXPR "vconf virq=0
    #      vec=30 act=1"): vector_configure_legacy's PINNED leg
    #      (vector.c:520-546) keeps 0x30 — NO matrix op.
    #  (c) the fourteen identity pins take the realloc leg (act=0):
    #      apicd->vector is preset to ISA_IRQ_VECTOR(virq) at :526, so
    #      the ELSE leg's clear_irq_vector -> apic_free_vector ->
    #      irq_matrix_free(cpu0, 0x30+virq) FREES the pre-assigned
    #      legacy bit (14 x FEXPR "mfree bit=3x"), then
    #      assign_irq_vector_policy (vector.c:314-325) ->
    #      reserve_irq_vector -> irq_matrix_reserve (:217-236) (14 x
    #      FEXPR "mresv"). vector_assign_managed_shutdown ->
    #      chip_data_update (vector.c:188, :135) then marks
    #      hw_irq_cfg.vector = MANAGED_IRQ_SHUTDOWN_VECTOR = 0xEF
    #      (irq_vectors.h:93) with ZERO matrix ops.
    #  (d) init_IO_APIC_traps (io_apic.c:1880-1899) is a NO-OP: every
    #      legacy cfg reads cfg->vector == 0xEF (!= 0), irq0 has 0x30,
    #      irq2 has no cfg — FEXPR shows zero TRAPFIRE / make_8259A /
    #      lapic_assign_legacy_vector, and post_traps == post_sioai
    #      byte-identical. (The make_8259A_irq ->
    #      lapic_assign_legacy_vector(replace=1) leg my pre-experiment
    #      model included WOULD BUG_ON in matrix_frozen.c:189 — the
    #      0xEF gate is what prevents it.)
    # Fold at this dump point (== state at the golden "..TIMER" print,
    # post_traps line): total_allocated=1 cpu0.allocated=1
    # cpu0.available=200 global_reserved=14 systembits_inalloc=2
    # amap[0]=0x0001000000000000.
    boot.append("# --- setup_IO_APIC_irqs: 14 identity pins free+reserve;"
                " pin2/isa0 pinned 0x30 (0 ops); init_IO_APIC_traps no-op"
                " (FEXPR experiment) ---")
    PINNED_VIRQ0 = isa_base  # activated pin leg: no matrix ops
    assert PINNED_VIRQ0 == 0x30
    IDENTITY_PINS = [1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
    assert len(IDENTITY_PINS) == 14
    for irq in IDENTITY_PINS:
        boot.append(f"free {isa_base + irq} 0")
        boot.append("reserve")
    boot.append("dump")
    with open(os.path.join(args.out, "boot_scenarios.txt"), "w") as f:
        f.write("\n".join(boot) + "\n")

    prov = {
        "ref_tree": args.ref,
        "matrix": {
            "source": "kernel/irq/matrix.c",
            "total_lines": nlines,
            "removed_includes_and_tracepoints": removed,
            "debug_show_from_line": dbg_line,
            "frozen_sha256": sha256(matrix_src.encode()),
        },
        "config_used": args.config,
        "config_pins": {c: cfg.get(c) for c in
                        ("CONFIG_X86_LOCAL_APIC", "CONFIG_X86_IO_APIC",
                         "CONFIG_SMP", "CONFIG_IRQ_WORK", "CONFIG_KVM",
                         "CONFIG_X86_THERMAL_VECTOR",
                         "CONFIG_X86_MCE_THRESHOLD", "CONFIG_X86_MCE_AMD",
                         "CONFIG_GUEST_PERF_EVENTS",
                         "CONFIG_X86_POSTED_MSI", "CONFIG_X86_64")},
        "vector_table_source": ["arch/x86/kernel/idt.c",
                                "arch/x86/include/asm/irq_vectors.h",
                                "arch/x86/include/asm/trapnr.h"],
        "system_vectors_derived": [f"0x{x:02x}" for x in sysvecs],
        "isa_vector_base": f"0x{isa_base:02x}",
        "boot_scenarios_sha256": sha256("\n".join(boot).encode()),
    }
    with open(os.path.join(args.out, "provenance.json"), "w") as f:
        json.dump(prov, f, indent=2)
    print(f"matrix_frozen.c: {len(matrix_src.splitlines())} lines "
          f"(of {nlines}; removed {len(removed)} include/trace lines + "
          f"debug_show tail from line {dbg_line})")
    print(f"system_vectors ({len(sysvecs)}): "
          + " ".join(f"0x{v:02x}" for v in sysvecs))
    print("provenance.json + boot_scenarios.txt written")


if __name__ == "__main__":
    main()
