# M-B.3 differential run — 2026-12-17 (strict, byte-exact line protocol)

Second **diff-pass** evidence, upgraded scope: the replacement now speaks
the baseline's early-output *protocol* (not just the data), and the
comparison verifies line structure byte-exactly.

## Verdict

`report.txt` (tool output, verbatim): **DIFF-PASS** —

- [1] conditions equivalence: 7/7 (qemu 11.1.4, q35, qemu64, 2048M, 4smp,
  initramfs, append `console=ttyS0 panic=-1` — golden's exact conditions)
- [2] command-line echo: identical
- [3]/[4] e820: 9/9 entries (start/end-inclusive/type)
- [5] gap sequences: 5/5 identical (e820__print_table semantics)
- [6] line protocol (byte-exact): all protocol lines CRLF-terminated and
  carrying the `[    0.000000] ` early prefix; banner version identity
  `7.3.9` exact (build metadata pattern-checked per the recorded
  identity/metadata policy); `Command line:` line byte-exact; RAM-map
  header byte-exact; **all 14 BIOS-e820 protocol lines byte-exact**
  (format `%#018Lx`, two-space type spacing, baseline type names, order);
  record order banner → Command line → RAM map → e820 table on both sides.

Inputs: golden `tests/golden/reference-defconfig-boot.log`; replacement
`tests/golden/ferrinux-mb3-boot.log` (image sha256
`dd4140367096388994294b989c01b39ff13550119b5907b39048aa25008a0789`,
record `rust/dist/build-record-mb3.json`). Tool:
`tools/tests/compare_boot.py` (self-test: 9 checks, all passing —
including defect injections for every failure class seen below).

## Defects found and fixed during this unit (all caught by the
## differential discipline, none by single-side testing)

1. **Payload: CR-only record terminators.** The initial `ConsoleOut`
   mirror of the 8250 console FIFO-write state machine
   (`8250_port.c __serial8250_console_fifo_write`) consumed the `'\n'`
   on the CR-insert branch instead of mirroring the baseline's
   non-advance (the `'\n'` emits on the next iteration when
   `cr_sent=true`). Result: every record ended CR-without-LF; the whole
   protocol block collapsed onto one log line. Raw evidence:
   `/home/jeremy/ferrinux-ref/qemu-logs/ferrinux-mb3-diff-20261217T025522Z.log`
   (first diff run) and `ferrinux-mb3-func-20261217T025519Z.log`. Fixed
   to the baseline-exact state machine; the final capture shows proper
   CRLF line structure.
2. **Tool: masking chain hid defect 1.** Checks [3]-[5] use search-based
   regexes that matched the e820 content *mid-line* of the collapsed
   block, and [6] SKIPped ("no protocol lines — legacy capture") because
   no line started with the prefix. Fixed: (a) [6] now FAILs when
   text-mode says "protocol" but zero line-start records exist (the
   masking guard); (b) self-test defect injection 7 reproduces the exact
   class. Lesson recorded: a fallback path that can silently downgrade
   FAIL to SKIP is a correctness hazard in the verification tool itself.
3. **Tool: firmware-join asymmetry.** Both captures join the firmware's
   last message ("Booting from ROM..") with the first kernel record (no
   trailing newline on either side). Golden-side subset extraction
   tolerated this via prefix search; the replacement side initially
   required line-start match, producing a false "banner count 0/1" FAIL.
   Fixed with first-record-only tolerance (later records always start at
   line start — each record is LF-terminated).

## Capture-configuration independence (context for [6])

The guest serial protocol was proven independent of the capture
configuration: golden kernel section vs a `-serial file:` baseline
capture share their first **1782 bytes byte-identically** (banner →
Command line → full RAM map + NX/APIC/DMI), diverging only at
per-run nondeterministic fields (TSC calibration, timestamps). The
terminal-escape bursts in `-nographic` captures are host-side stdio
chardev artifacts, NOT guest output — full isolation experiment:
`docs/evidence/mb3-console-protocol-20261217/`.

## Not claimed by this diff-pass

- Messages after the RAM-map block (NX, APIC, DMI, tsc, ...) — later
  milestones; the subset boundary is the slice's implemented surface.
- Console *registration timing* semantics (the baseline replays a printk
  buffer to the 8250 console registered in start_kernel; the payload
  writes directly) — observably equivalent for this slice's lines,
  structurally different; recorded in the design doc.
- Baud-rate observability: QEMU's chardev capture is baud-insensitive;
  the payload's UART init is the observable-equivalent subset (8N1,
  working 16550 @ 0x3f8).
- Other machine configurations (single-condition evidence).