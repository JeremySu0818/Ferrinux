# F.11c — i8042/serio/libps2/atkbd/psmouse (+ stack-overflow incidents)

Milestone: F.11c. Date: 2026-12-19/20. HEAD lineage: crate landing
`b77e225`, this commit = payload completion + incident root causes.

## Final artifacts

- `build-record-f11c.json`: final image record (image sha256
  `bd2a900be80165a35d586b284e1a24d647e9508e71773965bf21c4925d1aea46`).
- `spot-f11c-final-clean.log`: spot boot of the final image — zero
  FERRINUX-PROBE lines, all five golden family pairs byte-exact
  (checked against `tests/golden/reference-m256-boot.log` with
  timestamp normalization), `FERRINUX-MB5A: done, requesting orderly
  shutdown` end state, endstate gates (fail-loud, panic-on-mismatch)
  passed: CTR 0x43, driver tags, atkbd id 0xab41, IMEX id 4 /
  pktsize 4, input numbering with the input2 gap.
- `spot-f11c-familylines-with-probes.log`: pre-debug-removal boot
  (64 KiB stack fix landed; probes still present) — first boot to
  render `input: AT Translated Set 2 keyboard as
  /devices/platform/i8042/serio0/input/input1` and `input: ImExPS/2
  Generic Explorer Mouse as /devices/platform/i8042/serio1/input/input3`.
- matrix f11c1 verdicts: appended by `tools/tests/run_matrix.sh`
  results (see files added after the run).

## Debug incident 1 — JIFFIES_64 corrupted by a stack-frame memcpy

Symptom (probe11 image `6d097ac7…`): `JIFFIES_64` = 1598113363
identically across boots between [0.130] and [0.209]; frozen jiffies
made every `wait_flag` deadline unreachable → hang inside the atkbd
`driver_register` gate (gdb: stuck RIP in `wait_flag` polling
PS2_FLAG_CMD1).

`gdb` + QEMU `-S` + hardware watchpoint (`watch *(unsigned long *)
0x1318f88`, condition value < 0xF0000000) caught the writer
(`gdb-watchpoint-mb42f-memcpy-clobber.txt`): `memcpy` from
`mb42f_pnp_resource_window`, Old=4294667353 (INITIAL_JIFFIES+57)
New=0. Disassembly: the window materialized its ~40 KiB
`devices::DeviceSet` (`AcpiDevice` × 128) plus HidCounters as STACK
locals (~66 KiB frame) on the 32 KiB boot stack; the dst slot of the
20 KiB zero-copy spanned the .bss objects below `boot_stack`,
including `JIFFIES_64` at rsp+0x8ce0. Latent since mb42f landed
(victim chosen by .bss layout luck — `boot_stack` sits directly
above these timer/input statics).

Fix (root, not layout-papering): the DeviceSet/HidCounters are
static storage now (`MB42F_SCANSET` filled in place — the old bulk
stack→static `ptr::write` deleted; `MB42F_COUNTERS` new), mirroring
the baseline's slab-allocated acpi device objects;
`devices::HidCounters::new` became `const fn` for the static init.

## Debug incident 2 — the stack still breached the floor

After fix 1 (probe12 image `7e5a9e84…`, .bss layout shifted), the
same watchpoint (new address) showed MANY sweepers writing the word
(`gdb-watchpoint-stack-overflow-sweeps.txt`): memset, console-flush
loops, ACPI walk frames, and — decisive — `f7c_irq_common+5` (an
IRQ-entry PUSH landing exactly on the jiffies word). The unified
boot stack (32 KiB, already a recorded 2x deviation) was
chronically exceeded at deep flush+IRQ moments; every era up to
F.11c got away with it by .bss layout luck (F.8b-ii/iii documented
the same class at 16 KiB: GLOBAL_CLOCK_EVENT clobbered with
console-flush text bytes).

Fix: boot_stack 32 KiB → 64 KiB (4x BOOT_STACK_SIZE) with the
full incident rationale in the asm comment block
(`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`); the frame-
budget reduction stays an OPEN obligation
(docs/inventory/08-functional-obligations.md, "Cross-cutting").

## Debug incident 3 — libps2 stale-cache -EIO (pre-watchpoint phase)

Live boot showed every `ps2_command` failing -EIO in microseconds
although the port-traffic ring proved every wire byte arrived.
Root cause: the ISR-shared `Ps2Dev` fields (`flags`/`nak`/
`cmdcnt`/`cmdbuf`) were plain reads through `&mut Ps2Dev` bindings
that survived the interrupt windows — the compiler hoisted them,
so `wait_flag` saw a stale `PS2_FLAG_NAK` forever. Fix: the `v_*`
volatile accessor layer + `wait_flag(&mut)` in
`rust/drivers/input/src/serio/libps2.rs` (host device-model cells
alias the calls so only the live boot exposed it). The
`aux_test_complete` wait loop was audited — already volatile.

## Spot-boot chronology (qemu-logs, /home/jeremy/ferrinux-ref)

- f11c-spot10..14: probe-era captures of the jiffies corruption
  (jiffies_pre_atkbd=1598113363, ticks alive, HPET ch0 cfg 0x13c,
  RTE2=0x30 unmasked, lapic timer unused).
- f11c-spot15/16 (`spot-f11c-jiffies4-regression.log`): post-fix-1
  regression exposing incident 2 (j=4 at tick#2 = zeroed word).
- f11c-spot17: first green family-lines boot (probes present).
- f11c-spot18: final clean image (this dir).

## Recipe (re-earning the watchpoints)

```
qemu-system-x86_64 -machine q35 -cpu qemu64 -m 2048 -smp 4 \
  -kernel dist/ferrinux-mb1-x86_64.bin \
  -initrd /home/jeremy/ferrinux-ref/initramfs-test.cpio.gz \
  -append "console=ttyS0 panic=-1 ferrinux.meminfo" \
  -device isa-debug-exit,iobase=0x501,iosize=0x04 -nographic \
  -no-reboot -gdb tcp::44424 -S
gdb -batch -x hwatch.gdb rust/target/x86_64-unknown-none/release/ferrinux-x86-64
# hwatch.gdb: file ELF *before* target remote; watch
# *(unsigned long *)<nm JIFFIES_64 addr>; conditions per incident.
```
