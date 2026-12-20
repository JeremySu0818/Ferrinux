# F.13d fixture forensics — `\_GPE` method programs (dsdt-2048.aml)

Captured with `acpi-parse`'s `examples/gpebody.rs` (dev tool added
this unit; hex-dumps AML bodies of named methods in a fixture):

    _GPE._E01: flags=0 len=0 body=[]
    _GPE._E02: flags=0 len=15 body=[5c, 2f, 03, 5f, 53, 42, 5f, 43, 50, 55, 53, 43, 53, 43, 4e]
    _SB_.CPUS.CSCN: flags=8 len=419 body=[5b, 23, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 50, 4c, 4b, ff, ff, 08, 43, 4e, 45, 57, 12, 02, ff, 08, 43, 45, 4a, 4c, 12, 02, ff, 70, 00, 63, 70, 01, 64, a2, 40, 16, 93, 64, 01, 70, 00, 64, 70, 01, 60, 70, 00, 61, 70, 00, 65, a2, 4f, 0b, 90, 93, 60, 01, 95, 63, 0a, 04, 70, 00, 60, 70, 63, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 53, 45, 4c, 70, 00, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 43, 4d, 44, a0, 17, 95, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 44, 41, 54, 63, a5, a0, 0e, 91, 93, 61, 0a, ff, 93, 65, 0a, ff, 70, 01, 64, a5, 70, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 44, 41, 54, 63, a0, 24, 93, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 49, 4e, 53, 01, 70, 63, 88, 43, 4e, 45, 57, 61, 00, 75, 61, 70, 01, 60, a0, 24, 93, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 52, 4d, 56, 01, 70, 63, 88, 43, 45, 4a, 4c, 65, 00, 75, 65, 70, 01, 60, 75, 63, 70, 00, 62, a2, 45, 04, 95, 62, 61, 70, 83, 88, 43, 4e, 45, 57, 62, 00, 63, 43, 54, 46, 59, 63, 01, 70, 63, 5b, 31, 70, 63, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 53, 45, 4c, 70, 01, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 49, 4e, 53, 75, 62, 70, 00, 62, a2, 42, 04, 95, 62, 65, 70, 83, 88, 43, 45, 4a, 4c, 62, 00, 63, 43, 54, 46, 59, 63, 0a, 03, 70, 63, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 53, 45, 4c, 70, 01, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 52, 4d, 56, 75, 62, 5b, 27, 5c, 2f, 04, 5f, 53, 42, 5f, 50, 43, 49, 30, 50, 52, 45, 53, 43, 50, 4c, 4b]

Key facts pinned:
- `_GPE._E02` body = `5c 2f 03 5f 53 42 5f 43 50 55 53 43 53 43 4e`
  = `RootDir` + `DualNamePrefix(0x2f)` + 2 namesegs `_SB_` `CPUS`
  ... rooted MultiName `\_(SB_)(CPUS)(CSCN)` (the leading 0x5c is
  the RootDir char, 0x2f = DualNamePrefix + 3rd seg). A bare
  NameString at TermList level is MethodData — real ACPICA parses
  it as a CALL to `\_SB_.CPUS.CSCN` (psloop.c), NOT a discard.
  (QEMU's Method p_len is +1 over the true body; the parser's
  slice lands the 15 correct bytes.)
- `_GPE._E01` p_len overshoots EOF → stored body len 0 (empty
  program; executes Ok under the GPE IGNORE_RETURN_VALUE posture).
- `_SB_.CPUS.CSCN` flags=8 → 0 arguments, Serialized (a zero-arg
  call is in the interpreter's call set — the gap is the BODY).
  Its 419-byte body opens `5b 23` = AcquireOp
  (`\_SB_.PCI0.PRES.CPLK`) then While/Pres SystemIO field
  reads (CNEW/CEJL/CDAT/CSEM)/Notify — the CPU-hotplug device
  era with NO differential golden (fixture has no hotplug slots,
  GPE STS unself-triggerable). Interpreter boundary =
  `AmlBadOpcode(0x5b23)`, pinned by host cell
  `e02_cpu_scan_call_hits_the_pinned_gap`; the payload converts
  any such error from GPE exec into
  `FERRINUX-PANIC-MODEL: gpe-exec-gap` (design note §9 D-8).
