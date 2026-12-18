# M-B.43-F — the net-hashes window (golden L265-L272)

Date: 2026-12-18. Unit: `mb43f_net_hashes_window`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §24. Classification: **PARTIAL
MODEL** (six allocation lines + the configured line = FUNCTIONAL
sizing model over the LIVE mb14 nr_kernel_pages snapshot; the
PF_UNIX line = ANNOUNCEMENT MODEL; the socket layer remains a
binding obligation in docs/inventory/07-implementation-classification.md).

## What the window is

The 8-line cluster after the PF_INET line — **the first
memory-size-variable window**: the four goldens DIFFER (IP idents
4096/8192/32768/65536 across m256/m512/m2048/m4096), so every
replacement boot is compared against its OWN golden:

```
IP idents hash table entries: ...                     ip_rt_init (route.c:3776-3786, inet_init's ip_init leg)
tcp_listen_portaddr_hash hash table entries: ...      inet_hashinfo2_init (inet_hashtables.c:1301-1310, tcp_init)
Table-perturb hash table entries: 65536 (fixed)       inet_hashtables.c:1313-1319 (1 << CONFIG_INET_TABLE_PERTURB_ORDER)
TCP established hash table entries: ...               tcp.c:5362-5370
TCP bind hash table entries: ...                      tcp.c:5377-5385 (caller numentries = ehash_mask+1)
TCP: Hash tables configured (established N bind N)    tcp.c:5414
UDP hash table entries: ...                           udp_table_init (udp.c:3705-3720)
NET: Registered PF_UNIX/PF_LOCAL protocol family      af_unix.c:3983 → sock_register → socket.c:3352 (ANNOUNCEMENT)
```

All six hash lines come from the one printer
`alloc_large_system_hash` (mm_init.c:2307-2407 — print :2396-2398).
The payload model (`mb43f_hash_sizing`/`mb43f_hash_common`) replays
the auto-sizing (megabyte round-up :2325-2331, adapt-scale gated on
high_limit==0 :2333-2341, per-2^scale-bytes :2344-2347, the
one-PAGE floor :2349-2350), the caller-numentries legs (bind,
Table-perturb — auto-sizing skipped at :2325), the clamps
:2352-2364, ilog2/size :2366-2371 and the linear-branch gate
(get_order ≤ 10, hashdist false — single node). The sizing input is
the mm_init.c:260-261 snapshot already pinned by the mb14 window and
the mb26 Mount-cache lines.

Legs proven by the goldens themselves: the m256 listen line (128 →
PAGE-floor 256 = 4096/16) and the m256 UDP line (128 → low_limit
clamp 256) — both out-of-default paths reproduced exactly.

## Artifacts in this directory

- `build-record-mb43f.json` — image `00ab50da448bc849000535ae9bceedd4ad21a7ec4c8f32fbc9d2a74c842e7e1b` (final, post clippy-cleanup rebuild; + setup/stub/gz shas, sizes, toolchain).
- `logs/` — the eight boot logs (reg-{256,512,2048,4096}, flag-{...}).
- `cmp-reg-*.txt` (4) + `cmp-flag-*-check_*.txt` (16) — the 20-check matrix reports (matrix `mb43f-b`, **20/20**).
- `window-diff.txt` — golden-vs-replacement per-config (each boot vs its OWN golden), timestamps stripped: **BYTE-EXACT ×4**.
- `recheck-flag-*-check_rcu_window-with13.txt` (4) — check_rcu_window.py re-run after NEW section [13]: rc=0 ×4, "[13] all 8 net-hashes-window messages byte-identical" ×4, [1]-[12] unaffected.

## Verification summary

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py [1]-[12] | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |
| + | same (re-run, own golden ×4) | **check_rcu_window.py [13] (NEW, 8-line net-hashes window)** | byte-identical ×4 |
| + | flag-2048 | window byte-diff vs golden L265-L272 | BYTE-EXACT (first boot) |

Gates: kernel workspace `cargo test` green (74 suites, 544 pass,
0 FAILED); kernel clippy 8-warning baseline (mb43f added ZERO new
lints).

## Sentinels

B-43-1 (see §24): cmdline tokens `thash_entries=` / `uhash_entries=`
/ `hashdist=`; any table reaching the vmalloc branch (get_order >
MAX_PAGE_ORDER); non-power-of-two bucketsize shapes — every
out-of-model input panics (FERRINUX-PANIC-MODEL) instead of
diverging silently.
