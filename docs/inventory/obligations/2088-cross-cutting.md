
## Cross-cutting obligations (landed fixes + their follow-ups)

- **Boot-stack capacity vs frame budget** (payload entry crate).
  The unified boot stack is 4x the baseline's 16 KiB BOOT_STACK_SIZE
  (asm/boot.h:36; comment block in `main.rs`) — a RECORDED
  DEVIATION, re-raised 2026-12-19 from 2x after a JIFFIES_64
  hardware-watchpoint incident (QEMU+gdb: IRQ-entry pushes and
  console-flush sweeps landing below the 32 KiB floor; evidence
  `docs/evidence/f11c-i8042-serio-input-20261219/`). The same
  incident's root cause A (mb42f's ~66 KiB frame: the 40 KiB
  `devices::DeviceSet` + `HidCounters` as stack locals) was fixed
  AT THE OBJECT — both are statics now (`MB42F_SCANSET` filled in
  place, `MB42F_COUNTERS`), mirroring the baseline's slab objects.
  OPEN obligation: reduce per-window stack frames (the largest
  current singles are the 4 KiB mb5c/mb36f/f8b scratch frames and
  the 3.2 KiB console-flush + slub internals) and re-measure the
  watermark toward the baseline capacity; every new window must
  keep multi-KB tables in static storage, never stack locals.
- **ISR-shared state needs volatile accessors** (input crate,
  `serio/libps2.rs`): fields mutated by the live-IRQ delivery core
  and polled by process-context wait loops (`flags`/`nak`/`cmdcnt`
  /`cmdbuf`) are read ONLY through the `v_*` volatile accessors —
  plain `&mut` bindings let the compiler cache them across the
  interrupt window (live-boot root cause: every `ps2_command`
  failed -EIO on a stale `nak` while the wire bytes all arrived).
  The `aux_test_complete` loop already read volatile (audited
  2026-12-19). Any future ISR-shared field follows this discipline.

## Migration contract (verification)

For each F unit: (1) host/oracle differential tests of the data
structure and algorithms; (2) boot-time STATE assertions (payload
sentinel gates verify real state — ownership, list membership,
counters — with fail-loud panics, not message matching); (3) the
existing golden windows stay byte-exact throughout (the functional
producer must reproduce every line, including failure-path
conditions); (4) only after a window is re-earned from the producer
is its synthetic derivation deleted; historical evidence for the
synthetic era remains in docs/evidence/.
