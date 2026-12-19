# F.12a — the inet_init/af_unix_init boot window FUNCTIONAL (golden L264-L272)

Design + scope decision, 2026-12-20. Replaces the M-B.43-F
`sizing math (correct but log-serving)` announcement window
(inventory 08 row M-B.43-F; the functional-first mandate).

## 1. Golden window (reference-defconfig L264-L272)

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

Every line must originate from a REAL producer inside the new crate:
the six table lines from the crate's `alloc_large_system_hash`
`pr_info` (:2402 site) AFTER a real buddy allocation + zero/init;
"Hash tables configured" from the LIVE `tcp_hashinfo` fields
(`ehash_mask + 1`, `bhash_size`); the two PF lines from the crate's
`sock_register` after a REAL `net_families[]` slot fill.

## 2. Call order (pinned, the only legs with golden edges)

`inet_init` (net/ipv4/af_inet.c, the golden's 0.805s run):
`raw_hashinfo_init` → `proto_register` ×4 (tcp/udp/raw/ping —
slot state, silent) → `sock_register(&inet_family_ops)` (PF_INET
PRINT) → `ip_static_sysctl_init` (sysctl absent) →
`inet_add_protocol` ×ICMP/UDP/TCP/IGMP (inet_protos slots, silent)
→ `inetsw` INIT_LIST_HEAD ×SOCK_MAX + `inet_register_protosw` ×
INETSW_ARRAY_LEN=4 (real ordered list inserts, silent) →
`arp_init` (recorded: its own small allocs, silent) → `ip_init`
(ip_output.c:1706) → `ip_rt_init` (route.c:3772: **IP idents**
alloc bucketsize sizeof(atomic_t)+sizeof(u32)=8 scale 16
HASH_ZERO low 2048 high 256K; `get_random_bytes` seed on the
idents half — UNOBSERVABLE values, recorded; ip_tstamps = second
half pointer arithmetic; per-cpu rt_uncached list/lock init;
KMEM_CACHE(rtable) + dst_entries + ip_rt_acct = RECORDED slab/
percpu absences, silent) → `init_ipv4_mibs` (recorded percpu) →
`tcp_init` (tcp.c:5330+: `inet_hashinfo2_init(&tcp_hashinfo,
"tcp_listen_portaddr_hash", 0, 21, 0, 64K)` (**PRINTS 2 lines**:
the lhash2 alloc + `Table-perturb` fixed 1<<16 numentries; then
the REAL init loop `spin_lock_init` +
`INIT_HLIST_NULLS_HEAD(&lhash2[i].nulls_head, i +
LISTENING_NULLS_BASE)`) → `kmem_cache_create` tcp_bind_bucket +
tcp_bind2_bucket (RECORDED slab absences, silent on golden) →
**TCP established** alloc (bucketsize 8, scale 17, high 512K,
auto) → ehash init loop `INIT_HLIST_NULLS_HEAD(chain, i)` →
`inet_ehash_locks_alloc` (inet_hashtables.c:1321: nblocks =
max(max(2*64/4,1)*4, 1*4096/4) pow2-rounded, min ehash_mask+1 =
1024 on the 4-cpu fixture; single node ⇒ `kvmalloc_array` = the
LIVE slub kmalloc (silent); spin_lock_init ×nblocks;
`ehash_locks_mask = nblocks-1`) → **TCP bind** alloc (bucketsize
2*sizeof(inet_bind_hashbucket)=32, CALLER numentries =
ehash_mask+1, `_hash_shift` out → bhash_size = 1<<shift,
bhash2 = bhash + size, the paired init loops) → `pernet=false`,
`sysctl_tcp_max_orphans = (ehash_mask+1)/2` → `tcp_init_mem` +
wmem/rmem sysctl fills (state) → **`pr_info("TCP: Hash tables
configured (established %u bind %u)")` from the LIVE fields** →
tcp_v4_init/tcp_metrics/tcp_register_congestion_control (recorded
silent legs) → `udp_init` → `udp_table_init(&udp_table, "UDP")`
(udp.c:3705: slot_size = sizeof(udp_hslot)+sizeof(udp_hslot_main)
+udp_hash4_slot_size() = 64, scale 21, low 256 high 65536 —
PRINTS; then the hash/hash2 init loops + `udp_table_hash4_init`)
→ raw_init/ping_init/icmp_init (silent state/recorded).

`af_unix_init` (net/unix/af_unix.c, same initcall level, after
inet_init — golden order): bsd_socket_locks/buckets init loops
(real, static arrays) → `proto_register` ×2 (slot state) →
`sock_register(&unix_family_ops)` (**PF_UNIX PRINT**) →
`register_pernet_subsys(&unix_net_ops)` (pernet list add real;
the ops->init sysctl legs RECORDED absent) → unix_bpf_build_proto
(recorded).

## 3. The allocation core (`alloc_large_system_hash`, mm/mm_init.c:2307)

The mb43f sizing math MOVES INTO THE CRATE as the real function:
the auto-numentries legs (round_up to MB, ADAPT_SCALE when
high_limit==0, the scale shift, the <PAGE_SIZE floor),
roundup_pow_of_two, the 1/16-total-memory default max, the
0x80000000 cap, low/high clamps, ilog2. Then the REAL allocation
through the payload's live buddy:

- `virt=false` gate (HASH_EARLY never on this corpus;
  `get_order(size) > MAX_PAGE_ORDER || hashdist` ⇒ the
  vmalloc_huge leg is a FAIL-LOUD out-of-model seam — every
  golden table is `linear`, gated);
- `alloc_pages_exact(size, gfp|maybe __GFP_ZERO)`: the crate
  delegates via a `HashPageAlloc` seam (the payload implements it
  mirroring mm/page_alloc.c:alloc_pages_exact over
  `BuddyObjModel::get_page_from_freelist` + the exact
  order-split tail frees + the zero leg writing REAL zeros into
  the identity-mapped span);
- the `--log2qty` retry loop is real (retries = a fixture
  pressure divergence — loud gate, never silent);
- `pr_info("%s hash table entries: %ld (order: %d, %lu bytes,
  %s)")` emitted by the CRATE on success ("linear" leg only);
- `*_hash_shift`/`*_hash_mask` outputs feed the live struct
  fields — the "configured" line and every endstate gate read
  THESE, never the math.

`panic("Failed to allocate %s hash table")` ⇒ the payload's None
case is already the loud seam.

## 4. State model (real memory + model structs)

The tables live in REAL allocated spans (identity-mapped); the
crate tracks per-table model records (virt addr, log2qty, size,
order, kind) inside `NetHashState` + the upstream-shaped
`InetHashinfo`/`UdpTable`/idents fields. The init loops WRITE THE
REAL SPANS: hlist/hlist_nulls head markers per the pinned
include/linux/{list.h,list_nulls.h} macros (INIT_HLIST_NULLS
`head = (void *)(~((unsigned long)(nulls) | BIT(31)))`-form —
exact values re-derived from the headers during implementation
and pinned by host cells), spinlock words zeroed (qspinlock
unlocked = 0). Endstate gates SAMPLE the live spans (first/mid/
last markers) + assert the full buddy conservation delta
(Σ-listed decreased by exactly the six tables' orders) and that
no other window's counts moved.

## 5. Seams the crate declares, payload implements

- `HashPageAlloc::alloc_pages_exact(size, zero) -> Option<u64>`
  (live buddy);
- `EhashLocksAlloc::kvzalloc(nbytes) -> Option<u64>` — actually
  `kvmalloc_array` via the LIVE `slub::sheaf::kmalloc_charge`
  (non-zero, then the crate's spin_lock_init words);
- `BootLog::line(&[u8])` — `record()` (no timestamp/format
  knowledge inside the crate).

## 6. Explicit recorded absences (never fake success)

proto_register slab-cache creations (runtime socket era);
get_random seed fills (values unobservable on the golden — the
IDENTS/TABLE-PERTURB spans are REAL and zero-initialized, the
random fill itself recorded absent); percpu legs (rt_uncached,
ipv4 mibs, ip_rt_acct, tcp/udp memcp); sysctl registrations
(ip_static_sysctl_init, unix_net_init, tcp/udp sysctls);
tcp_metrics_init; congestion-control list; unix_bpf_build_proto;
register_pernet_subsys init-callback bodies; the whole socket()
RUNTIME (sock_create/inet_create/udp_sendmsg...), rhashtable
(never on this path in the pinned tree), procfs. Each is either a
silent leg whose absence cannot change the window's prints or a
fail-loud seam if the golden shape contradicts it.

## 7. Crate & mapping layout (source-aligned per AGENTS)

New workspace member `net-core` at rust/net/core (the plan's
rust/net root), modules named after the upstream files they
mirror: `socket.rs` (net/socket.c), `mm_init.rs`
(alloc_large_system_hash), `inet_hashtables.rs`, `route.rs`,
`af_inet.rs`, `tcp.rs`, `udp.rs`, `af_unix.rs`. Host cells:
`tests/f12a_net_cells.rs` (sizing-table cells re-earned from the
moved math + init-marker cells + sock_register cells) +
`tests/f12a_hash_cells.rs` (the alloc_large_system_hash switch
over an injected fake page-seam: order selection, retry loop,
line formats, shift/mask outputs, vmalloc-huge fail-loud).
Payload: `f12a_inet_init_window` replaces the mb43f announcements
at the SAME golden slot (window stays byte-exact; the synthetic
producers retire); endstate gates group (main.rs, `bad()`-style
family sentinel `panic_model_f12a_net`).

## 8. Verification

Host cells; spot boot; trio of the nine lines byte-exact vs the
golden family (window diff); buddy conservation + live-span
marker gates; clippy 0 on net-core + touched crates; fmt;
workspace 1004+N; 20-boot matrix f12a1 on the committed-tree
image; evidence docs/evidence/f12a-inet-init/; maps unit
`f12a-inet-init-window`; inventory 08 M-B.43-F row flipped +
recorded obligations appended.

## 9. Implementation notes (landed 2026-12-20 — corrections to §§4-7)

- Module names as landed: the sizing core lives in `hash.rs`
  (NOT `mm_init.rs`); both planned host-cell files merged into
  the 5-cell `tests/f12a_net_cells.rs`.
- The seam trait as landed is one trait, `BootMem`
  (`alloc_pages_exact` + `kvmalloc_array` + the span read/write
  accessors), plus `BootLog::pr_info` (one formatted line per
  record()).
- §4's `~(nulls|BIT(31))` phrasing was WRONG at design time and
  is SUPERSEDED by the pinned v7.3.9 headers: `NULLS_MARKER(v) =
  1 | (v << 1)` (list_nulls.h:28) — the ehash heads carry
  `NULLS_MARKER(i)`, lhash2 `NULLS_MARKER(i + 2^29)`, udp hash4
  `NULLS_MARKER(i)`; proven byte-exact by the host cells and the
  live-span endstate samples.
- Conservation gate as landed: `listed_after + seam-ledger +
  SlabVmstat.unreclaimable_delta/4096 == listed_before`. The
  vmstat delta measures (without ASSUMING) the slub-internal
  pages the kmalloc chain may consume (fresh slab vs barn/sheaf
  reuse is fixture-dependent); the seam ledger covers the six
  hash tables net of the (zero-run) make_alloc_exact tails.
- alloc_flags 0 for the GFP_ATOMIC buddy calls: the model's D20
  boot reduction (always-pass watermarks; GFP_ATOMIC sets no
  ALLOC_NOFRAGMENT) — the mb12-corpus-verified decode.
- The `__GFP_ZERO` leg zeroes the WHOLE 2^order span before the
  tail frees (post_alloc_hook ordering), so the tail pages
  return zeroed like C.
- **Above-4GiB identity-map discovery (4096M matrix boot)**: the
  first f12a1 run failed ONLY the flag-4096 boot — a silent halt
  right after `NET: Registered PF_INET`. Root cause: the decompressor
  stub page tables (the D10 hand-off map, CR3 never reloaded) covered
  a flat [0,4GiB) (baseline startup_32:226-235 mirror), while the
  4096M q35 fixture places RAM at 0x100000000-0x13FFFFFFF in
  ZONE_NORMAL — FIRST in the descending zonelist — so the window's
  FIRST buddy-backed writes (IP idents order 7 `__GFP_ZERO`, the
  ehash/lhash2 init loops at 4GiB sizes) touched unmapped VA ->
  fault -> halt. No earlier unit ever WROTE through a buddy-
  allocated address above 4 GiB, so the flat-4GiB assumption
  (compressed-boot design deviation #10) survived every prior
  matrix. Fix: stub maps flat 64 GiB (66 pages: PDPT 64 entries, PD
  32768 entries stepping 0x200000 with 64-bit adc carry at the 4GiB
  wrap); `decomp_image_end` propagates INIT_SIZE automatically; the
  g3 span gate's `base < 4GiB` pin became `base+size <= 64GiB` (the
  honest mapped-range invariant). Recorded in
  `docs/design/x86-compressed-boot.md` deviation #10 (SUPERSEDED).
  Re-run sizes at 4096M (all nine lines byte-exact vs the REAL
  reference-m4096 golden — larger tables: IP idents 65536 order 7,
  lhash2 2048 order 3, ehash 32768 order 6, bhash 32768 order 8,
  udp 2048 order 5) prove the auto-sizing on the second memory
  model, independent of the defconfig pins.
- Sentinel `panic_model_f12a_net(err)` codes: 0 cmdline tokens,
  1 HASH_EARLY, 2 vmalloc/kvmalloc-fallback shapes, 3 alloc-fail
  (C's panic/-ENOMEM sites), 4 non-pow2 bucketsize, 5 oversized
  line, 6 slub model error, 7 zeroed-kvmalloc shape, 8 nonzero
  sock_register, 9 line count, 10 span geometry, 11 derived
  shapes, 12 live markers, 13 idents zeros, 14 ehash_locks,
  15 net_families, 16 inet_protos, 17 proto_list/inetsw,
  18 af_unix counts, 19 conservation.
