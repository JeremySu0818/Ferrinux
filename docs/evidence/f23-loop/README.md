# F.23 — the loop block driver (evidence)

Unit id `f23-loop` (maps/upstream-map.toml unit 81). Design:
`docs/design/f23-loop.md`. Image `b442ca66…`.

## What landed

`loop: module loaded` (golden L313) is FUNCTIONAL, produced by
the real `loop_init` registration legs over new upstream-aligned
crates:

- `rust/block` — miscdevice registry, blkdev-major registry,
  blk-mq tag-set/gendisk allocation shape, `add_disk` uniqueness.
- `rust/drivers/block/loop` — `loop_init` (part_shift gates,
  `misc_register` 237/"loop-control", `__register_blkdev(7,
  "loop")`, pre-create 8 gendisks: first_minor i, minors 1,
  suppress_part_scan) + `loop_add` + `loop_exit`; 6 host tests.
- Payload `f23_loop_init`: endstate gate re-reads the LIVE
  misc/blkdev/8 gendisks; the print is re-earned from a
  successful init.

## Functional witnesses (this run)

- m4096 reg boot: `loop: module loaded` immediately after the
  input3 line (golden L313 position), zero sentinels,
  reached-model. The endstate gate passing proves the misc
  device, the major, and all eight gendisks actually registered.
- All six spot boots: exactly one loop print each, zero
  sentinels. compare_boot DIFF-PASS ×2; 8 window-checker runs
  rc=0 (no harness change — the line is outside all windows);
  identity diffs vs the matrix-f22 baselines = permitted
  classes only.
- Matrix: label **f23 pass=20 fail=0 (of 20)** on image
  `b442ca66…` (`/tmp/opencode/matrix-f23/`; all 8 boots
  reached-model on first attempt).

## Files

- `f23-{reg,flag}{4096,2048}.log`, `f23-reg{512,256}.log` — spot
  boots (flag = bare `ferrinux.meminfo`).
- `f23-cmp-4096-compare_boot.txt`, `f23-cmp-2048-compare_boot.txt`
  — DIFF-PASS ×2.
- `f23-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f23-reg{256,512}-identity.diff` — vs the matrix-f22
  baselines, permitted classes only.

## Honest absences

The I/O path (`loop_configure`, `loop_transfer`, loop thread,
crypto) — never exercised at boot; the driver is registered
but unconfigured. `loop_probe` major-probe hook by name only.
