//! Processor thermal cooling state host cells
//! (drivers/acpi/processor_thermal.c:80-310).

use acpi_parse::processor_thermal::*;
use std::cell::RefCell;

fn pr() -> ThermalProcessor {
    ThermalProcessor {
        throttling_flag: true,
        throttling_state_count: 8,
        throttling_state: 2,
        reduction_step: 1,
    }
}

#[test]
fn max_state_composition() {
    let p = pr();
    // cpufreq max 3 + (8 - 1) throttling steps.
    assert_eq!(acpi_processor_max_state(&p, 3), 10);
    let mut p = pr();
    p.throttling_flag = false;
    assert_eq!(acpi_processor_max_state(&p, 3), 3);
    assert_eq!(cpufreq_get_max_state(true, 3), 3);
    assert_eq!(cpufreq_get_max_state(false, 3), 0);
}

#[test]
fn cur_state_sum() {
    assert_eq!(processor_get_cur_state(&pr()), 3);
    let mut p = pr();
    p.throttling_flag = false;
    assert_eq!(processor_get_cur_state(&p), 1);
}

#[test]
fn set_state_split() {
    let mut p = pr();
    let calls = RefCell::new(Vec::<(&'static str, i32)>::new());
    // state <= max_pstate: reset throttling, set cpufreq.
    assert_eq!(
        processor_set_cur_state(
            &mut p,
            1,
            3,
            |s| calls.borrow_mut().push(("cpufreq", s)),
            |s| {
                calls.borrow_mut().push(("throttle", s));
                0
            }
        ),
        0
    );
    assert_eq!(calls.borrow().as_slice(), [("throttle", 0), ("cpufreq", 1)]);
    // state > max_pstate: cpufreq at max, throttling split.
    calls.borrow_mut().clear();
    assert_eq!(
        processor_set_cur_state(
            &mut p,
            6,
            3,
            |s| calls.borrow_mut().push(("cpufreq", s)),
            |s| {
                calls.borrow_mut().push(("throttle", s));
                0
            }
        ),
        0
    );
    assert_eq!(calls.borrow().as_slice(), [("cpufreq", 3), ("throttle", 3)]);
    // Over max: -EINVAL, no calls.
    calls.borrow_mut().clear();
    assert_eq!(
        processor_set_cur_state(
            &mut p,
            11,
            3,
            |s| calls.borrow_mut().push(("cpufreq", s)),
            |s| {
                calls.borrow_mut().push(("throttle", s));
                0
            },
        ),
        -22
    );
    assert!(calls.borrow().is_empty());
}

#[test]
fn set_state_throttling_result_propagates() {
    let mut p = pr();
    assert_eq!(
        processor_set_cur_state(&mut p, 6, 3, |_| {}, |_| -22),
        -22
    );
}

#[test]
fn config_and_limit_math() {
    assert_eq!(acpi_thermal_cpufreq_config(0), (20, 3));
    assert_eq!(acpi_thermal_cpufreq_config(25), (25, 2));
    assert_eq!(acpi_thermal_cpufreq_config(10), (10, 8));
    assert_eq!(cpufreq_thermal_limit(3000, 1, 20), 2400);
    assert_eq!(cpufreq_thermal_limit(3000, 3, 20), 1200);
}
