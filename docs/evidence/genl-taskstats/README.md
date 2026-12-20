# Genl registry + real `taskstats_init` (evidence)

Unit id `genl-taskstats` (recurrence-audit queue item 1).
Image `fdc5d9c0…` (`dist/build-record-genl.json`).

## What landed

The F.26a `taskstats_init` Boolean-flag leg is FUNCTIONAL:
- `rust/net/core/src/genetlink.rs` — the generic-netlink
  family registry (net/netlink/genetlink.c):
  `genl_register_family` with `genl_validate_ops`,
  duplicate-name `-EEXIST`, cyclic id allocation from
  `GENL_START_ALLOC` (19) to `GENL_MAX_ID` (1023), `nlctrl`
  pinned to `GENL_ID_CTRL` (16), `genl_unregister_family`,
  and `genl_init` (core_initcall).
- `kernel-tail::taskstats_family` (kernel/taskstats.c:666)
  + `taskstats_init` registers the real TASKSTATS family
  (ops TASKSTATS_CMD_GET + CGROUPSTATS_CMD_GET,
  `resv_start_op` 3, `netnsok`) and prints
  `registered taskstats version 1` only on success.
- Payload: `F26A_GENL` registry static + `genl_init` →
  `taskstats_init` with an endstate gate (`fam.id == 19`).

## Verification

- Matrix: label **genl pass=20 fail=0 (of 20)** on image
  `fdc5d9c0…` (`/tmp/opencode/matrix-genl/`); all 8 boots
  reached-model on first attempt.
- All 8 spot logs: `registered taskstats version 1` once,
  zero `FERRINUX-PANIC-MODEL` sentinels.
- Host tests: `cargo test -p net-core -p kernel-tail`
  (6 genetlink cells incl. duplicate-name, cyclic ids,
  ops validation, unregister); workspace 1087/0.
- fmt clean, clippy clean (net-core, kernel-tail).

## Honest absences

The genl netlink socket receive path (`genl_rcv`,
`genl_pernet_init` socket creation), the `genl_ctrl_event`
multicast notifications, and the taskstats collection
engine (`taskstats_init_early` cache, per-cpu listener
arrays, `taskstats_user_cmd`/`cgroupstats_user_cmd`) are
not modeled — boot-invisible on the fixture. The
registration state itself is real and downstream-visible
via the registry.
