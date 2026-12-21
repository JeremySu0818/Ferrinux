- **F.12 — block + net cores** (rust/block, rust/net): gendisk/elevator
  objects; socket/AF_INET/AF_UNIX; the hash-table windows re-earned
  from REAL table allocations; sunrpc/NFS objects.
  (Sub-sequenced internally as the units land.)
  - **F.12a — inet_init/af_unix_init window — LANDED 2026-12-20**
    (matrix f12a2; evidence `docs/evidence/f12a-inet-init/`; design
    `docs/design/f12a-inet-init-window.md`): golden L264-L272 is
    FUNCTIONAL. New crate `net-core` (rust/net/core): `hash.rs` =
    `alloc_large_system_hash` (mm_init.c:2307-2405 — the sizing math
    now DRIVES real allocations through the caller's page seam, the
    pr_info fires only AFTER alloc success, the halving retry loop
    real); `socket.rs` = `sock_register` + `net_families[NPROTO=46]`
    + full `pf_family_names` (socket.c:228-229/3330-3352 — the PF_*
    lines' sole producer is the slot fill); `inet_hashtables.rs` =
    `inet_hashinfo2_init` (:1291-1319 lhash2 + Table-perturb + the
    INIT_HLIST_NULLS_HEAD(i+2^29) loops) + `inet_ehash_locks_alloc`
    (:1321-1359, kvmalloc_array leg, vmalloc seam); `route.rs` =
    `ip_rt_init` HASH_ZERO idents alloc + tstamps split; `tcp.rs` =
    the tcp_init hash core (:5340-5414 — ehash alloc + NULLS init
    loop, ehash_locks, bhash caller-numentries + shift-out +
    bhash2=bhash+size, paired init loops, pernet=false,
    sysctl_tcp_max_orphans=ehash_cnt/2, the "Hash tables configured"
    line FROM THE LIVE FIELDS); `udp.rs` = `udp_table_init` +
    `udp_table_hash4_init` (the 64B-slot three-array contiguous
    split per udp.h:57-82/159-169); `af_inet.rs` = the `inet_init`
    leg ORDER (proto_register ×4 list legs, sock_register,
    `inet_protos[256]` slot fills, inetsw SOCK_MAX lists +
    head-inserts, ip_init/tcp_init/udp_init calls) + the
    registry/list state machines; `af_unix.rs` = `af_unix_init`
    (bucket/lock init counts, proto_register ×2, PF_UNIX). Payload
    seams: `F12aBootMem` = alloc_pages_exact over the LIVE buddy
    (get_page_from_freelist + post_alloc_hook zeroing +
    make_alloc_exact order-0 tail frees) and kvmalloc_array over
    the LIVE SLUB (`kmalloc_charge`); `F12aBootLog` = record() per
    pr_info line; `F12A_NET` static carries the live window state.
    M-B.42-F's PF_INET announcement and the M-B.43-F
    compute-only window + `mb43f_hash_sizing/common/line` are
    RETIRED (the nine lines re-earned from the functional path);
    sentinel B-12-1 (`panic_model_f12a_net`, codes 0-19). Endstate
    gates: nine-line count, derived table shapes, page-alignment +
    span non-overlap, live-span marker sampling (ehash
    NULLS_MARKER(i), lhash2 i+2^29, bhash/bhash2/udp inited zeros,
    HASH_ZERO idents ends), ehash_locks geometry (min(1024, ehash)),
    net_families/inet_protos slot-exact + census, proto_list HEAD
    order, inetsw lists, tcp state, buddy conservation (ledger +
    SlabVmstat unreclaimable delta) + pcp structure. 5 host cells
    (`f12a_net_cells.rs`: golden-nine byte-exact, init-loop span
    writes over a poisoned fake, registry/list orders, the alloc
    branch legs incl. the halving-retry descent + adapt-scale +
    one-page floor, HASH_ZERO flag select). RECORDED (never falsely
    reported): the proto/request_sock/tw SLAB creations
    (sock.c:4277-4301), the get_random_bytes seed fills (IP idents
    seed, Table-perturb values, ehash secret — unobservable), ALL
    percpu legs (rt_uncached, ip_rt_acct, ipv4 mibs, tcp/udp
    memcp), all sysctl registrations, tcp_metrics_init,
    tcp_register_congestion_control, register_pernet_subsys bodies,
    af_unix bsd_array .bss state (loop-count model — C statics
    need no span), the HASH_EARLY memblock leg and the
    vmalloc_huge/kvmalloc-fallback legs (fail-loud sentinels), and
    the ENTIRE socket() runtime (sock_create/inet_create/
    unix_create, send/recv, /proc/net/*) — the net_families slots
    carry ops IDENTITY tags only, not callable fptrs (fail-loud
    boundary for consumers).
    BOOT-STUB DISCOVERY (matrix f12a1 flag-4096 hang → FIX): the
    decompressor stub identity map covered flat [0,4GiB) (baseline
    startup_32 mirror) and stays loaded all boot (D10) — the 4096M
    fixture's ZONE_NORMAL RAM at 4-5GiB is allocated FIRST and the
    window's span writes faulted (first unit ever to WRITE through a
    buddy address above 4GiB). Stub now maps flat 64GiB (66 pages,
    64-bit PD stepping, adc carry at the wrap; INIT_SIZE propagates
    via decomp_image_end); g3 span pin became the mapped-range
    invariant. Nine lines byte-exact vs the REAL reference-m4096
    golden at 4096M (auto-sized larger tables) — the fix is
    re-verified from the functional path.
