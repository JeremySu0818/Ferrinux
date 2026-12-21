//! `acpi_processor_power_init`/`power_exit` host cells
//! (processor_idle.c:1151-1185, processor_thermal.c:349).

use acpi_parse::power_exit::*;
use std::cell::RefCell;

#[test]
fn init_gates() {
    let mut f = PowerFlags {
        power: true,
        ..Default::default()
    };
    // Wrong cpuidle driver: no-op.
    assert!(!acpi_processor_power_init(&mut f, false, false, true, true));
    assert!(!f.power_setup_done);
    // Boot-disabled: no-op.
    assert!(!acpi_processor_power_init(&mut f, true, true, true, true));
    // get_power_info failure: no setup_done, but the
    // device is still registered when `power` is set.
    assert!(acpi_processor_power_init(&mut f, true, false, false, true));
    assert!(!f.power_setup_done);
    // power flag clear: setup_done set, no device.
    f.power = false;
    assert!(!acpi_processor_power_init(&mut f, true, false, true, true));
    assert!(f.power_setup_done);
    // Success: registered.
    f.power = true;
    assert!(acpi_processor_power_init(&mut f, true, false, true, true));
    // Registration failure clears setup_done.
    assert!(!acpi_processor_power_init(&mut f, true, false, true, false));
    assert!(!f.power_setup_done);
}

#[test]
fn setup_cpuidle_cx_collection() {
    use acpi_parse::power_info::AcpiProcessorCx;
    let mut states = [AcpiProcessorCx::default(); 8];
    states[1].valid = 1;
    states[2].valid = 1;
    states[3].valid = 0;
    states[4].valid = 1;
    let out = acpi_processor_setup_cpuidle_cx(&states, 8);
    assert_eq!(out[1], 1);
    assert_eq!(out[2], 2);
    assert_eq!(out[3], 4);
    // max_cstate bounds the walk.
    let out = acpi_processor_setup_cpuidle_cx(&states, 2);
    assert_eq!(out[1], 1);
    assert_eq!(out[2], 2);
    assert_eq!(out[3], 0);
    // max_cstate 0 means 1.
    let out = acpi_processor_setup_cpuidle_cx(&states, 0);
    assert_eq!(out[1], 1);
    assert_eq!(out[2], 0);
}

#[test]
fn setup_lpi_states_mapping() {
    use acpi_parse::lpi::{AcpiLpiState, ACPI_CSTATE_FFH, ACPI_CSTATE_INTEGER};
    let mut l0 = AcpiLpiState {
        min_residency: 100,
        wake_latency: 20,
        arch_flags: 2,
        entry_method: ACPI_CSTATE_FFH,
        ..Default::default()
    };
    l0.desc[..2].copy_from_slice(b"C1");
    let mut l1 = AcpiLpiState {
        min_residency: 200,
        wake_latency: 40,
        arch_flags: 0,
        entry_method: ACPI_CSTATE_FFH,
        ..Default::default()
    };
    l1.desc[..2].copy_from_slice(b"C2");
    let l2 = AcpiLpiState {
        entry_method: ACPI_CSTATE_INTEGER,
        ..Default::default()
    };
    let states = [Some(l0), Some(l1), Some(l2)];
    let (count, safe, out) = acpi_processor_setup_lpi_states(&states, 3, |f| f << 8);
    assert_eq!(count, 3);
    assert_eq!(safe, 2);
    assert_eq!(&out[0].name[..5], b"LPI-0");
    assert_eq!(&out[1].name[..5], b"LPI-1");
    assert_eq!(out[0].exit_latency, 20);
    assert_eq!(out[1].target_residency, 200);
    assert_eq!(&out[0].desc[..2], b"C1");
    assert_eq!(out[0].flags, 2 << 8); // no RCU at index 0
    assert_eq!(out[1].flags, 1 << 6); // RCU for FFH at index 1
    assert_eq!(out[2].flags, 0); // integer: no RCU
}

#[test]
fn setup_cstates_mapping() {
    use acpi_parse::power_info::AcpiProcessorCx;
    let mut states = [AcpiProcessorCx::default(); 8];
    states[1] = AcpiProcessorCx {
        valid: 1,
        type_: 1,
        latency: 1,
        ..Default::default()
    };
    states[2] = AcpiProcessorCx {
        valid: 1,
        type_: 2,
        latency: 50,
        ..Default::default()
    };
    states[3] = AcpiProcessorCx {
        valid: 1,
        type_: 3,
        latency: 500,
        ..Default::default()
    };
    let (count, safe, out) = acpi_processor_setup_cstates(&states, 8, 2, true, false, |_| false);
    assert_eq!(count, 4);
    assert_eq!(safe, 2); // last of C1/C2
    assert_eq!(&out[1].name[..2], b"C1");
    assert_eq!(&out[3].name[..2], b"C3");
    assert_eq!(out[2].exit_latency, 50);
    assert_eq!(out[2].target_residency, 100);
    assert!(!out[1].has_s2idle); // C1 excluded
    assert!(out[2].has_s2idle);
    assert_eq!(out[3].flags, (1 << 5) | (1 << 6)); // TLB + RCU (bm_check)
    assert_eq!(out[1].flags, 0);
    // Broadcast flag + fallback_to_c1.
    let (_, _, out) = acpi_processor_setup_cstates(&states, 8, 2, false, true, |cx| cx.type_ == 2);
    assert_eq!(out[2].flags, 1 << 2);
    assert!(!out[2].has_s2idle);
    assert_eq!(out[3].flags, 1 << 5);
}

#[test]
fn setup_cpuidle_states_dispatch() {
    let ready = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert_eq!(acpi_processor_setup_cpuidle_states(&ready, true), Some("lpi"));
    assert_eq!(acpi_processor_setup_cpuidle_states(&ready, false), Some("cstates"));
    let not_ready = PowerFlags {
        power: true,
        power_setup_done: false,
    };
    assert_eq!(acpi_processor_setup_cpuidle_states(&not_ready, true), None);
    let no_power = PowerFlags {
        power: false,
        power_setup_done: true,
    };
    assert_eq!(acpi_processor_setup_cpuidle_states(&no_power, false), None);
}

#[test]
fn hotplug_gates() {
    let mut f = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    // Boot-disabled: no-op.
    assert_eq!(
        acpi_processor_hotplug(&mut f, true, true, || panic!("no info"), || panic!("no enable")),
        0
    );
    // No device: -ENODEV.
    assert_eq!(
        acpi_processor_hotplug(&mut f, false, false, || panic!("no info"), || panic!("no enable")),
        -19
    );
    // Setup not done: -ENODEV.
    f.power_setup_done = false;
    assert_eq!(
        acpi_processor_hotplug(&mut f, true, false, || panic!("no info"), || panic!("no enable")),
        -19
    );
    // Success: enable runs.
    f.power_setup_done = true;
    assert_eq!(acpi_processor_hotplug(&mut f, true, false, || 0, || 0), 0);
    // Power info failure: propagates, no enable.
    assert_eq!(
        acpi_processor_hotplug(&mut f, true, false, || -22, || panic!("no enable")),
        -22
    );
    // Power clear: info runs, no enable.
    f.power = false;
    assert_eq!(
        acpi_processor_hotplug(&mut f, true, false, || 0, || panic!("no enable")),
        0
    );
}

#[test]
fn power_state_has_changed_gate() {
    let ready = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert_eq!(
        acpi_processor_power_state_has_changed(0, &ready, true, false),
        Ok(true)
    );
    assert_eq!(
        acpi_processor_power_state_has_changed(1, &ready, true, false),
        Ok(false)
    );
    assert_eq!(
        acpi_processor_power_state_has_changed(0, &ready, false, false),
        Ok(false)
    );
    assert_eq!(
        acpi_processor_power_state_has_changed(0, &ready, true, true),
        Ok(false)
    );
    let not_ready = PowerFlags::default();
    assert_eq!(
        acpi_processor_power_state_has_changed(0, &not_ready, true, false),
        Err(-19)
    );
}

#[test]
fn notify_dispatch() {
    // PERFORMANCE: changed limit emits ev_data.
    assert_eq!(
        acpi_processor_notify(
            ACPI_PROCESSOR_NOTIFY_PERFORMANCE,
            1,
            || 2,
            || panic!("no power"),
            || panic!("no tstate"),
            || panic!("no limits"),
        ),
        Some(2)
    );
    // Unchanged limit: silent.
    assert_eq!(
        acpi_processor_notify(
            ACPI_PROCESSOR_NOTIFY_PERFORMANCE,
            1,
            || 1,
            || panic!("no power"),
            || panic!("no tstate"),
            || panic!("no limits"),
        ),
        None
    );
    // POWER / THROTTLING / HIGEST_PERF_CHANGED.
    let mut calls: Vec<&'static str> = Vec::new();
    assert_eq!(
        acpi_processor_notify(
            ACPI_PROCESSOR_NOTIFY_POWER,
            0,
            || panic!("no ppc"),
            || calls.push("power"),
            || panic!("no tstate"),
            || panic!("no limits"),
        ),
        Some(0)
    );
    assert_eq!(
        acpi_processor_notify(
            ACPI_PROCESSOR_NOTIFY_THROTTLING,
            0,
            || panic!("no ppc"),
            || panic!("no power"),
            || calls.push("tstate"),
            || panic!("no limits"),
        ),
        Some(0)
    );
    assert_eq!(
        acpi_processor_notify(
            ACPI_PROCESSOR_NOTIFY_HIGEST_PERF_CHANGED,
            0,
            || panic!("no ppc"),
            || panic!("no power"),
            || panic!("no tstate"),
            || calls.push("limits"),
        ),
        Some(0)
    );
    assert_eq!(calls, vec!["power", "tstate", "limits"]);
    // Unknown event: debug only.
    assert_eq!(
        acpi_processor_notify(
            0x99,
            0,
            || panic!("no ppc"),
            || panic!("no power"),
            || panic!("no tstate"),
            || panic!("no limits"),
        ),
        None
    );
}

#[test]
fn soft_cpu_online_dead() {
    let calls = RefCell::new(Vec::<&'static str>::new());
    let mut start = || {
        calls.borrow_mut().push("start");
        0
    };
    let mut ppc = || calls.borrow_mut().push("ppc");
    let mut hotplug = || calls.borrow_mut().push("hotplug");
    let mut reevaluate = || calls.borrow_mut().push("reevaluate");
    let mut tstate = || calls.borrow_mut().push("tstate");
    // First-time hotplug: start only.
    assert_eq!(
        acpi_soft_cpu_online(
            true,
            true,
            false,
            &mut SoftOnlineOps {
                start: &mut start,
                ppc: &mut ppc,
                hotplug: &mut hotplug,
                reevaluate: &mut reevaluate,
                tstate: &mut tstate,
            },
        ),
        Some("start")
    );
    assert_eq!(calls.borrow().as_slice(), ["start"]);
    // Re-online: full sequence in order.
    calls.borrow_mut().clear();
    assert_eq!(
        acpi_soft_cpu_online(
            true,
            true,
            true,
            &mut SoftOnlineOps {
                start: &mut || panic!("no start"),
                ppc: &mut ppc,
                hotplug: &mut hotplug,
                reevaluate: &mut reevaluate,
                tstate: &mut tstate,
            },
        ),
        Some("reonline")
    );
    assert_eq!(
        calls.borrow().as_slice(),
        ["ppc", "hotplug", "reevaluate", "tstate"]
    );
    // Missing processor/device: no-op.
    let mut noop_i32 = || 0i32;
    let mut noop1 = || {};
    let mut noop2 = || {};
    let mut noop3 = || {};
    let mut noop4 = || {};
    assert_eq!(
        acpi_soft_cpu_online(
            false,
            true,
            true,
            &mut SoftOnlineOps {
                start: &mut noop_i32,
                ppc: &mut noop1,
                hotplug: &mut noop2,
                reevaluate: &mut noop3,
                tstate: &mut noop4,
            },
        ),
        None
    );
    assert_eq!(
        acpi_soft_cpu_online(
            true,
            false,
            true,
            &mut SoftOnlineOps {
                start: &mut noop_i32,
                ppc: &mut noop1,
                hotplug: &mut noop2,
                reevaluate: &mut noop3,
                tstate: &mut noop4,
            },
        ),
        None
    );
    // Dead CPU: reevaluate only.
    let mut dead = false;
    assert!(acpi_soft_cpu_dead(true, true, || dead = true));
    assert!(dead);
    assert!(!acpi_soft_cpu_dead(false, true, || panic!("no reeval")));
}

#[test]
fn processor_start_orchestration() {
    let calls = RefCell::new(Vec::<&'static str>::new());
    let mut online = false;
    let mut cppc = || {
        calls.borrow_mut().push("cppc");
        -19
    };
    let mut power_init = || calls.borrow_mut().push("power_init");
    let mut pss = || calls.borrow_mut().push("pss");
    let mut thermal_init = || {
        calls.borrow_mut().push("thermal_init");
        0
    };
    let mut power_exit = || calls.borrow_mut().push("power_exit");
    let mut thermal_exit = || calls.borrow_mut().push("thermal_exit");
    let mut notify = || {
        calls.borrow_mut().push("notify");
        0
    };
    let rc = acpi_processor_start(
        &mut online,
        &mut ProcessorStartOps {
            cppc_probe: &mut cppc,
            power_init: &mut power_init,
            pss_perf_init: &mut pss,
            thermal_init: &mut thermal_init,
            power_exit: &mut power_exit,
            thermal_exit: &mut thermal_exit,
            install_notify: &mut notify,
        },
    );
    assert_eq!(rc, 0);
    assert!(online);
    assert_eq!(
        calls.borrow().as_slice(),
        ["cppc", "power_init", "pss", "thermal_init", "notify"]
    );
    // Thermal failure: power exit, no notify.
    calls.borrow_mut().clear();
    online = false;
    let mut thermal_fail = || {
        calls.borrow_mut().push("thermal_init");
        -22
    };
    let rc = acpi_processor_start(
        &mut online,
        &mut ProcessorStartOps {
            cppc_probe: &mut || 0,
            power_init: &mut power_init,
            pss_perf_init: &mut pss,
            thermal_init: &mut thermal_fail,
            power_exit: &mut power_exit,
            thermal_exit: &mut thermal_exit,
            install_notify: &mut || panic!("no notify"),
        },
    );
    assert_eq!(rc, -22);
    assert!(!online);
    assert_eq!(
        calls.borrow().as_slice(),
        ["power_init", "pss", "thermal_init", "power_exit"]
    );
    // Notify failure: thermal + power exit, -ENODEV.
    calls.borrow_mut().clear();
    let mut notify_fail = || {
        calls.borrow_mut().push("notify");
        -19
    };
    let rc = acpi_processor_start(
        &mut online,
        &mut ProcessorStartOps {
            cppc_probe: &mut || 0,
            power_init: &mut power_init,
            pss_perf_init: &mut pss,
            thermal_init: &mut thermal_init,
            power_exit: &mut power_exit,
            thermal_exit: &mut thermal_exit,
            install_notify: &mut notify_fail,
        },
    );
    assert_eq!(rc, -19);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            "power_init",
            "pss",
            "thermal_init",
            "notify",
            "thermal_exit",
            "power_exit"
        ]
    );
}

#[test]
fn processor_stop_order() {
    let calls = RefCell::new(Vec::<&'static str>::new());
    assert_eq!(
        acpi_processor_stop(
            true,
            || calls.borrow_mut().push("notify"),
            || calls.borrow_mut().push("power_exit"),
            || calls.borrow_mut().push("cppc_exit"),
            || calls.borrow_mut().push("thermal_exit"),
        ),
        Some(())
    );
    assert_eq!(
        calls.borrow().as_slice(),
        ["notify", "power_exit", "cppc_exit", "thermal_exit"]
    );
    assert_eq!(
        acpi_processor_stop(true, || {}, || {}, || {}, || {}),
        Some(())
    );
    assert_eq!(
        acpi_processor_stop(false, || panic!("no notify"), || {}, || {}, || {}),
        None
    );
}

#[test]
fn driver_init_sequence() {
    // Happy path with cpufreq notifier.
    let (rc, steps) = acpi_processor_driver_init(false, true, || 0, || 0);
    assert_eq!(rc, 0);
    assert_eq!(
        &steps[..8],
        [
            "cpufreq_notifier",
            "ignore_ppc_init",
            "register_idle_driver",
            "driver_register",
            "cpuhp_setup",
            "throttling_init",
            "init_invariance_cppc",
            "rescan_dead_smt_siblings"
        ]
    );
    // driver_register failure unwinds idle only.
    let (rc, steps) = acpi_processor_driver_init(false, true, || -19, || panic!("no cpuhp"));
    assert_eq!(rc, -19);
    assert_eq!(
        &steps[..5],
        [
            "cpufreq_notifier",
            "ignore_ppc_init",
            "register_idle_driver",
            "unregister_idle_driver",
            "unregister_cpufreq"
        ]
    );
    // cpuhp failure unwinds driver + idle.
    let (rc, steps) = acpi_processor_driver_init(false, false, || 0, || -19);
    assert_eq!(rc, -19);
    assert_eq!(
        &steps[..4],
        [
            "register_idle_driver",
            "driver_register",
            "driver_unregister",
            "unregister_idle_driver"
        ]
    );
    // ACPI disabled: immediate success.
    let (rc, steps) = acpi_processor_driver_init(true, true, || panic!("no register"), || 0);
    assert_eq!(rc, 0);
    assert_eq!(steps[0], "");
}

#[test]
fn driver_exit_sequence() {
    assert_eq!(
        acpi_processor_driver_exit(false, true),
        [
            "unregister_cpufreq",
            "remove_cpuhp_online",
            "remove_cpuhp_dead",
            "driver_unregister",
            "unregister_idle_driver"
        ]
    );
    assert_eq!(
        acpi_processor_driver_exit(false, false),
        [
            "remove_cpuhp_online",
            "remove_cpuhp_dead",
            "driver_unregister",
            "unregister_idle_driver",
            ""
        ]
    );
    assert_eq!(acpi_processor_driver_exit(true, true), ["", "", "", "", ""]);
}

#[test]
fn exit_flag() {
    let mut f = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert!(acpi_processor_power_exit(&mut f, false));
    assert!(!f.power_setup_done);
    let mut f = PowerFlags {
        power: false,
        power_setup_done: true,
    };
    assert!(!acpi_processor_power_exit(&mut f, false));
    assert!(!f.power_setup_done);
    // Boot-disabled: untouched.
    let mut f = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert!(!acpi_processor_power_exit(&mut f, true));
    assert!(f.power_setup_done);
}

#[test]
fn thermal_exit_sequence() {
    assert_eq!(
        acpi_processor_thermal_exit(true),
        ["thermal_cooling", "device", "unregister"]
    );
    assert_eq!(acpi_processor_thermal_exit(false), ["", "", ""]);
}
