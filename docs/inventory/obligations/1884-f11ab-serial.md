- **F.11 — tty core + 8250** (rust/drivers/tty): uart core, console
  lifecycle, the M-B.46-F serial pair re-earned from a real port
  probe+registration.
  - **F.11a LANDED 2026-12-19** (matrix f11a1 **20/20**; evidence
    `docs/evidence/f11a-serial-8250-20261219/`): the full
    level-6 chain is FUNCTIONAL — tty_class/pnp bus initcall cells,
    pnp base-device registry, driver match/attach, serial_pnp_probe
    + LIVE autoconfig over real ports, 8250 registration, resource
    claims, ttyS0 device, silent isa slots, banner+report events;
    endstate gates in-payload + 6 host cells. Design corrections
    applied (configure-time MCR 0; QEMU offset-4 alias; pnp devices
    parentless).
    RECORDED UNMODELED (F.11a, per design §6): serial_base bus
    objects + runtime PM, tty cdev/devtmpfs + all ldisc/open/read/
    write runtime paths, univ8250_console lifecycle (at the F.11a
    capture the early "console [ttyS0] enabled" line was still the
    F.2-era model producer — since F.11b below it is produced by
    the real register_console chain), autoconfig_-
    8250 deep scratch legs, autoconfig_irq (provably unreachable),
    rsa probe_regs leg, uart_config rows past RSA, 8250 PCI/LPSS/
    MID/EXAR/MOXA/PERICOM sub-drivers (silent module inits; fixture
    has no matching hardware), pnp root objects, suspend/resume/
    remove.
  - **F.11b LANDED 2026-12-19** (matrix f11b1 **20/20**; evidence
    `docs/evidence/f11b-console-lifecycle-20261219/`; design
    `docs/design/f11b-console-lifecycle.md`): the console registry
    + univ8250 console lifecycle is FUNCTIONAL. printk crate:
    `console_setup` (printk.c:2626), `__add_preferred_console`
    (:2561), `set_user_specified` (:2547), `register_console`
    (:4066-4232 fixture legs incl. the CONSDEV head rules and the
    internal.h:17-21 `Enabled` event); init crate:
    `do_console_initcalls` (the CON_INITCALL direct-call walk,
    :4412-4437 — the one walk bypassing do_one_initcall); tty
    crate: the univ8250 console trio (8250_core.c:423-452/484-543),
    the isa-seed DO_ONCE latch (8250_platform.c:100-102),
    `uart_set_options` + `uart_port_set_cons` (serial_core.c:2248/
    2236), the full termios program (do_set_termios legs: set_ier/
    set_divisor/set_fcr/set_mctrl, tty_termios_encode_baud_rate,
    uart_get_baud_rate/divisor/update_timeout), the ldisc table +
    `n_tty_init` (n_tty.c:2532). Payload: link.ld CON_INITCALL
    mirror + the ONE cell (`f6_univ8250_console_init`), console=
    census → real console_setup, the walk, event-rendered golden
    L122 (the model print retired), registry/port/ldisc/LIVE-0x3f8
    endstate gates (cflag 0xCBD, LCR 0x13 via the upstream top-level
    EPAR leg :2559, divisor 12 — design-draft corrections pinned in
    the doc), mb46f witness re-anchored to the registry + the
    isa_inited-already-true gate. 21 new host cells
    (printk console_cells 13, tty f11b_console_cells 8) + payload
    clippy exactly-8 maintained. RECORDED UNMODELED (F.11b, design
    §6): nbcon kthread machinery + console_flush_all/unlock
    handover, the console OUTPUT-ops bodies (the print path stays
    the F.2 direct writer — recorded contract), console
    exit/suspend/unregister, keep_bootcon (fixture-absent), the
    earlycon-replacement match leg (fail-loud).
    OPEN next: **F.11c** i8042/serio pair (golden L338-340 i8042
    PNP/serio port announces, L342 ATkbd + L348 psmouse input
    devices: i8042-acpipnpio pnp-kbd/aux drivers + dev_link print
    :1672, i8042_register_ports print i8042.c:1414, serio bus,
    atkbd/psmouse probe over the LIVE controller, input
    registration) and **F.VT** (NEW obligation below).
