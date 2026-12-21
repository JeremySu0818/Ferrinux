    decoders. **F.13a/b — ACPI SCI/PM1/GPE runtime (enable + fixed
    events + global lock + GPE create/walk/enable/polling + SCI
    request) — LANDED 2026-12-20** (this commit; design
    docs/design/f13-acpi-sci-pm1-gpe.md: boot chain fully pinned
    incl. the two enable_subsystem halves, the tbfadt PM1 split
    math, the GPE root-scope method walk, the \/_Sx sleep-package
    contract; live fixture facts captured
    docs/evidence/f13-sci-pm1-gpe/). Crate `acpi-acpica`
    (rust/drivers/acpi/acpica: hw/bitregs/evevent/evgpe/evgpeinit/
    evsci/osl — the evgpeblk+evgpeutil+hwgpe legs map MANY-TO-ONE
    into evgpe/hw) + payload (enable cell at the acpi_subsystem_
    init position; phase-2 FACS+fixed-init+GPE-create/ROOT-walk+
    SCI-request-on-desc-9+global-lock inside the acpi-init window;
    scan-era acpi_update_all_gpes with the L183 print RE-EARNED
    from the block model; the L178 "Interpreter enabled" print
    re-earned behind the functional enable_subsystem gate; the
    F.10b button trampoline re-routed to the REAL acpi_clear_event
    + acpi_enable_event PM1e legs — D-6; the post-button LIVE
    endstate gates PM1_CNT SCI_EN=1, PM1e==GLOBAL|POWER from the
    table, STS seed preserved, GPE EN/STS differential, desc9 "acpi"
    action level-high RTE, sci_count==0). The C root walk hands
    EVERY namespace METHOD (all _STA included) to the match decode
    — the old mb36 `_GPE.`-prefix restriction retired as a model
    artifact (spot boot f13spot1 pinned the fix). RECORDED
    DEVIATIONS (design §7): D-1 threaded handler as primary
    (F.11c precedent, flags keep SHARED|ONESHOT), D-2 GPE method
    EXEC dispatch = F.13d (CLOSED by F.13d below; at F.13a/b the
    seams fail-loud, boot-provably unreachable: status ∧ enable ==
    0), D-4 PM1b/GPE1 legs compiled
    never-taken, D-5 FACS s4 words captured without consumers.
    **F.13c — sleep-init (acpi_sleep_init: \\_Sx validity →
    sleep_states + L179 re-earn + the sys-off registry legs) —
    LANDED 2026-12-20** (this commit; matrix f13c1). Crate
    `acpi-acpica/hwxface.rs` (`acpi_get_sleep_type_data` — the
    `\_Sx_` Package validity switch: NOT_FOUND optional /
    non-Package OPERAND_TYPE / count-0 PACKAGE_LIMIT / Integer
    gates on elements [0..2] / single-DWORD (v, v>>8);
    `SLEEP_STATE_NAMES` = utglobal.c:25-33) + payload cell
    `f13c_acpi_sleep_init` at C's bus.c:1429 position (right
    after the L178 print, retiring the mb36f synthetic L179):
    the dmi-check legs (fixture year 2018 ⇒ acpi_nvs_nosave_s3
    mirror; acpisleep_dmi_table matches none ⇒ old_suspend_
    ordering stays false), sleep_states[S0]=1, syscore register,
    the S1..S3 suspend_setup loop (+suspend_set_ops, +s2idle
    set_ops), the S4 hibernate leg (+hibernation_set_ops, the
    acpi_check_s4_hw_signature=-1 FACS `hardware_signature`
    capture fed by the F.13b D-5 word), the S5 leg's THREE
    `register_sys_off_handler` registry entries (POWER_OFF_
    PREPARE/POWER_OFF/RESTART_PREPARE @SYS_OFF_PRIO_FIRMWARE,
    identities `acpi_power_off_prepare`/`acpi_power_off`), and
    the L179 print rendered from the LIVE `sleep_states[]` +
    the tts_notifier registration. LIVE gates (panic_model_f13_
    acpi_events): sleep-states=={S0,S3,S4,S5}, sys-off registry
    exact, sleep-ops legs, sleep-types==(S3 1,1; S4 2,2; S5 0,0
    from the four fixture DSDTs + probe), s4-sig==live FACS
    word. RECORDED: the ops/sys-off/tts RUNTIMES (suspend,
    power-off dispatch, \\_TTS eval) = the shutdown/PM eras
    (honest absence — registry+state modelled, no fake success);
    reduced-hw disjunct never-taken (full-HW FADT gate).
    **F.13d — GPE DISPATCH_METHOD EXEC (D-2 GPE leg) — LANDED
    2026-12-20** (this commit; design note §9, evidence
    docs/evidence/f13d-gpe-exec/, matrix f13d1): the FULL
    `acpi_ev_gpe_dispatch` + `acpi_ev_finish_gpe` + `GPE_
    CONDITIONAL_ENABLE` (evgpe.c:748-849, :655-687;
    hwgpe.c:265-272) in `acpi-acpica/evgpe` (new `GpeExec` seam
    threaded through detect/update_all/`sci_xrupt_handler`) + the
    REAL term-level MethodData CALL arm in `acpi-parse/exec` (a
    bare NameString term IS a call — psloop.c; rooted/scope-climb
    `ns_lookup`; `eval_method_gpe` = the
    ACPI_IGNORE_RETURN_VALUE GPE posture) + payload `F13GpeExec`
    executing `\_GPE._Exx` bodies over the LIVE namespace. Boot
    never dispatches (fixture STS 0) — the §5 `gpe-signal`/
    `gpe-endstate` gates re-earn that every boot; EXEC itself is
    host-cell verified (gpe_cells 11, f13d_gpe_exec 3). RECORDED:
    D-11 deferred-run INLINE (no workqueue era); D-8 pinned
    INTERPRETER GAP — `_E02` calls `\_SB_.CPUS.CSCN`, the
    CPU-hotplug scan (Acquire/While/SystemIO fields/Notify) is
    the unimplemented hotplug era: crate returns
    AmlBadOpcode(0x5b23) (pinned), payload PANICs `gpe-exec-gap`
    (never a fake AE_OK); D-9 GPE-region access fail-loud
    (untestable generic accessor refused). STILL
    OPEN in F.10: fixed-event handler BODIES (`acpi_button_event`/
    `acpi_rtc_event_interrupt`, the last D-2 leg — the
    `sci-fixed-dispatch` fail-loud, needs the button/rtc driver
    eras), tables
    lifecycle, processor, acpi glue (acpi_bus_type/LNXSYSTM:00).
    The input core's serio consumers LANDED with F.11c.
