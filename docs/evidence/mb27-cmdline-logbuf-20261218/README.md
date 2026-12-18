# M-B.27 evidence — cmdline echo + printk log-buffer window (2026-12-18)

The golden lines **L95-L96** (byte-identical across all four goldens):
`print_kernel_cmdline(saved_command_line)` (init/main.c:904-990, call
:1036 — the runtime zeropage cmdline echoed verbatim; saved_command_line
= "" + "" + loader cmdline per setup_command_line :627-660,
CONFIG_CMDLINE_BOOL unset, CONFIG_BOOT_CONFIG unset) + the
`setup_log_buf(0)` (init/main.c:1058) default-env stats
`print_log_buf_usage_stats` (printk.c:1139-1147): data = 1<<18,
descs = data>>5 = 8192, meta = 8192 * (24 + 88) = 917504 — the struct
sizes derived from kernel/printk/printk_ringbuffer.h:18-33/:56-69 +
include/linux/dev_printk.h:24-29. Emitted by `mb27_cmdline_logbuf`
(flag-gated, after the per-cpu setup, before the mb14 window — golden
order = real init order). Derivations + boundaries B-27-1/2 + the
L93-L94 position note: `docs/design/boot-mid-window-slice.md` §8.

New checker `tools/tests/check_cmdline_logbuf.py`: [1] the cmdline echo
with the DOCUMENTED token policy (golden tokens position-exact; extra
tokens must be `ferrinux.*` — our runner's instrumentation flag);
[2] the stats line byte-identical. Checker self-test: golden vs itself
→ PASS.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`496b81983eb4c1f87cae359cbc491ef76a845d16f7940e01dd3960fdb5274e9c`,
record `build-record-mb27.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb27-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb27-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py (23-line sequence) | DIFF-PASS ×4 |
| 17-20 | same | **check_cmdline_logbuf.py (NEW)** | DIFF-PASS ×4 (cmp-flag-*-cmdline_logbuf.txt) |

Gates: workspace 73 suites green, kernel clippy at the 8-warning
baseline, x86_64-unknown-none check clean. The flag-token extra on [1]
is the documented policy, visible in every cmp file's [1] line
(`extras [b'ferrinux.meminfo']`).
