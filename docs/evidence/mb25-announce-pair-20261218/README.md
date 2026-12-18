# M-B.25 evidence — the announce pair window (2026-12-18)

The golden window **L116-L117 + L141-L142** (defconfig; the four lines
are byte-identical across all four goldens): the `vgacon` console
description + the `register_console` ttyS0 enabled line + the
`srcu_bootup_announce` pair (vt.c:3904-3907 + printk.c:4219 +
srcutree.c:2071/2080 at `d88db0afbbce`), emitted after the M-B.24
twelve-line mid-window and before the `Memory:` line inside the
`ferrinux.meminfo` gate by `mb25_console_srcu_announce` (payload).
Per-site derivations + the config pinning:
`docs/design/boot-mid-window-slice.md` §6.

**screen_info provenance (the blocker this unit resolved):** the golden
"Console: colour VGA+ 80x25" inputs are NOT loader-filled — the
baseline fills them in its own real-mode `set_video()`
(main.c:174-175 → `store_mode_params()` ×2 + `vga_probe()` +
`vga_set_basic_mode()`; video.c / video-vga.c). The landing mirrors
that path in the E-001 setup.S asm domain; the payload then READS the
runtime zeropage `screen_info` and runs the vgacon_startup branch chain
(vgacon.c:188-322). First landing attempt (payload only, image
`c467e570`) failed loud exactly as designed — the runtime si was all
zeros (`si[mode=00 cols=00 bx=0000 lines=00 vga=00 con=none]`), which
is what led to the provenance analysis above.

## Result

**Boot matrix ×8 ALL DIFF-PASS — 16/16 checks** (image sha256
`2ecfe4a24a5e84417fd032666111baa4d12e2413168f8ef94e38ade4bece2adc`,
record `build-record-mb25.json`; setup.bin sha256 `b40268cbe42b7c07…`
— changed by the set_video mirror):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb25b-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb25b-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 (cmp-flag-*-meminfo.txt) |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 (cmp-flag-*-zonemap.txt) |
| 13-16 | same | **check_rcu_window.py (extended: anchor-assembled 16-line modeled sequence)** | DIFF-PASS ×4 (cmp-flag-*-rcu_window.txt) |

Gates at landing: `cargo test --workspace` 73 ok / 0 failed; kernel
clippy at the 8-warning baseline; `cargo check -p kernel-x86-64
--target x86_64-unknown-none` clean.

## Files

- `build-record-mb25.json` — the xtask build record (image/setup/payload
  hashes, toolchain, header fields).
- `ferrinux-mb25b-{reg,flag}-{256,512,2048,4096}-*.log(.meta)` — the
  raw boot logs + QEMU condition records (meta includes the qemu
  version, kernel hash, machine/cpu/mem/smp/append).
- `replacement-reg-2048.log`, `replacement-flag-2048.log` — convenience
  copies of the defconfig-golden-pair boots.
- `cmp-*.txt` — the checker outputs (VERDICT lines quoted below).

## Checker command lines

```
python3 tools/tests/compare_boot.py --golden tests/golden/reference-<cfg>-boot.log \
    --golden-meta tests/golden/reference-<cfg>-boot.meta \
    --replacement $L/ferrinux-mb25b-reg-$m-*.log --replacement-meta ….log.meta
python3 tools/tests/check_meminfo.py  --golden … --replacement $L/ferrinux-mb25b-flag-$m-*.log
python3 tools/tests/check_zonemap.py  --golden … (same replacement)
python3 tools/tests/check_rcu_window.py --golden … (same replacement)
```

16 × `VERDICT: DIFF-PASS` (one per cmp-*.txt, zero hard-check failures;
the window checker reports `all 16 window messages byte-identical`).
