// SPDX-License-Identifier: GPL-2.0-only
//! M-B.5b host tests — rust/arch/x86/kernel/bootparam (sanitize_boot_params mirror).
//!
//! Two layers (same pattern as rust/arch/x86/kernel/e820):
//! 1. Scenario-driven differential corpus
//!    (tools/oracle/bootparam/scenarios.txt, SHARED with the C oracle
//!    that runs the REAL frozen-tree sanitize_boot_params on the REAL
//!    struct boot_params): full 4096-byte hex dump per scenario,
//!    byte-compared (tools/oracle/bootparam/run.sh). With
//!    FERRINUX_BOOTPARAM_DUMP set, the dump is written there.
//! 2. Standalone invariant tests (preserve-table audit vs the design
//!    note's tabulated offsets, gate semantics, idempotence, field-level
//!    spot checks).

use bootparam::*;
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Scenario parsing (grammar: scenarios.txt header)
// ---------------------------------------------------------------------------

struct Scenario {
    name: String,
    mul: u64,
    add: u64,
    sentinel: u8,
}

fn parse_num(s: &str) -> u64 {
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(h, 16).expect("hex parse")
    } else {
        s.parse::<u64>().expect("decimal parse")
    }
}

fn parse_scenarios(path: &str) -> Vec<Scenario> {
    let text = fs::read_to_string(path).expect("read scenarios.txt");
    let mut out: Vec<Scenario> = Vec::new();
    let mut cur: Option<Scenario> = None;
    for (lineno, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        match it.next().unwrap() {
            "S" => {
                if let Some(sc) = cur.take() {
                    out.push(sc);
                }
                cur = Some(Scenario {
                    name: it.next().expect("scenario name").to_string(),
                    mul: 31, // defaults (scenarios.txt header)
                    add: 17,
                    sentinel: 0xff,
                });
            }
            "F" => {
                let sc = cur.as_mut().expect("F before S");
                sc.mul = parse_num(it.next().expect("mul"));
                sc.add = parse_num(it.next().expect("add"));
                assert!(it.next().is_none(), "line {}: trailing", lineno + 1);
            }
            "V" => {
                let sc = cur.as_mut().expect("V before S");
                sc.sentinel = parse_num(it.next().expect("val")) as u8;
                assert!(it.next().is_none(), "line {}: trailing", lineno + 1);
            }
            other => panic!("line {}: unknown keyword {}", lineno + 1, other),
        }
    }
    if let Some(sc) = cur {
        out.push(sc);
    }
    out
}

/// Fill byte i: (i*mul + add) & 0xff with wrapping 64-bit arithmetic —
/// identical to the oracle's C expression `j * sc->mul + sc->add`
/// (size_t × unsigned → 64-bit wrapping; see oracle_main.c).
fn fill_byte(i: usize, mul: u64, add: u64) -> u8 {
    ((i as u64).wrapping_mul(mul).wrapping_add(add) & 0xff) as u8
}

fn run_scenario(sc: &Scenario) -> String {
    let mut bp = [0u8; BOOT_PARAMS_SIZE];
    for i in 0..BOOT_PARAMS_SIZE {
        bp[i] = fill_byte(i, sc.mul, sc.add);
    }
    bp[SENTINEL_OFFSET] = sc.sentinel;

    sanitize(&mut bp);

    let mut out = format!("S {}\nB ", sc.name);
    for b in bp {
        out.push_str(&format!("{:02x}", b));
    }
    out.push('\n');
    out
}

#[test]
fn sanitize_scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/oracle/bootparam/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc));
    }

    // Sanity independent of the oracle: the sentinel-0 scenario must be
    // a no-op (buffer returned unchanged). NOTE: the sentinel byte must
    // be set to the scenario's value — the fill pattern alone leaves a
    // nonzero byte at 0x1ef (fill_byte(0x1ef, 31, 17) == 0x02), which
    // would (correctly) fire the gate.
    let noop = scenarios
        .iter()
        .find(|s| s.name == "pattern-sentinel-zero-noop")
        .expect("noop scenario");
    let mut bp = [0u8; BOOT_PARAMS_SIZE];
    for i in 0..BOOT_PARAMS_SIZE {
        bp[i] = fill_byte(i, noop.mul, noop.add);
    }
    bp[SENTINEL_OFFSET] = noop.sentinel; // == 0 for this scenario
    let before = bp;
    sanitize(&mut bp);
    assert_eq!(bp, before, "sentinel==0 must be a no-op");

    if let Ok(p) = env::var("FERRINUX_BOOTPARAM_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}

// ---------------------------------------------------------------------------
// Standalone invariant tests
// ---------------------------------------------------------------------------

#[test]
fn preserve_table_audit() {
    // The design note's tabulated offsets/sizes (x86-memory-slice.md
    // §3.1, derived from bootparam.h:117-163 + struct definitions). The
    // oracle differential is the release-grade check against the real
    // offsetof/sizeof; this test pins the table literal itself.
    let expected: [(usize, usize); 20] = [
        (0x000, 64),   // screen_info
        (0x040, 20),   // apm_bios_info
        (0x058, 8),    // tboot_addr
        (0x060, 16),   // ist_info
        (0x080, 16),   // hd0_info
        (0x090, 16),   // hd1_info
        (0x0a0, 16),   // sys_desc_table
        (0x0b0, 16),   // olpc_ofw_header
        (0x1c0, 32),   // efi_info
        (0x1e0, 4),    // alt_mem_k
        (0x1e4, 4),    // scratch
        (0x1e8, 1),    // e820_entries
        (0x1e9, 1),    // eddbuf_entries
        (0x1ea, 1),    // edd_mbr_sig_buf_entries
        (0x290, 64),   // edd_mbr_sig_buffer
        (0x1ec, 1),    // secure_boot
        (0x1f1, 123),  // hdr
        (0x2d0, 2560), // e820_table
        (0xd00, 492),  // eddbuf
        (0x13c, 4),    // cc_blob_address
    ];
    assert_eq!(PRESERVE_LIST, expected);
    assert_eq!(BOOT_PARAMS_SIZE, 0x1000);
    assert_eq!(SENTINEL_OFFSET, 0x1ef);
}

#[test]
fn idempotence_sentinel_cleared() {
    // bootparam_utils.h: the sentinel (0x1ef) is NOT preserved, so the
    // first pass zeroes it and every later pass no-ops (the baseline
    // calls sanitize at head64.c:206 + misc.c:422 + pgtable_64.c:110).
    let mut bp = [0xa5u8; BOOT_PARAMS_SIZE];
    bp[SENTINEL_OFFSET] = 0xff;
    sanitize(&mut bp);
    assert_eq!(bp[SENTINEL_OFFSET], 0, "sentinel must be zeroed");
    let once = bp;
    sanitize(&mut bp);
    assert_eq!(bp, once, "second pass must be a no-op");
}

#[test]
fn field_level_spot_checks() {
    // Garbage fill + sentinel: preserved fields keep their values,
    // non-preserved fields zero. Spot-checks across the layout
    // (design note §3.1 consequences: kbd_status, acpi_rsdp_addr,
    // ext_ramdisk_*, ext_cmd_line_ptr are NOT preserved).
    let mut bp = [0u8; BOOT_PARAMS_SIZE];
    for i in 0..BOOT_PARAMS_SIZE {
        bp[i] = fill_byte(i, 31, 17);
    }
    bp[SENTINEL_OFFSET] = 0xff;
    sanitize(&mut bp);

    // preserved ranges keep the fill pattern:
    assert_eq!(&bp[0x000..0x040], &{
        let mut t = [0u8; 64];
        for i in 0..64 { t[i] = fill_byte(i, 31, 17); }
        t
    }[..], "screen_info preserved");
    assert_eq!(bp[0x1e0], fill_byte(0x1e0, 31, 17), "alt_mem_k preserved");
    assert_eq!(bp[0x1e8], fill_byte(0x1e8, 31, 17), "e820_entries preserved");
    assert_eq!(bp[0x1f1], fill_byte(0x1f1, 31, 17), "hdr start preserved");
    assert_eq!(bp[0x26b], fill_byte(0x26b, 31, 17), "hdr end preserved");
    assert_eq!(bp[0x2d0], fill_byte(0x2d0, 31, 17), "e820_table start preserved");
    assert_eq!(bp[0xccc], fill_byte(0xccc, 31, 17), "e820_table end preserved");
    assert_eq!(bp[0xdd7], fill_byte(0xdd7, 31, 17), "eddbuf end preserved");
    assert_eq!(bp[0x13c], fill_byte(0x13c, 31, 17), "cc_blob_address preserved");

    // non-preserved fields zeroed (the recorded consequences):
    assert_eq!(bp[0x1eb], 0, "kbd_status NOT preserved -> zeroed");
    assert_eq!(bp[0x070], 0, "acpi_rsdp_addr NOT preserved -> zeroed");
    assert_eq!(bp[0x0c0], 0, "ext_ramdisk_image NOT preserved -> zeroed");
    assert_eq!(bp[0x0c4], 0, "ext_ramdisk_size NOT preserved -> zeroed");
    assert_eq!(bp[0x0c8], 0, "ext_cmd_line_ptr NOT preserved -> zeroed");
    assert_eq!(bp[SENTINEL_OFFSET], 0, "sentinel zeroed");
    assert_eq!(bp[0x078], 0, "_pad3 zeroed");
    // (edid_info 0x140..0x1c0 is also NOT preserved — covered by the
    // dedicated edid_info_not_preserved test below.)
}

#[test]
fn edid_info_not_preserved() {
    // edid_info (0x140..0x1c0) is NOT in to_save[] (bootparam_utils.h:
    // 60-80) — a wrong preserve table that included it would fail here.
    let mut bp = [0u8; BOOT_PARAMS_SIZE];
    for i in 0..BOOT_PARAMS_SIZE {
        bp[i] = fill_byte(i, 31, 17);
    }
    bp[SENTINEL_OFFSET] = 0xff;
    sanitize(&mut bp);
    for i in 0x140..0x1c0 {
        assert_eq!(bp[i], 0, "edid_info byte {:#x} must be zeroed", i);
    }
}