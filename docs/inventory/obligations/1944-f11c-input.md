  - **F.11c — i8042/serio/libps2/atkbd/psmouse — LANDED
    2026-12-20** (matrix f11c1 **20/20**, one pit-class retry;
    evidence `docs/evidence/f11c-i8042-serio-input-20261219/`;
    design `docs/design/f11c-i8042-serio.md` + pinned QEMU wire
    contract `docs/evidence/f11c-qemu-contract-20261219/`).
    rust/drivers/input crate: serio bus (thin v7.3.9 model: the
    register-time `serio%lu` numbering, pointer-identity driver
    binding — `bind_serio_driver`/`DrvTag` — `serio_bus_match/
    probe`), i8042 controller core (CTR/WCTR state, check_aux/
    check_mux/setup_{aux,kbd} port chains, shared ISR
    `interrupt`/`aux_test_irq`, command engine), libps2 (the
    command state machine incl. `ps2_adjust_timeout` and the
    RESET_BAT tolerance), atkbd (connect/probe/reset_state, the
    set2 keymap, the receive-byte core incl. xl_bit/compat/
    Toshiba legs), psmouse-base (probe/ladder/IMEX initialize+
    activate, packet core) + 7 vendor detect modules (synaptics/
    cypress/alps/logips2pp/trackpoint/focaltech/lifebook — the
    last two honest DMI no-wire legs). Input CORE fixes landed by
    this unit (host-test discovered, C-cited): `input_get_
    disposition` ported into `input_event` (the `dev->key` STATE
    slots — new InputDev field — the value-2 auto-repeat bypass
    input.c:239-242, the `value`-gated EV_REL leg :267, the EV_KEY
    dedup), atkbd's repeat ternary switched keybit→STATE
    (atkbd.c:539), `REL_WHEEL` 0x02→0x08 (input-event-codes.h:
    852), and the setup_aux mux-junction polarity (C returns 0 on
    FOUND at :719-743; the Rust positive-form needed negation).
    Host cell `rust/drivers/input/tests/f11c_serio_ps2.rs` (1
    mega boot-sequence cell + 2 pure) drives the whole stack over
    the pinned QEMU 11.1.4 wire contract (design docs/design/
    f11c-i8042-serio.md §2; probes docs/evidence/f11c-qemu-
    contract-20261219/: CTR traj 61→70→52→70→52→43, the 102-leg
    mouse ladder, the doomed atkbd-AUX input2-gap, IMEX
    200-100-80→3/200-200-80→4 sticky machine, packet
    dispositions).
    RECORDED UNMODELED (F.11c): active multiplexing mode (fail-
    loud sentinel; contract shows it absent), psmouse BYD (defconfig
    ENABLED — obligation) and FSP (unconditional C module) vendor
    modules, the vendor INIT bodies behind the detect sentinels
    (synaptics_init/cypress_init/trackpoint props/alps variants/
    focaltech init), the input autorepeat TIMER (input_repeat_key
    value-2 reinjection: atkbd last/time state modeled, timer
    delivery absent), evdev + handler layer (`input_handler_list`
    stays EMPTY — the batch is captured in last_flush), sysfs
    attrs of all four device classes, PM/suspend/resume +
    serio_reconnect work legs, MT/ABS machinery, EV_SW/EV_LED/
    EV_REP disposition legs (no senders this era), i8042 module-
    param non-defaults (direct/noloop/reset/… — defaults modeled),
    the raw KBD/AUX /dev/*/ioports access path, serio bus sysfs
    rebind/reprobe.
