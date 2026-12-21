//! C-state verification host cells
//! (drivers/acpi/processor_idle.c:322-470).

use acpi_parse::power_info::{AcpiProcessorCx, ACPI_STATE_C1, ACPI_STATE_C2, ACPI_STATE_C3};
use acpi_parse::power_verify::*;

fn cx(type_: u8, address: u32, latency: u32) -> AcpiProcessorCx {
    AcpiProcessorCx {
        type_,
        address,
        latency,
        ..Default::default()
    }
}

fn c3_input() -> C3VerifyInput {
    C3VerifyInput {
        piix4_fdma: false,
        bm_check: false,
        bm_control: false,
        has_cst: false,
        fadt_flags: ACPI_FADT_WBINVD,
    }
}

#[test]
fn verify_counts_valid_states() {
    let mut s = [AcpiProcessorCx::default(); 8];
    s[ACPI_STATE_C1] = cx(1, 0, 1);
    s[ACPI_STATE_C2] = cx(2, 0x4004, 50);
    s[ACPI_STATE_C3] = cx(3, 0x4005, 500);
    let mut cache = BmCheckCache::Uninitialized;
    let working = acpi_processor_power_verify(&mut s, 8, &c3_input(), &mut cache, |_, _| {});
    assert_eq!(working, 3);
    assert_eq!(s[ACPI_STATE_C1].valid, 1);
    assert_eq!(s[ACPI_STATE_C3].valid, 1);
}

#[test]
fn verify_c2_without_address_skipped() {
    let mut s = [AcpiProcessorCx::default(); 8];
    s[ACPI_STATE_C1] = cx(1, 0, 1);
    s[ACPI_STATE_C2] = cx(2, 0, 50);
    let mut cache = BmCheckCache::Uninitialized;
    assert_eq!(
        acpi_processor_power_verify(&mut s, 8, &c3_input(), &mut cache, |_, _| {}),
        1
    );
}

#[test]
fn c3_gates() {
    // PIIX4 Type-F DMA: invalid.
    let mut c = cx(3, 0x4005, 500);
    let mut input = c3_input();
    input.piix4_fdma = true;
    let mut cache = BmCheckCache::Uninitialized;
    acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(c.valid, 0);
    // bm_check without bm_control and without _CST: invalid.
    let mut c = cx(3, 0x4005, 500);
    input = c3_input();
    input.bm_check = true;
    acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(c.valid, 0);
    // ... but with _CST: valid.
    input.has_cst = true;
    acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(c.valid, 1);
    // bm_check without bm_control and without _CST: invalid.
    let mut c = cx(3, 0x4005, 500);
    input = c3_input();
    input.bm_check = true;
    acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(c.valid, 0);
    // No bm_check but no WBINVD: invalid.
    let mut c = cx(3, 0x4005, 500);
    let mut input = c3_input();
    input.fadt_flags = 0;
    let mut cache = BmCheckCache::Uninitialized;
    acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(c.valid, 0);
}

#[test]
fn c3_cache_reuses_first_flags() {
    let mut cache = BmCheckCache::Uninitialized;
    let mut input = c3_input();
    input.bm_check = true;
    input.bm_control = true;
    let mut c = cx(3, 0x4005, 500);
    let flags = acpi_processor_power_verify_c3(&mut c, &input, &mut cache);
    assert_eq!(flags, (true, true));
    assert_eq!(c.valid, 1);
    // A later CPU with different local flags reuses the cache.
    input.bm_check = false;
    input.bm_control = false;
    let mut c2 = cx(3, 0x4005, 500);
    let flags = acpi_processor_power_verify_c3(&mut c2, &input, &mut cache);
    assert_eq!(flags, (true, true));
    assert_eq!(c2.valid, 1);
}

#[test]
fn buggy_latency_sort() {
    let mut s = [AcpiProcessorCx::default(); 8];
    s[ACPI_STATE_C1] = cx(1, 0, 500);
    s[ACPI_STATE_C2] = cx(2, 0x4004, 50);
    let mut cache = BmCheckCache::Uninitialized;
    let working = acpi_processor_power_verify(&mut s, 8, &c3_input(), &mut cache, |_, _| {});
    assert_eq!(working, 2);
    // Latencies sorted ascending, types in place.
    assert_eq!(s[ACPI_STATE_C1].latency, 50);
    assert_eq!(s[ACPI_STATE_C2].latency, 500);
    assert_eq!(s[ACPI_STATE_C1].type_, 1);
    assert_eq!(s[ACPI_STATE_C2].type_, 2);
}

#[test]
fn latency_sort_keeps_invalid() {
    let mut arr = [cx(1, 0, 300), cx(2, 0x4004, 100), cx(3, 0x4005, 200)];
    arr[0].valid = 1;
    arr[1].valid = 1;
    arr[2].valid = 0;
    acpi_cst_latency_sort(&mut arr);
    // Invalid entries are skipped; 300 vs 100 swaps latencies.
    assert_eq!(arr[0].latency, 100);
    assert_eq!(arr[1].latency, 300);
    assert_eq!(arr[2].latency, 200);
}
