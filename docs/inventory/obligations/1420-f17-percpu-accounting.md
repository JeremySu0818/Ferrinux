  - **F.17a LANDED 2026-12-20** (matrix f17aa **pass=20 fail=0**,
    8/8 first-try; evidence `docs/evidence/f17a-setup-percpu/`;
    design `docs/design/f17a-setup-percpu.md`): the M-B.28 pinned
    `setup_percpu:` announce RETIRED — the print now consumes live
    state (F16D3_STATE.nr_cpu_ids with the f17a-cpuid never-ran
    gate; cpumask.h:79 alias; F17A_NODE_POSSIBLE →
    f17a_setup_nr_node_ids hooked at free_area_init's mm_init.c:1826
    position), announce-before-alloc C order restored;
    check_cmdline_logbuf [3] anchor re-earned unweakened.
  - Follow-on pinned (OPEN, F.17): the M-B.27 flag-gated `Kernel
    command line:`/printk-logbuf announces must be MIGRATED to
    functional producers (producers pinned: NR_CPUS=64 config constant,
    `nr_cpumask_bits` ≡ `nr_cpu_ids` (cpumask.h:79, no
    CPUMASK_OFFSTACK), nr_node_ids via setup_nr_node_ids
    (mm_init.c:1710-1715), nr_cpu_ids = this unit) and `percpu:
    Embedded` re-earned from a real pcpu_embed_first_chunk
    (setup_percpu.c:117, percpu.c:3116: pages/cpu =
    PFN_DOWN(static+reserved+dyn), inputs PERCPU_MODULE_RESERVE+
    PERCPU_DYNAMIC_RESERVE-PERCPU_FIRST_CHUNK_RESERVE dyn_size +
    PMD_SIZE atom_size + the reference vmlinux .data..percpu layout
    for static_size) without weakening the anchor-based checker
    contracts. NODE_DATA stays with its dependency era.
  - **F.17b LANDED 2026-12-20** (matrix f17ba **pass=20 fail=0**;
    evidence `docs/evidence/f17b-degate-mb5c/`; design
    `docs/design/f17b-degate-mb5c.md`): the
    `mb5c_memory_accounting` entry
    `if !cmdline_has("ferrinux.meminfo") { return; }` gate is
    DELETED — the entire setup_arch-mid→start_kernel model chain is
    now UNCONDITIONAL (plain boots full-model: reg4096 normalized
    lines 22 → 299 = exact flag-boot parity; the normalized
    reg-vs-flag diff is precisely the cmdline-token echo pair + one
    live TSC value; ~277 golden-unconditional lines emitted on every
    boot; the flag token's remaining role is the echoed identity of
    the checker-facing flag boots). The 2026-12-20 audit
    (NO project-only output inside the region — pure behavior
    suppression) proved the deletion safe. Harness: compare_boot.py
    record-order check aligned to its DOCUMENTED protocol-subset
    contract (kind sequences truncated at each side's last mem/gap
    record; the pre-F.17b all-records form silently demanded the
    replacement emit NOTHING after e820; global cmdline/header
    uniqueness + full e820 byte-compare preserved; self-test ALL
    OK). Post-de-gate golden-gap audit (109 missing lines,
    evidence `f17b-missing.txt`) is the tail roadmap: first missing
    in golden stream order = L144 Performance Events (F.18a, design
    `docs/design/f18a-perf-events.md` complete), then L145 signal
    sigframe (F.18b), calibrate-delay trio + Total-of-4 bogomips
    (gated on genuine AP bring-up), mtrr-inconsistent cluster
    (SMP-entangled), SWIOTLB/loop/XFRM/INET6 initcall eras, the
    L368-374 tail cluster, Freeing-initmem (own-ELF honest values),
    Run /init.
