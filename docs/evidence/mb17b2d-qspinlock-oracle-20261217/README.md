# M-B.17b inc 2d evidence — the qspinlock oracle differential (2026-12-17)

The C-oracle differential for the Rust qspinlock mirror (`rust/spinlock`,
M-B.17b inc 1–2c) — design `docs/design/concurrency-slice.md` §6 item 2;
harness `tools/oracle/spinlock/` (README there for the determinism
model + the grammar).

## Result

**DIFF-PASS: 135 dump lines byte-identical, 8 repeats per side, 10
scenarios** (`oracle-dump.txt` vs `rust-dump.txt`; `diff.txt` empty;
`provenance.json` = the 27 frozen fragments' anchors/line-ranges/sha256
+ the reference-config pin set).

Records: S×10 + W/WC rendezvous + E (the FIFO CS-entry order: pud
0,2,1 / q3 0,1,2 / p2 0,1) + N (the per-vcpu qnode post-states: the
locked flags, the waitqueue next-links as logical (cpu,idx), the
synthetic count survivors) + C (per-cpu CS totals) + T (totals,
max-concurrency gauge, final lock word).

**THE ORACLE CAUGHT + THE MIRROR FIXED a REAL mirror bug**: the
`clear_pending_set_locked` two-RMW model (fetch_and + fetch_or, the 2b
record) left a word window (bits 0-15 == 0) admitting a fast-path
steal → TWO SIMULTANEOUS HOLDERS (the s2/s4 gauge maxcs == 2 in ~50%
of pre-fix runs; the frozen C store — one halfword `WRITE_ONCE` —
never shows it). Fixed with the single-word CAS loop
(`rust/spinlock/src/lib.rs`, doc-comment records the
halfword-composition argument).

## Boot sanity (crate-only change; the slowpath is DCE'd from the payload)

Image sha256 `178009496501dce8d29359d83a7e42b7618142df32058d2c059ace934b54d8db`
(record `build-record-mb17b2d.json` — this directory; the payload/image
sizes BYTE-IDENTICAL to mb17b2c: 614568/56816 — the changed slowpath
text is dead code in the boot payload).

| file | comparison | verdict |
|------|-----------|---------|
| mb17b2d-reg-2048 | compare_boot.py strict (vs reference-defconfig golden) | DIFF-PASS (`compare-reg-2048.txt`) |
| mb17b2d-flag-2048 | check_meminfo.py [1]-[4] | DIFF-PASS (`check-meminfo-2048.txt`; 2090676K + 5952K == 2096628K — unchanged) |
| mb17b2d-flag-2048 | check_zonemap.py | DIFF-PASS (`check-zonemap-2048.txt`) |

- 2/2 RAN-TO-END; 0 panic markers.

## Host battery

- `cargo test -p spinlock`: 19/19 (qnode 5 + helper 5 + qspinlock 6 +
  slowpath 2 + oracle_dump 1); workspace 425 green; clippy 0;
  `--target x86_64-unknown-none` check clean.
