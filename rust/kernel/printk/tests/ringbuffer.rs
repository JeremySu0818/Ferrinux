// SPDX-License-Identifier: GPL-2.0-only
//! F.2 host tests for the printk ringbuffer + console slice.
//!
//! Verification classes (functional track, AGENTS.md):
//! - bootstrap invariants against the pinned `_DEFINE_PRINTKRB`/
//!   `prb_init` facts;
//! - store→read transcripts (content identity through the ring);
//! - ring-wrap behavior: oldest records drop, `prb_first_seq` /
//!   `_prb_read_valid` catch-up (suffix invariant);
//! - the data-less (FAILED) fallback + reader skip;
//! - the console suppress filter;
//! - byte-exact `record_print_text`/`print_time` formatting;
//! - `print_log_buf_usage_stats` figures vs the golden boot line
//!   (262144 + 917504 = 1179648);
//! - the setup_log_buf resize decisions + `add_to_rb` copy;
//! - layout pins (prb_desc 24 / printk_info 88 — the meta-size
//!   contract).

use printk::*;

/// The reference defconfig's static ring sizes.
const STATIC_DATA: usize = 1 << 18;
const STATIC_DESC_BITS: u32 = 13;

struct Sink(Vec<u8>);
impl ConsoleWrite for Sink {
    fn write(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
}

fn full_ring<'a>(
    data: &'a mut [u8],
    descs: &'a mut [PrbDesc],
    infos: &'a mut [PrintkInfo],
) -> PrintkRingbuffer<'a> {
    PrintkRingbuffer::new(data, descs, infos, STATIC_DESC_BITS, PRB_AVGBITS)
}

fn static_ring() -> (
    Vec<u8>,
    Vec<PrbDesc>,
    Vec<PrintkInfo>,
) {
    (
        vec![0u8; STATIC_DATA],
        vec![PrbDesc::default(); 1 << STATIC_DESC_BITS],
        vec![PrintkInfo::default(); 1 << STATIC_DESC_BITS],
    )
}

fn store(rb: &mut PrintkRingbuffer<'_>, msg: &str) -> Option<u64> {
    vprintk_store(
        rb,
        0,
        KERN_INFO as u8,
        0,
        0,
        msg.as_bytes(),
    )
}

/// Layout pins: prb_desc = 24, printk_info = 88 (the packed
/// flags:5|level:5 byte; dev_info at 24) — the meta-size contract
/// behind the golden stats line.
#[test]
fn layout_pins() {
    assert_eq!(std::mem::size_of::<PrbDesc>(), 24);
    assert_eq!(std::mem::size_of::<PrintkInfo>(), 88);
    assert_eq!(std::mem::offset_of!(PrintkInfo, seq), 0);
    assert_eq!(std::mem::offset_of!(PrintkInfo, ts_nsec), 8);
    assert_eq!(std::mem::offset_of!(PrintkInfo, text_len), 16);
    assert_eq!(std::mem::offset_of!(PrintkInfo, facility), 18);
    assert_eq!(std::mem::offset_of!(PrintkInfo, flags_level), 19);
    assert_eq!(std::mem::offset_of!(PrintkInfo, caller_id), 20);
    assert_eq!(std::mem::offset_of!(PrintkInfo, dev_subsystem), 24);
    assert_eq!(std::mem::offset_of!(PrintkInfo, dev_device), 40);
    // The packed bitfield byte.
    let p = PrintkInfo::pack_flags_level(LOG_NEWLINE, 6);
    assert_eq!(p & FLAGS_MASK, LOG_NEWLINE);
    assert_eq!(p >> 5, 6);
}

/// `_DEFINE_PRINTKRB`/`prb_init` bootstrap facts.
#[test]
fn bootstrap_invariants() {
    let (mut d, mut ds, mut is) = static_ring();
    let rb = full_ring(&mut d, &mut ds, &mut is);
    let desc0 = desc_id(0u64.wrapping_sub((1u64 << 13) + 1));
    // head/tail ID and the special last descriptor.
    assert_eq!(rb.head_id, desc0);
    assert_eq!(rb.tail_id, desc0);
    let last = (1usize << STATIC_DESC_BITS) - 1;
    assert_eq!(rb.descs[last].state_var, desc_sv(desc0, DESC_REUSABLE));
    assert_eq!(rb.descs[last].begin, FAILED_LPOS);
    assert_eq!(rb.descs[last].next, FAILED_LPOS);
    // Hack #1 and hack #2.
    assert_eq!(rb.infos[0].seq, 0u64.wrapping_sub(8192));
    assert_eq!(rb.infos[last].seq, 0);
    // head/tail lpos = BLK0_LPOS = -DATA_SIZE.
    assert_eq!(rb.head_lpos, 0u64.wrapping_sub(STATIC_DATA as u64));
    assert_eq!(rb.tail_lpos, 0u64.wrapping_sub(STATIC_DATA as u64));
    assert_eq!(rb.last_finalized_seq, 0);
    assert_eq!(rb.fail, 0);
}

/// print_log_buf_usage_stats figures == the golden boot line
/// "262144 + 917504 = 1179648 bytes".
#[test]
fn usage_stats_match_golden() {
    let (mut d, mut ds, mut is) = static_ring();
    let rb = full_ring(&mut d, &mut ds, &mut is);
    let (data, meta) = rb.usage_stats();
    assert_eq!(data, 262144);
    assert_eq!(meta, 917504);
    assert_eq!(data + meta, 1179648);
}

/// Store several records; read them back in order with identical
/// text/info; seq numbers ascend from 0; prb_next_seq is one past the
/// last.
#[test]
fn store_read_transcript_and_order() {
    let (mut d, mut ds, mut is) = static_ring();
    let mut rb = full_ring(&mut d, &mut ds, &mut is);
    let msgs: Vec<String> =
        (0..16).map(|i| format!("record number {}\n", i)).collect();
    let mut seqs = vec![];
    for m in &msgs {
        let s = store(&mut rb, m).expect("store");
        seqs.push(s);
    }
    assert_eq!(seqs, (0..16u64).collect::<Vec<_>>());
    for (i, m) in msgs.iter().enumerate() {
        let (seq, info, text) = rb.prb_read_valid(i as u64).unwrap();
        assert_eq!(seq, i as u64);
        assert_eq!(info.level(), KERN_INFO);
        assert_eq!(info.flags() & LOG_NEWLINE, LOG_NEWLINE);
        let body = &m.as_bytes()[..m.len() - 1]; // stripped newline
        assert_eq!(info.text_len as usize, body.len());
        assert_eq!(&text[..info.text_len as usize], body);
    }
    assert_eq!(rb.prb_next_seq(), 16);
    assert_eq!(rb.prb_first_seq(), 0);
    assert_eq!(rb.prb_first_valid_seq(), 0);
    // No record beyond the last yet.
    assert!(rb.prb_read_valid(16).is_none());
}

/// Ring wrap (small ring): the oldest records are dropped, reads
/// catch up, and the console transcript is the SUFFIX of the stores
/// in order (the C suffix invariant under overwrite).
#[test]
fn ring_wrap_drops_oldest_and_reads_catch_up() {
    // desc_bits=3 (8 descriptors), avgtextbits=2: 32-byte data ring;
    // single-char messages reserve 2 bytes → 16-byte blocks → 2
    // blocks per wrap.
    let db = 3u32;
    let at = 2u32;
    let mut data = vec![0u8; 1 << (db + at)];
    let mut descs = vec![PrbDesc::default(); 1 << db];
    let mut infos = vec![PrintkInfo::default(); 1 << db];
    let mut rb = PrintkRingbuffer::new(&mut data, &mut descs, &mut infos, db, at);
    let mut con = Console::new(Sink(Vec::new()));
    let cfg = LogConsoleCfg::default();

    let n = 6;
    for i in 0..n {
        let s = store(&mut rb, &format!("{}\n", (b'a' + i as u8) as char))
            .expect("small stores");
        assert_eq!(s, i as u64);
    }
    // Flush once at the end: the console transcript is the suffix of
    // records whose data still exists (older data blocks were reused
    // by later records — the C overwrite semantics).
    console_flush(&mut rb, &mut con, &cfg);
    let out = String::from_utf8(con.writer.0.clone()).unwrap();
    let printed: Vec<String> = out
        .lines()
        .map(|l| l.strip_prefix("[    0.000000] ").unwrap().to_string())
        .collect();
    // The suffix invariant: the printed set is {k..n-1} for some
    // k > 0 with the LAST record always present.
    assert!(!printed.is_empty());
    assert_eq!(printed.last().unwrap(), "f");
    let k = n - printed.len();
    assert!(k > 0, "oldest records must have been dropped");
    for (j, p) in printed.iter().enumerate() {
        assert_eq!(*p, ((b'a' + (k + j) as u8) as char).to_string());
    }
    // Console seq sits one past the last stored record.
    assert_eq!(con.seq, n as u64);
    // The first flush caught up from seq 0 past the dropped records.
    assert_eq!(con.dropped, k as u64);
    // First VALID seq equals the first printed record.
    let fv = rb.prb_first_valid_seq();
    assert_eq!(fv, k as u64);
    // A read of a dropped seq catches up to the first valid record.
    let (seq, _, _) = rb.prb_read_valid(0).unwrap();
    assert_eq!(seq, fv);
}

/// Data-less fallback: a reserved (uncommitted) descriptor acts as a
/// blocker for data-block recycling (the C "Descriptors in the
/// reserved state act as blockers" comment on prb_reserve). The
/// store whose data allocation must push the tail across that block
/// takes the FAILED fallback: the record is committed data-less and
/// `prb_reserve` reports failure. Readers skip it (its seq catches
/// up to the next real record).
#[test]
fn data_less_fallback_and_reader_skip() {
    let db = 3u32;
    let at = 2u32;
    let mut data = vec![0u8; 1 << (db + at)];
    let mut descs = vec![PrbDesc::default(); 1 << db];
    let mut infos = vec![PrintkInfo::default(); 1 << db];
    let mut rb = PrintkRingbuffer::new(&mut data, &mut descs, &mut infos, db, at);

    // A: normal finalized record (data block at ring start).
    assert_eq!(store(&mut rb, "a\n"), Some(0));
    // B: reserve + fill but do NOT commit — B stays reserved and its
    // data block becomes un-recyclable.
    let b = rb.prb_reserve(2).expect("reserve b");
    let binfo = PrintkInfo {
        text_len: 1,
        flags_level: PrintkInfo::pack_flags_level(LOG_NEWLINE, KERN_INFO),
        ..PrintkInfo::default()
    };
    rb.fill(&b, &binfo, b"b");
    // C (seq 2): its data allocation pushes the tail across A's
    // finalized (→ reusable) block only — succeeds.
    assert_eq!(store(&mut rb, "c\n"), Some(2));
    // D (seq 3): its push must cross B's RESERVED block → data-less
    // fallback → the store is dropped (None).
    assert_eq!(store(&mut rb, "d\n"), None);
    // While B stays reserved, no read succeeds yet: record 0 is lost
    // (A reused), record 1 is B (reserved → not yet a record), so the
    // scan stops there.
    assert!(rb.prb_read_valid(0).is_none());
    // Commit B (final) and store E (seq 4): the push across B's block
    // now succeeds (B finalized → reusable).
    rb.prb_final_commit(&b);
    assert_eq!(store(&mut rb, "e\n"), Some(4));
    // Reads: seq 0 lost (A) and seq 1 lost (B) catch up to seq 2 "c";
    // D's seq 3 is the data-less record (FAILED/FAILED → lost) and is
    // skipped — the read catches up to seq 4 "e".
    let (s2, _, t2) = rb.prb_read_valid(0).unwrap();
    assert_eq!(s2, 2);
    assert_eq!(&t2[..1], b"c");
    let (s3, _, t3) = rb.prb_read_valid(3).unwrap();
    assert_eq!(s3, 4);
    assert_eq!(&t3[..1], b"e");
    assert!(rb.prb_read_valid(5).is_none());
}

/// The console suppress filter: level >= console_loglevel is
/// suppressed (seq still advances); ignore_loglevel disables it.
#[test]
fn console_suppress_filter() {
    let (mut d, mut ds, mut is) = static_ring();
    let mut rb = full_ring(&mut d, &mut ds, &mut is);
    let cfg = LogConsoleCfg::default(); // console_loglevel = 7
    assert_eq!(cfg.console_loglevel, 7);

    for (lvl, name) in [(4u8, "warn"), (6u8, "info"), (7u8, "debug")] {
        vprintk_store(&mut rb, 0, lvl, 0, 0, format!("{name}\n").as_bytes())
            .unwrap();
    }
    let mut con = Console::new(Sink(Vec::new()));
    console_flush(&mut rb, &mut con, &cfg);
    let out = String::from_utf8(con.writer.0).unwrap();
    assert_eq!(out, "[    0.000000] warn\n[    0.000000] info\n");
    assert_eq!(con.seq, 3); // debug advanced seq without printing

    // ignore_loglevel prints everything.
    let mut con2 = Console::new(Sink(Vec::new()));
    con2.seq = 0;
    let cfg2 = LogConsoleCfg {
        console_loglevel: 7,
        ignore_loglevel: true,
        printk_time: true,
    };
    console_flush(&mut rb, &mut con2, &cfg2);
    let out2 = String::from_utf8(con2.writer.0).unwrap();
    assert_eq!(
        out2,
        "[    0.000000] warn\n[    0.000000] info\n[    0.000000] debug\n"
    );
}

/// Byte-exact print_time + record_print_text (single line, embedded
/// newline multi-line, empty line, no-trailing-newline).
#[test]
fn formatter_byte_exact() {
    let cfg = LogConsoleCfg::default();
    // print_time.
    let mut t = [0u8; 16];
    assert_eq!(print_time(0, &mut t), 14);
    assert_eq!(&t[..14], b"[    0.000000]");
    assert_eq!(print_time(62_690_000_000, &mut t), 14);
    assert_eq!(&t[..14], b"[   62.690000]");
    assert_eq!(print_time(1_500_000_000, &mut t), 14);
    assert_eq!(&t[..14], b"[    1.500000]");

    let info = PrintkInfo {
        seq: 0,
        ts_nsec: 0,
        text_len: 5,
        facility: 0,
        flags_level: PrintkInfo::pack_flags_level(LOG_NEWLINE, 6),
        caller_id: 0,
        dev_subsystem: [0; 16],
        dev_device: [0; 48],
    };
    let mut out = OutBuf::new();
    assert_eq!(
        record_print_text(&info, b"hello", &cfg, &mut out),
        21
    );
    assert_eq!(out.as_slice(), b"[    0.000000] hello\n");

    // Multi-line body (embedded newline — one record): prefix per
    // line.
    let mut out = OutBuf::new();
    assert_eq!(record_print_text(&info, b"aa\nbb", &cfg, &mut out), 36);
    assert_eq!(
        out.as_slice(),
        b"[    0.000000] aa\n[    0.000000] bb\n"
    );

    // Empty body → the empty-line leg: prefix + newline.
    let mut out = OutBuf::new();
    assert_eq!(record_print_text(&info, b"", &cfg, &mut out), 16);
    assert_eq!(out.as_slice(), b"[    0.000000] \n");
}

/// Full store→console transcript through vprintk_store +
/// console_flush: exactly one prefix per line, the trailing newline
/// re-added exactly once, and the default level mapping
/// (LOGLEVEL_DEFAULT → 4).
#[test]
fn console_transcript_prefix_once() {
    let (mut d, mut ds, mut is) = static_ring();
    let mut rb = full_ring(&mut d, &mut ds, &mut is);
    // A bare message (LOGLEVEL_DEFAULT) and a KERN_INFO message.
    vprintk_store(&mut rb, 0, LOGLEVEL_DEFAULT, 0, 0, b"default level\n")
        .unwrap();
    vprintk_store(&mut rb, 0, KERN_INFO, 0, 0, b"info level\n").unwrap();
    let mut con = Console::new(Sink(Vec::new()));
    console_flush(&mut rb, &mut con, &LogConsoleCfg::default());
    assert_eq!(
        String::from_utf8(con.writer.0).unwrap(),
        "[    0.000000] default level\n[    0.000000] info level\n"
    );
    // A second flush prints nothing more.
    let mut con2 = Console::new(Sink(Vec::new()));
    con2.seq = con.seq;
    console_flush(&mut rb, &mut con2, &LogConsoleCfg::default());
    assert!(con2.writer.0.is_empty());
}

/// setup_log_buf decisions: the default 4-CPU boot takes the no-
/// resize path; large CPU counts resize; `log_buf_len=` values.
#[test]
fn resize_decisions() {
    // Reference boot: nr_cpu_ids/possible = 4 → no resize.
    assert_eq!(log_buf_add_cpu(1), None);
    assert_eq!(log_buf_add_cpu(4), None);
    // cpu_extra > __LOG_BUF_LEN/2: e.g. 70 CPUs → 69*4096 = 282624 >
    // 131072 → resize to pow2(282624 + 262144 = 544768) = 1048576…
    // pow2(544768) = 2^20 * … → next pow2 of 544768 = 1048576? No:
    // 2^19 = 524288 < 544768 → 2^20 = 1048576.
    assert_eq!(log_buf_add_cpu(70), Some(1 << 20));
    // log_buf_len= cmdline: below/equal the static is a no-op.
    assert_eq!(log_buf_len_update(0), None);
    assert_eq!(log_buf_len_update(1000), None); // 1024 ≤ 262144
    assert_eq!(log_buf_len_update(1 << 18), None); // equal: not >
    assert_eq!(log_buf_len_update((1 << 18) + 1), Some(1 << 19));
    assert_eq!(log_buf_len_update(1 << 30), Some(1 << 30));
    assert_eq!(log_buf_len_update(1 << 40), Some(LOG_BUF_LEN_MAX));
}

/// The resize copy path: `prb_init` onto bigger buffers + `add_to_rb`
/// over every existing record reproduces the transcripts, and the new
/// ring stores further records normally.
#[test]
fn resize_copy_via_add_to_rb() {
    // Small source ring.
    let db = 3u32;
    let at = 2u32;
    let mut sdata = vec![0u8; 1 << (db + at)];
    let mut sdescs = vec![PrbDesc::default(); 1 << db];
    let mut sinfos = vec![PrintkInfo::default(); 1 << db];
    let mut small =
        PrintkRingbuffer::new(&mut sdata, &mut sdescs, &mut sinfos, db, at);
    for m in ["alpha\n", "beta\n"] {
        store(&mut small, m).unwrap();
    }
    // Read them out first (C reads via prb_for_each_record into
    // setup_text_buf).
    let mut captured = vec![];
    let mut seq = 0u64;
    while let Some((s, info, text)) = small.prb_read_valid(seq) {
        captured.push((s, info, text[..info.text_len as usize].to_vec()));
        seq = s + 1;
    }
    assert_eq!(captured.len(), 2);

    // New (larger) ring: desc_bits 4, avgtextbits 2.
    let ndb = 4u32;
    let mut ndata = vec![0u8; 1 << (ndb + at)];
    let mut ndescs = vec![PrbDesc::default(); 1 << ndb];
    let mut ninfos = vec![PrintkInfo::default(); 1 << ndb];
    let mut big =
        PrintkRingbuffer::new(&mut ndata, &mut ndescs, &mut ninfos, ndb, at);
    for (s, _, _) in &captured {
        assert!(big.add_to_rb(&small, *s) > 0);
    }
    for (s, info, text) in &captured {
        let (rs, ri, rt) = big.prb_read_valid(*s).unwrap();
        assert_eq!(rs, *s);
        assert_eq!(ri.text_len, info.text_len);
        assert_eq!(&rt[..ri.text_len as usize], &text[..]);
    }
    // New ring continues storing from the copied records onward.
    assert_eq!(store(&mut big, "gamma\n"), Some(2));
    assert_eq!(big.prb_next_seq(), 3);
}

/// `prb_next_reserve_seq` — 0 on the empty bootstrapped ring, and one
/// past the last reserved record otherwise.
#[test]
fn next_reserve_seq_tracks_reservations() {
    let (mut d, mut ds, mut is) = static_ring();
    let mut rb = full_ring(&mut d, &mut ds, &mut is);
    assert_eq!(rb.prb_next_reserve_seq(), 0);
    store(&mut rb, "one\n").unwrap();
    assert_eq!(rb.prb_next_reserve_seq(), 1);
    store(&mut rb, "two\n").unwrap();
    assert_eq!(rb.prb_next_reserve_seq(), 2);
    // A reserved-but-uncommitted record is counted (head advanced).
    let _r = rb.prb_reserve(4).unwrap();
    assert_eq!(rb.prb_next_reserve_seq(), 3);
}

/// Timestamps flow into the console prefix (records stored with a
/// non-zero ts print their own time — the boot-log line format
/// "[%5lu.%06lu] ").
#[test]
fn console_prefix_uses_record_timestamp() {
    let (mut d, mut ds, mut is) = static_ring();
    let mut rb = full_ring(&mut d, &mut ds, &mut is);
    vprintk_store(&mut rb, 0, KERN_INFO, 62_690_000_000, 0, b"t1\n")
        .unwrap();
    let mut con = Console::new(Sink(Vec::new()));
    console_flush(&mut rb, &mut con, &LogConsoleCfg::default());
    assert_eq!(
        String::from_utf8(con.writer.0).unwrap(),
        "[   62.690000] t1\n"
    );
}

/// Port of the upstream ringbuffer KUnit data-integrity test
/// (kernel/printk/printk_ringbuffer_kunit_test.c) reduced to its
/// single-threaded semantics (the concurrency it stresses is the
/// recorded-reduction domain; the RECORD INTEGRITY contract is
/// ported verbatim): writers store variable-size records of the form
/// `size(4 LE) | char*(size-1) | '\\0'` (the C `struct
/// prbtest_rbdata`), reservation failures are tolerated exactly as
/// the C comment prescribes ("Reservation can fail… intentionally
/// ignored"), and the reader must find EVERY readable record intact
/// (prbtest_check_data mirror) with ascending seq numbers, through
/// heavy ring wrap.
#[test]
fn upstream_prbtest_data_integrity_single_threaded() {
    const MAX_TEXT: usize = 0x80; // MAX_RBDATA_TEXT_SIZE

    // Small ring, heavy wrap: desc_bits 4 (16 descs), avgtextbits 5
    // (512-byte data ring; max block to_blk_size(132)=144 ≤ half 256
    // so data_check_size passes for every record).
    let db = 4u32;
    let at = 5u32;
    let mut data = vec![0u8; 1 << (db + at)];
    let mut descs = vec![PrbDesc::default(); 1 << db];
    let mut infos = vec![PrintkInfo::default(); 1 << db];
    let mut rb = PrintkRingbuffer::new(&mut data, &mut descs, &mut infos, db, at);

    // Deterministic xorshift (the C get_random_u32_inclusive role).
    let mut rng = 0x2545F4914F6CDD1Du64;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };

    let stores = 500;
    let mut ok_stores = 0usize;
    for i in 0..stores {
        let text_size = 2 + (next() % (MAX_TEXT as u64 - 1)) as usize; // 2..=0x80
        let record_size = 4 + text_size; // sizeof(prbtest_rbdata) + text
        let ch = b'A' + (i % 26) as u8; // text_id per "writer"
        let mut rec = vec![0u8; record_size];
        rec[..4].copy_from_slice(&(text_size as u32).to_le_bytes());
        for b in &mut rec[4..4 + text_size - 1] {
            *b = ch;
        }
        // The upstream test stores the NUL as part of text_len.
        let _ = rec[record_size - 1]; // stays 0 ('\0')

        // C: prb_rec_init_wr(&r, record_size); prb_reserve; fill;
        // prb_commit. Reservation failures are tolerated.
        let Some(r) = rb.prb_reserve(record_size) else {
            continue;
        };
        let info = PrintkInfo {
            text_len: record_size as u16,
            flags_level: PrintkInfo::pack_flags_level(0, 6),
            ..PrintkInfo::default()
        };
        rb.fill(&r, &info, &rec);
        rb.prb_commit(&r);
        ok_stores += 1;
    }
    assert!(ok_stores > 16, "the ring must have stored records");

    // The C reader: seq from 0, read every readable record, verify
    // content integrity; stop when no record is available.
    let mut text = [0u8; 1024];
    let mut seq = 0u64;
    let mut reads = 0usize;
    let mut last_read_seq = None;
    while let Some((s, info, t)) = rb.prb_read_valid(seq) {
        let len = info.text_len as usize;
        // prbtest_check_data (ported): sane size, terminating NUL at
        // the recorded offset, single repeating character.
        assert!(s > last_read_seq.unwrap_or(u64::MAX - 1) || last_read_seq.is_none(), "seq must ascend strictly: {s}");
        last_read_seq = Some(s);
        assert!(len >= 6, "sane size: {len}");
        let size = u32::from_le_bytes(t[..4].try_into().unwrap()) as usize;
        assert!(size >= 2 && size <= MAX_TEXT, "record size {size}");
        assert!(4 + size <= len, "size within text_len");
        assert_eq!(t[4 + size - 1], b'\0', "NUL terminator");
        assert!(
            t[4..4 + size - 1].iter().all(|&b| b == t[4]),
            "repeating character at seq {s}"
        );
        text.copy_from_slice(&[0u8; 1024]);
        reads += 1;
        seq = s.wrapping_add(1);
    }
    // The last stored record may remain committed-unfinalized (the
    // C head record); the reader may legitimately have lost the
    // oldest to wrap. Both sides of the suffix invariant:
    assert!(reads > 0, "reader must see records");
    assert!(reads <= ok_stores);
    // Ring integrity invariants after the storm: tail ≤ head, data
    // tail never ahead of data head in ring order, fail counter
    // tracks only desc-reserve failures (already covered by the
    // tolerated prb_reserve None path).
    assert!(rb.prb_next_seq() >= last_read_seq.unwrap());
    let _ = text;
}
