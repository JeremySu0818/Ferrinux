// SPDX-License-Identifier: GPL-2.0-only
//! M-B.5a host tests — arch/x86/kernel/e820.
//!
//! Two layers:
//! 1. Scenario-driven differential corpus (tools/oracle/e820/scenarios.txt,
//!    SHARED with the frozen-baseline C oracle): every scenario runs
//!    through this crate's implementation and emits a canonical dump;
//!    tools/oracle/e820/run.sh diffs it against the oracle's dump
//!    (real e820.c functions + real lib/sort.c compiled on the host).
//!    With FERRINUX_E820_DUMP set, the dump is written there (the runner
//!    uses this); without it, the test still runs (asserts sanity).
//! 2. Standalone invariant tests (QEMU-map identity, formatter literals,
//!    packed layout, skip/fallback semantics) — meaningful without the
//!    oracle.

use e820::*;
use std::env;
use std::fs;

// ---------------------------------------------------------------------------
// Scenario parsing (format documented in scenarios.txt header)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Append,
    Update,
    Setup,
    RangeAdd,
    UpdateRange,
    RemoveRange,
    Trim,
}

#[derive(Clone, Copy)]
struct Entry {
    addr: u64,
    size: u64,
    r#type: u32,
}

/// One trim-kind operation (M-B.5c): U = range_update(start, size, t1,
/// t2); D = range_remove(start, size, t1). Mirrors the oracle's
/// `struct trim_op` (tools/oracle/e820/oracle_main.c).
#[derive(Clone, Copy)]
struct TrimOp {
    start: u64,
    size: u64,
    t1: u64,
    t2: u64,
}

struct Scenario {
    name: String,
    kind: Kind,
    entries: Vec<Entry>,
    adds: Vec<Entry>,
    ops: Vec<TrimOp>,
    nr_override: Option<u32>,
    alt_mem_k: u32,
    ext_mem_k: u16,
}

/// Parse "0x..." hex or decimal; u64 range.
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
        let kw = it.next().unwrap();
        match kw {
            "S" => {
                if let Some(sc) = cur.take() {
                    out.push(sc);
                }
                let name = it.next().expect("scenario name").to_string();
                let kind = match it.next().expect("scenario kind") {
                    "append" => Kind::Append,
                    "update" => Kind::Update,
                    "setup" => Kind::Setup,
                    "rangeadd" => Kind::RangeAdd,
                    "updaterange" => Kind::UpdateRange,
                    "removerange" => Kind::RemoveRange,
                    "trim" => Kind::Trim,
                    other => panic!("line {}: unknown kind {}", lineno + 1, other),
                };
                assert!(it.next().is_none(), "line {}: trailing tokens", lineno + 1);
                cur = Some(Scenario {
                    name,
                    kind,
                    entries: Vec::new(),
                    adds: Vec::new(),
                    ops: Vec::new(),
                    nr_override: None,
                    alt_mem_k: 0,
                    ext_mem_k: 0,
                });
            }
            "E" | "A" => {
                let sc = cur.as_mut().expect("E/A before S");
                let e = Entry {
                    addr: parse_num(it.next().expect("addr")),
                    size: parse_num(it.next().expect("size")),
                    r#type: parse_num(it.next().expect("type")) as u32,
                };
                assert!(it.next().is_none(), "line {}: trailing tokens", lineno + 1);
                if kw == "E" {
                    sc.entries.push(e);
                } else {
                    sc.adds.push(e);
                }
            }
            "U" | "D" => {
                let sc = cur.as_mut().expect("U/D before S");
                let start = parse_num(it.next().expect("start"));
                let size = parse_num(it.next().expect("size"));
                let t1 = parse_num(it.next().expect("t1"));
                if kw == "U" {
                    let t2 = parse_num(it.next().expect("new_type"));
                    sc.ops.push(TrimOp {
                        start,
                        size,
                        t1,
                        t2,
                    });
                } else {
                    sc.ops.push(TrimOp {
                        start,
                        size,
                        t1,
                        t2: 0,
                    });
                }
                assert!(it.next().is_none(), "line {}: trailing tokens", lineno + 1);
            }
            "N" => {
                let sc = cur.as_mut().expect("N before S");
                sc.nr_override = Some(parse_num(it.next().expect("n")) as u32);
                assert!(it.next().is_none(), "line {}: trailing", lineno + 1);
            }
            "K" => {
                let sc = cur.as_mut().expect("K before S");
                sc.alt_mem_k = parse_num(it.next().expect("alt")) as u32;
                sc.ext_mem_k = parse_num(it.next().expect("ext")) as u16;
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

// ---------------------------------------------------------------------------
// Scenario execution → canonical dump
// ---------------------------------------------------------------------------

const TABLE_CAP: usize = E820_MAX_ENTRIES; // 320 under the reference defconfig

fn hexbytes(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push(char::from_digit((b >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((b & 0xf) as u32, 16).unwrap());
    }
    s
}

/// First entry (index within the first `boot_nr`) whose append-time
/// overflow predicate fires (start > end && size, wrapping u64) —
/// e820.c:465-466. Used to reconstruct dropped ranges exactly on the
/// Err(Overflow) path (the processed prefix is 0..this index).
fn overflow_index(boot: &[Entry], boot_nr: u32) -> Option<usize> {
    boot.iter().take(boot_nr as usize).position(|e| {
        let end = e.addr.wrapping_add(e.size).wrapping_sub(1);
        e.addr > end && e.size != 0
    })
}

fn format_msgs(ranges: &[(u64, u64)]) -> Vec<u8> {
    let mut buf = Vec::new();
    for &(addr, size) in ranges {
        let mut m = [0u8; TABLE_FULL_MSG_MAX];
        let n = format_table_full(addr, size, &mut m);
        buf.extend_from_slice(&m[..n]);
    }
    buf
}

fn run_scenario(sc: &Scenario, scratch: &mut UpdateScratch) -> String {
    let mut out = format!("S {}\n", sc.name);
    let mut table = [E820Entry {
        addr: 0,
        size: 0,
        r#type: 0,
    }; TABLE_CAP];
    let mut nr: u32 = 0;

    match sc.kind {
        Kind::Append => {
            let boot_nr = sc.nr_override.unwrap_or(sc.entries.len() as u32);
            let boot: Vec<E820Entry> = sc
                .entries
                .iter()
                .map(|e| E820Entry {
                    addr: e.addr,
                    size: e.size,
                    r#type: e.r#type,
                })
                .collect();
            let res = append_e820_table(&mut table, &mut nr, &boot, boot_nr);
            let (token, msgs) = match res {
                Ok(()) => {
                    // Adds are sequential from nr=0: dropped = boot[added..boot_nr].
                    let added = nr as usize;
                    let dropped: Vec<(u64, u64)> = boot[added..boot_nr as usize]
                        .iter()
                        .map(|e| (e.addr, e.size))
                        .collect();
                    ("ok".to_string(), format_msgs(&dropped))
                }
                Err(AppendError::NoEntries) => ("enoent".to_string(), Vec::new()),
                Err(AppendError::Overflow) => {
                    // Processed prefix = 0..overflow_index; dropped =
                    // boot[added..processed].
                    let i = overflow_index(&sc.entries, boot_nr).expect("overflow index");
                    let added = nr as usize;
                    let bootv: Vec<E820Entry> = sc
                        .entries
                        .iter()
                        .map(|e| E820Entry {
                            addr: e.addr,
                            size: e.size,
                            r#type: e.r#type,
                        })
                        .collect();
                    let dropped: Vec<(u64, u64)> =
                        bootv[added..i].iter().map(|e| (e.addr, e.size)).collect();
                    ("einval".to_string(), format_msgs(&dropped))
                }
            };
            out.push_str(&format!("R {}\n", token));
            if !msgs.is_empty() {
                out.push_str(&format!("M {}:{}\n", msgs.len(), hexbytes(&msgs)));
            }
        }
        Kind::Update => {
            let input_nr = sc.nr_override.unwrap_or(sc.entries.len() as u32);
            for (i, e) in sc.entries.iter().enumerate() {
                table[i] = E820Entry {
                    addr: e.addr,
                    size: e.size,
                    r#type: e.r#type,
                };
            }
            let outcome = update_table(&mut table, input_nr, scratch);
            let token = match outcome {
                UpdateOutcome::Skipped => {
                    // table untouched (baseline -1): nr stays the input
                    nr = input_nr;
                    "skipped"
                }
                UpdateOutcome::Done { new_nr } => {
                    nr = new_nr;
                    "done"
                }
            };
            out.push_str(&format!("R {}\n", token));
        }
        Kind::Setup => {
            let boot_nr = sc.nr_override.unwrap_or(sc.entries.len() as u32);
            let boot: Vec<E820Entry> = sc
                .entries
                .iter()
                .map(|e| E820Entry {
                    addr: e.addr,
                    size: e.size,
                    r#type: e.r#type,
                })
                .collect();
            let who = memory_setup_default(
                &mut table,
                &mut nr,
                &boot,
                boot_nr,
                sc.alt_mem_k,
                sc.ext_mem_k,
                scratch,
            );
            out.push_str("R ok\n");
            out.push_str(&format!("W {}\n", who));
        }
        Kind::RangeAdd => {
            let mut msgs = Vec::new();
            for a in &sc.adds {
                let e = E820Entry {
                    addr: a.addr,
                    size: a.size,
                    r#type: a.r#type,
                };
                if !range_add(&mut table, &mut nr, e.addr, e.size, e.r#type) {
                    let mut m = [0u8; TABLE_FULL_MSG_MAX];
                    let n = format_table_full(e.addr, e.size, &mut m);
                    msgs.extend_from_slice(&m[..n]);
                }
            }
            out.push_str("R done\n");
            if !msgs.is_empty() {
                out.push_str(&format!("M {}:{}\n", msgs.len(), hexbytes(&msgs)));
            }
        }
        // M-B.5c trim kinds: table = E lines, input nr = N (same setup as
        // Kind::Update), then the trim primitive(s). The oracle side runs
        // the SAME operations through the frozen e820.c/setup.c fragments
        // (global-wrapper entry points — semantics header in
        // scenarios.txt).
        Kind::UpdateRange | Kind::RemoveRange | Kind::Trim => {
            let input_nr = sc.nr_override.unwrap_or(sc.entries.len() as u32);
            for (i, e) in sc.entries.iter().enumerate() {
                table[i] = E820Entry {
                    addr: e.addr,
                    size: e.size,
                    r#type: e.r#type,
                };
            }
            nr = input_nr;
            match sc.kind {
                Kind::UpdateRange => {
                    // R = sum of the returned updated-byte counts (the
                    // oracle dumps the same sum from e820__range_update).
                    let mut total = 0u64;
                    for op in &sc.ops {
                        total += range_update(
                            &mut table,
                            &mut nr,
                            op.start,
                            op.size,
                            op.t1 as E820Type,
                            op.t2 as E820Type,
                        );
                    }
                    out.push_str(&format!("R {}\n", total));
                }
                Kind::RemoveRange => {
                    for op in &sc.ops {
                        range_remove(&mut table, &mut nr, op.start, op.size, op.t1 as E820Type);
                    }
                    out.push_str("R done\n");
                }
                _ => {
                    trim_bios_range(&mut table, &mut nr, scratch);
                    out.push_str("R done\n");
                }
            }
        }
    }

    out.push_str(&format!("N {}\n", nr));
    for e in table.iter().copied().take(nr as usize) {
        // Value-read the fields into locals: format! would otherwise
        // take REFERENCES to packed-struct fields (E0793 — packed
        // locals may be unaligned; value reads are fine).
        let (a, sz, t) = (e.addr, e.size, e.r#type);
        out.push_str(&format!("E {} {} {}\n", a, sz, t));
    }
    out
}

#[test]
fn scenario_corpus_differential_dump() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/oracle/e820/scenarios.txt"
    );
    let scenarios = parse_scenarios(path);
    assert!(!scenarios.is_empty(), "empty scenario corpus");

    // One scratch shared across scenarios — mirrors the baseline's
    // persistent __initdata statics (e820.c:304-307); persistence is
    // result-inert (every slot is written before read — sanitize.rs docs).
    let mut scratch = UpdateScratch::new();

    let mut dump = String::new();
    for sc in &scenarios {
        dump.push_str(&run_scenario(sc, &mut scratch));
    }

    // Sanity assertions independent of the oracle:
    // - the QEMU real-map update must be the IDENTITY (clean firmware map)
    let qemu_update = scenarios
        .iter()
        .find(|s| s.name == "qemu-real-map-update")
        .expect("qemu-real-map-update scenario");
    let d = run_scenario(qemu_update, &mut UpdateScratch::new());
    assert!(d.contains("R done\n"), "qemu map must sanitize: {}", d);
    assert_eq!(
        d.lines().filter(|l| l.starts_with("E ")).count(),
        9,
        "qemu map must stay 9 entries: {}",
        d
    );

    // M-B.5c: the golden page-0 trim must flip page 0 to RESERVED and
    // shrink the low RAM region to [0x1000, 0x9fc00) (boot-captured
    // fact: downstream physpages 524157; trim_tests.rs cross-checks the
    // page math).
    let trim_golden = scenarios
        .iter()
        .find(|s| s.name == "trim-golden-page0")
        .expect("trim-golden-page0 scenario");
    let d = run_scenario(trim_golden, &mut UpdateScratch::new());
    assert!(
        d.contains(&format!("E {} {} 2\n", 0u64, 0x1000u64)),
        "page-0 RESERVED missing: {}",
        d
    );
    assert!(
        d.contains(&format!("E {} {} 1\n", 0x1000u64, 0x9fc00u64 - 0x1000u64)),
        "low RAM [0x1000, 0x9fc00) missing: {}",
        d
    );

    if let Ok(p) = env::var("FERRINUX_E820_DUMP") {
        fs::write(&p, dump).unwrap_or_else(|e| panic!("write dump {}: {}", p, e));
    }
}

// ---------------------------------------------------------------------------
// Standalone invariant tests
// ---------------------------------------------------------------------------

#[test]
fn qemu_map_sanitize_identity() {
    // The golden map (tests/golden/reference-defconfig-boot.log lines
    // 11-24): sorted, non-overlapping, no adjacent same-type pair →
    // sanitize must be the identity. This is the host-side layer of the
    // QEMU-map differential (the boot-side layer is the M-B.3 protocol
    // capture regression).
    let raw = [
        (0x0u64, 0x9fc00u64, 1u32),
        (0x9fc00, 0x400, 2),
        (0xf0000, 0x10000, 2),
        (0x100000, 0x7fedf000, 1),
        (0x7ffdf000, 0x21000, 2),
        (0xb0000000, 0x10000000, 2),
        (0xfed1c000, 0x4000, 2),
        (0xfffc0000, 0x40000, 2),
        (0xfd00000000, 0x300000000, 2),
    ];
    let mut table = [E820Entry {
        addr: 0,
        size: 0,
        r#type: 0,
    }; E820_MAX_ENTRIES];
    let mut nr = 0u32;
    let boot: Vec<E820Entry> = raw
        .iter()
        .map(|&(a, s, t)| E820Entry {
            addr: a,
            size: s,
            r#type: t,
        })
        .collect();
    append_e820_table(&mut table, &mut nr, &boot, raw.len() as u32).unwrap();
    assert_eq!(nr, 9);
    let mut scratch = UpdateScratch::new();
    match update_table(&mut table, nr, &mut scratch) {
        UpdateOutcome::Done { new_nr } => assert_eq!(new_nr, 9, "identity sanitize"),
        other => panic!("expected Done, got {:?}", other),
    }
    for (i, &(a, s, t)) in raw.iter().enumerate() {
        assert_eq!(
            table[i],
            E820Entry {
                addr: a,
                size: s,
                r#type: t
            },
            "entry {} changed by sanitize",
            i
        );
    }
}

#[test]
fn table_full_message_literals() {
    // Hand-computed %#010llx expectations (width 10 = "0x" + min 8
    // digits, zero-padded; wider values print all digits).
    let mut buf = [0u8; TABLE_FULL_MSG_MAX];

    let n = format_table_full(0, 0, &mut buf);
    // end = 0 + 0 - 1 wraps to u64::MAX.
    assert_eq!(
        &buf[..n],
        b"E820 table full; ignoring [mem 0x00000000-0xffffffffffffffff]\n"
    );

    let n = format_table_full(1, 1, &mut buf);
    assert_eq!(
        &buf[..n],
        b"E820 table full; ignoring [mem 0x00000001-0x00000001]\n"
    );

    let n = format_table_full(0xfffffffffff00000, 0x2000, &mut buf);
    assert_eq!(
        &buf[..n],
        b"E820 table full; ignoring [mem 0xfffffffffff00000-0xfffffffffff01fff]\n"
    );

    // Width boundary: 8-digit value prints unpadded beyond the prefix;
    // 9-digit value exceeds width 10 → all digits.
    let n = format_table_full(0x12345678, 0, &mut buf);
    assert!(n < TABLE_FULL_MSG_MAX);
    assert_eq!(
        &buf[..n],
        b"E820 table full; ignoring [mem 0x12345678-0x12345677]\n"
    );
}

#[test]
fn packed_entry_layout() {
    // M-B.2 ABI lesson: the entry is the packed 20-byte uapi stride.
    assert_eq!(core::mem::size_of::<E820Entry>(), 20);
    assert_eq!(core::mem::align_of::<E820Entry>(), 1);
    assert_eq!(E820_MAX_ENTRIES, 320); // 128 + 3*64 (defconfig NODES_SHIFT=6)
    assert_eq!(E820_MAX_ENTRIES_ZEROPAGE, 128);
}

#[test]
fn update_skips_single_entry_untouched() {
    let mut table = [E820Entry {
        addr: 0,
        size: 0,
        r#type: 0,
    }; E820_MAX_ENTRIES];
    table[0] = E820Entry {
        addr: 0x100000,
        size: 0x100000,
        r#type: 1,
    };
    let mut scratch = UpdateScratch::new();
    assert_eq!(
        update_table(&mut table, 1, &mut scratch),
        UpdateOutcome::Skipped
    );
    // nr < 2 → table untouched.
    assert_eq!(
        table[0],
        E820Entry {
            addr: 0x100000,
            size: 0x100000,
            r#type: 1
        }
    );
}

#[test]
fn fallback_map_values() {
    let mut table = [E820Entry {
        addr: 0,
        size: 0,
        r#type: 0,
    }; E820_MAX_ENTRIES];
    let mut nr = 5u32; // nonzero on entry: fallback must reset (e820.c:1253)
    let who = build_fallback_map(&mut table, &mut nr, 512, 640);
    assert_eq!(who, "BIOS-88"); // alt < ext → ext_mem_k wins
    assert_eq!(nr, 2);
    assert_eq!(
        table[0],
        E820Entry {
            addr: 0,
            size: 0x9f000,
            r#type: 1
        }
    );
    assert_eq!(
        table[1],
        E820Entry {
            addr: 0x100000,
            size: 640u64 << 10,
            r#type: 1
        }
    );

    let who = build_fallback_map(&mut table, &mut nr, 640, 512);
    assert_eq!(who, "BIOS-e801"); // alt > ext → alt_mem_k
    let sz = table[1].size; // copy out: packed-field references are unaligned
    assert_eq!(sz, 640u64 << 10);

    let who = build_fallback_map(&mut table, &mut nr, 640, 640);
    assert_eq!(who, "BIOS-e801"); // equal → else branch
    let sz = table[1].size;
    assert_eq!(sz, 640u64 << 10);
}

#[test]
fn append_error_classes() {
    let mut table = [E820Entry {
        addr: 0,
        size: 0,
        r#type: 0,
    }; E820_MAX_ENTRIES];
    let mut nr = 0u32;
    // nr == 0 → -ENOENT mirror.
    assert_eq!(
        append_e820_table(&mut table, &mut nr, &[], 0),
        Err(AppendError::NoEntries)
    );
    // Overflow entry → -EINVAL, remaining ignored (e820.c:465-466).
    let boot = [
        E820Entry {
            addr: 0x100000,
            size: 0x1000,
            r#type: 1,
        },
        E820Entry {
            addr: u64::MAX - 1,
            size: 4,
            r#type: 2,
        }, // wraps
        E820Entry {
            addr: 0x300000,
            size: 0x1000,
            r#type: 1,
        },
    ];
    assert_eq!(
        append_e820_table(&mut table, &mut nr, &boot, 3),
        Err(AppendError::Overflow)
    );
    assert_eq!(nr, 1); // only the pre-overflow entry landed
    assert_eq!(table[0], boot[0]);
}
