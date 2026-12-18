# M-B.26 evidence — the pid/security/vfs window (2026-12-18)

The golden window **L131-L137** (defconfig; L136-L142 at m4096; the
seven lines byte-identical across all four goldens): `pid_idr_init`
(kernel/pid.c:823-831, init/main.c:1173) + `selinux_init`
(security/selinux/hooks.c:7964-7968 via security_init init/main.c:1182)
+ `dquot_cache_init` (fs/quota/dquot.c:2946-2977 via vfs_caches_init
fs/dcache.c:3569) + the `mnt_init` Mount-/Mountpoint-cache
`alloc_large_system_hash` pair (fs/namespace.c:6512-6519 — the mb14
sizing model, scale 19, the static `nr_kernel_pages/nr_all_pages`
threaded from the mb14 computation) + the `init_mount_tree` nullfs
announce (namespace.c:6471). Emitted by
`mb26_pid_security_vfs_window` (flag-gated, after the M-B.25 console
pair, before the SRCU pair — golden order = real start_kernel order).
Per-site derivations + config pins + boundaries B-26-1..4:
`docs/design/boot-mid-window-slice.md` §7.

The window checker `check_rcu_window.py` grew to the anchor-assembled
**23-line** modeled sequence (mid-12 + console pair + the 7 window
lines + the SRCU pair; anchor ORDER enforced strictly increasing) —
validated against all four goldens with synthetic reconstructions
before the boot gate.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 16/16 checks** (image sha256
`8d27deb6d2e5e63c482695699d038343904f24947e0d08bd5e690c097964e4d2`,
record `build-record-mb26.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb26-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb26-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 (cmp-flag-*-meminfo.txt) |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 (cmp-flag-*-zonemap.txt) |
| 13-16 | same | check_rcu_window.py (23-line sequence) | DIFF-PASS ×4 (cmp-flag-*-rcu_window.txt) |

The memory-scaled Mount-cache figures all derived correctly
(512@256 / 1024@512 / 4096@2048 / 8192@4096, orders 0/1/3/4 — golden
bytes). Gates: workspace 73 suites green, kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean.
