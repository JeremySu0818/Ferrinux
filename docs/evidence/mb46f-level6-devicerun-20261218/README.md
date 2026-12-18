# M-B.46-F — the level-6 device-initcall run (golden L289-L305)

Date: 2026-12-18. Unit: `mb46f_level6_device_run`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §27. Classification: **PARTIAL
MODEL** (the power-button synthesis decision + naming over the live
FADT and the serial pnp leg — pnpacpi walk, live _CRS io/irq, LIVE
16550A scratch/IIR probe — FUNCTIONAL; the 10 NFS/9p/key/bsg/
elevator/nvram/drm lines = ANNOUNCEMENT MODEL; the bsg major 251
PINNED with documented provenance; the NFS/idmap, keyring,
asymmetric-key, 9p, bsg, elevator, nvram, drm, input/button and
tty/serial-core subsystems remain binding obligations in
docs/inventory/07-implementation-classification.md).

## What the window is

The 17-line level-6 BASE device-initcall cluster between
workingset_init (ffffffff83703794) and the level-7 start
(ffffffff83703b50) in the reference System.map. This window is
BYTE-IDENTICAL across all four goldens (timestamp-stripped md5
match — unlike the memory-size-variable windows of §24/§25/§26);
each boot is still compared against its OWN golden by checker
section [16].

- L289-L291: nfs_idmap_init (fs/nfs/nfs4idmap.c:203) + the two
  register_key_type prints (security/keys/key.c:1262) —
  ANNOUNCEMENT.
- L292-L293: nfs4filelayout_init (:1141) + nfs4flexfilelayout_init
  (:3220); nfs4blocklayout_init sits between them SILENT (its print
  is a dprintk, blocklayout.c:1012, DEBUG off) — ANNOUNCEMENT.
- L294: init_v9fs (fs/9p/v9fs.c:730) — ANNOUNCEMENT.
- L295-L296: asymmetric key type + x509 parser
  (crypto/asymmetric_keys/asymmetric_type.c:645) — ANNOUNCEMENT.
- L297: bsg_init (block/bsg.c:298-299) — ANNOUNCEMENT with the
  char-major 251 PINNED (alloc_chrdev_region allocator artifact;
  the earlier L<=6 consumer set is not derivable from the modeled
  subsystems — provenance and re-derivation duty documented in §27).
- L298-L299: elevator registrations (block/elevator.c:531) —
  ANNOUNCEMENT.
- L300-L301: the fixed power-button pair — PARTIAL: the FADT
  synthesis decision is FUNCTIONAL (flags u32 at offset 116 =
  0x801 live; ACPI_FADT_POWER_BUTTON 1<<4 clear -> acpi_bus_scan_-
  fixed synthesizes; the QEMU DSDT 0x21fc contains no button
  string — proven against the golden table dump); bus_id "PWRF"
  (scan.c:1252), forced hid "LNXPWRBN" (scan.c:1532) ->
  LNXPWRBN:00 -> input0 (input.c:2440) + "ACPI: button: Power
  Button [PWRF]" (button.c:766). The synthesized SLEEP button
  prints nothing (golden fact, pinned silent).
- L302-L303: the serial8250 pair — banner PINNED
  (8250_platform.c:306, RUNTIME_UARTS 4, SHARE_IRQ y); pnp leg
  FUNCTIONAL: re-run of the mb42f leg-2 pnpacpi walk (live
  namespace order KBD/MOU/LPT1/COM1 -> the golden's "00:03"), the
  PNP0501 _CRS io (0x3f8) + gsi (4) read LIVE, the 16550A type
  from the LIVE scratch-register + IIR>>6 autoconfig probe (IER
  saved/restored around it), uart_report_port (serial_core.c:2557)
  with base_baud = uartclk/16 (uartclk 1843200 pinned by
  8250_pnp.c:459) and %lx minimal digits.
- L304: nvram_module_init (drivers/char/nvram.c:518, v1.3 — the
  /dev/nvram char driver, not nvdimm) — ANNOUNCEMENT.
- L305: drm_connector acpi bus type (drm_sysfs.c:87 -> glue.c:40)
  — ANNOUNCEMENT.

## Raw debug evidence (fact derivation)

Debug boot `mb46f-dbg-20261218T124300Z.log`
(/home/jeremy/ferrinux-ref/qemu-logs/, temporary build f0e20487 —
namespace walk + pnp idx dump, removed from the shipping tree):
pnp walk order 00:00 KBD_ PNP0303 / 00:01 MOU_ PNP0F13 / 00:02
LPT1 PNP0400 / 00:03 COM1 PNP0501 (_UID 1, io 0x3f8-0x3ff, gsi 4).
FADT flags = 0x801 (bits 4+5 clear -> both buttons synthesized;
bit 10 clear -> not reduced-hw). The DSDT (0x7ffe0040, 0x21fc,
address+length byte-identical to the golden's "ACPI: DSDT" line)
contains NO button device string (byte scan of the raw table for
LNXPWRBN/PNP0C0C/PWRB/LNX/PWR/C0C: zero hits) — the pair is pure
kernel-side synthesis.

## Verification records (all on image sha256 e3c00624…, matrix mb46f-b)

Note: xtask builds are not byte-reproducible (identical code
rebuilds to new shas), so the final gate was run on the SHIPPED
tree's image e3c00624. An earlier matrix run (mb46f-a, image
830e269c, code identical except two doc-comment lines) passed
20/20 as well; the artifacts below are the mb46f-b re-earnings on
the shipped image.

- build-record-mb46f.json: xtask build record (image/setup/payload
  shas, toolchain versions).
- window-diff.txt: EMPTY = the 17-line window (timestamp-stripped)
  from the final-image boot mb46f-final-*.log
  (/home/jeremy/ferrinux-ref/qemu-logs/) vs golden L289-L305 is
  byte-identical.
- cmp-reg-*.txt: compare_boot.py (strict no-flag protocol) ×4.
- cmp-flag-*-check_*.txt: the four flag-boot checkers ×4 VMs —
  check_rcu_window.py output includes sections [1]-[16], all
  byte-identical.
- logs/: the eight raw boots (reg+flag per VM, tags mxb-mb46f-a-*).
- Matrix verdict: **20/20 DIFF-PASS** (4 reg compare_boot +
  16 checker runs).
