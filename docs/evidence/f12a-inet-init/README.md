# F.12a — inet_init/af_unix_init window (golden L264-L272)

Landed 2026-12-20 (matrix `f12a2`; image sha256 `6d847b4c…`
in `image-sha.txt`; spot boots `spot-defconfig-boot.log` (2048) +
`spot-m4096-boot.log` (4096, vs the real-C `reference-m4096`
golden)).

Design: `docs/design/f12a-inet-init-window.md`. Crate:
`net-core` (`rust/net/core`) — NEW.

## Scope

The nine golden lines

```
NET: Registered PF_INET protocol family
IP idents hash table entries: 32768 (order: 6, 262144 bytes, linear)
tcp_listen_portaddr_hash hash table entries: 1024 (order: 2, 16384 bytes, linear)
Table-perturb hash table entries: 65536 (order: 6, 262144 bytes, linear)
TCP established hash table entries: 16384 (order: 5, 131072 bytes, linear)
TCP bind hash table entries: 16384 (order: 7, 524288 bytes, linear)
TCP: Hash tables configured (established 16384 bind 16384)
UDP hash table entries: 1024 (order: 4, 65536 bytes, linear)
NET: Registered PF_UNIX/PF_LOCAL protocol family
```

are produced by the FUNCTIONAL `inet_init`/`af_unix_init` bodies
in the crate: `alloc_large_system_hash` DRIVES six REAL
`alloc_pages_exact` allocations over the LIVE buddy object model
(orders 6/2/6/5/7/4 — 1.0 MiB total) plus the 4 KiB `ehash_locks`
through `kvmalloc_array` → the LIVE SLUB `kmalloc_charge`; every
init loop (`INIT_HLIST_NULLS_HEAD`, `INIT_HLIST_HEAD`,
`spin_lock_init`, the udp counts, the idents HASH_ZERO) writes
the REAL spans; the PF_* lines print from the REAL
`net_families[]` slot fills; the "Hash tables configured" line
reads the LIVE `ehash_mask`/`bhash_size`.

The M-B.42-F PF_INET ANNOUNCEMENT (leg 4) and the M-B.43-F
compute-only window (`mb43f_hash_sizing`/`mb43f_hash_common`/
`mb43f_hash_line`/`mb43f_net_hashes_window`) are RETIRED; the
nine lines are re-earned byte-exact from the functional path.
`mb14_hash_sizing` (the dentry/inode windows) is a SEPARATE
producer and stays until its own functional units.

## Layout pins (v7.3.9, mutually proven by the golden arithmetic)

- `hlist_head` is the SINGLE-pointer 8-byte form: ehash bucket 8,
  bhash bucket 16 (lock@0 + 4 pad + head@8), lhash2 16, udp_hslot
  16 (head@0/count@8/lock@12), udp_hslot_main 32, slot_size 64 —
  every golden `(order, bytes)` pair divides consistently.
- `NULLS_MARKER(v) = 1|(v<<1)`; `LISTENING_NULLS_BASE = 1<<29`;
  ehash heads carry `i`, lhash2 `i + 2^29`, udp hash4 `i`.
- GFP_ATOMIC = 0x820 (`___GFP_HIGH|___GFP_KSWAPD_RECLAIM`),
  `__GFP_ZERO` = 0x100; `alloc_large_system_hash` passes
  GFP_ATOMIC unconditionally (mm_init.c:2368) — HASH_ZERO adds
  the zero bit (the IP idents site, route.c:3782).
- ehash_locks: `nblocks = max(32*4, 1024) pow2 min ehash = 1024`,
  `mask = 1023`, `kvmalloc_array(1024, 4, GFP_KERNEL)` —
  size == PAGE_SIZE ⇒ `kmalloc_gfp_adjust` identity and NO
  vmalloc fallback (slub.c:7064-7143).
- `inet_protos[256]` global slots; inetsw head-inserts (no
  permanent prefix in this window).

## Payload seams (the functional contract)

`F12aBootMem::alloc_pages_exact` = `get_order` +
`prepare_alloc_context(0x820 [|0x100])` +
`BuddyObjModel::get_page_from_freelist` (alloc_flags 0 — the D20
boot reduction, the mb12-verified decode) + the `__GFP_ZERO`
full-span zero (post_alloc_hook) + `make_alloc_exact` order-0
tail frees (`model.free_page`, zero iterations on this corpus —
all sizes pow2 pages). `kvmalloc_array` → `kmalloc_charge(GFP_
KERNEL, SLAB_ALLOC_DEFAULT, NUMA_NO_NODE)`; the returned addr is
the slab_address identity convention (page base == pfn<<12).
Span reads/writes hit the identity-mapped direct addresses.
`F12aBootLog` = one `record()` per formatted `pr_info` line
(the ts=0 slice invariant).

## End-state gates (all passed on the VM — no sentinel)

line count == 9; derived shapes (bhash=min(ehash,64K) pow2,
udp mask/log, pow2 masks, pernet false, orphans = ehash/2);
span page-alignment + non-overlap + the three pointer splits
(bhash2 mid-span, udp hash2/hash4, idents/tstamps); live marker
samples (ehash `NULLS_MARKER(i)` at {0,1,mid,last}, lhash2
`i+2^29` + lock 0, bhash/bhash2 {lock,head} 0, udp hash/hash2
zeros + hash4 nulls, HASH_ZERO idents span ends zero);
ehash_locks geometry min(1024, ehash) + zeroed lock samples;
net_families exactly {PF_UNIX, PF_INET} with the ops identity
tags; inet_protos exactly {icmp, igmp, tcp, udp} at slots
{1,2,6,17}; proto_list HEAD order
[unix_stream, unix_dgram, ping, raw, udp, tcp]; inetsw
stream=[tcp], dgram=[icmp,udp], raw=[raw], rest empty; af_unix
loop counts == 128/128; conservation: `listed_after + ledger +
SlabVmstat.unreclaimable_delta/4096 == listed_before` (the
SlabVmstat delta captures the slub-internal pages — sheaf/barn/
slab creations — without assuming their count); pcp structure
empty.

## Boot-stub identity-map fix (exposed by the first 4096M boot)

The FIRST window run on the 4096M fixture (matrix `f12a1`: 19/20)
halted silently right after `NET: Registered PF_INET`: the
decompressor stub's identity map (loaded at startup_32, CR3 never
reloaded — deviation D10) covered only the baseline's flat
[0,4GiB) (startup_32:226-235 mirror), but the 4096M q35 fixture has
ZONE_NORMAL RAM at 4-5GiB, which the descending zonelist allocates
FIRST — the window's `__GFP_ZERO` zero-fill and hash-init span
writes then faulted. No prior unit ever wrote through a
buddy-allocated address above 4GiB, so the flat-4GiB assumption
(compressed-boot design deviation #10, "slice payload never
accesses >= 4 GiB") had survived every earlier matrix. Fix: the
stub now builds a flat 64GiB identity map (66 pages: PDPT 64
entries, PD 32768 entries, 2MiB stepping with 64-bit adc carry at
the 4GiB wrap); `decomp_image_end` propagates INIT_SIZE
automatically. The payload's g3 span gate's `< 4GiB` pin became the
honest mapped-range invariant (`base+size <= 64GiB`); at 4096M the
tables legitimately land above 4GiB and the live-marker span
samples read them there. Re-earned at 4096: the nine lines match
the REAL `reference-m4096` golden (larger auto-sized tables).

## Matrix f12a2 — pass=20 fail=0 (of 20)

20 boots (4 memory models × {reg, flag} ± 4 flag-configs), all
reached-model; flag-512 needed 2 attempts (the recorded PIT-era
flake class), flag-4096 passed on the FIRST attempt (it hung on
f12a1). Result: `matrix.out` (summary line) + `attempts.txt` +
`logs/` (+ `logs/attempts/`). Checker outputs: `cmp-*.txt`
(all DIFF-PASS).
(f12a1 — image `7ac9dc54…`, pre-map-fix — is the 19/20 finding
above; its flag-4096 hang log was `flag-4096.log`.)

## Recorded absences (never falsely reported; design §6)

proto/request_sock/tw SLAB creations (sock.c:4277-4301 slab
legs); the get_random_bytes seed fills (IP idents,
Table-perturb values, the ehash secret — unobservable on the
family); ALL percpu legs (rt_uncached, ip_rt_acct, ipv4 mibs,
tcp/udp memcp); sysctl registrations; tcp_metrics_init;
tcp_register_congestion_control; the register_pernet_subsys
bodies; af_unix bsd locks/buckets as a loop-COUNT model (C
.bss arrays — no span); the HASH_EARLY memblock leg and the
vmalloc_huge / kvmalloc-fallback shapes (fail-loud sentinels);
the ENTIRE socket() runtime (the registry slots carry identity
tags, not callable fptrs — later units' fail-loud boundary).
