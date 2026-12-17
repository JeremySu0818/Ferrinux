# M-B.3 console-protocol artifact evidence — 2026-12-17

Isolation experiments for the terminal escape burst observed between the
firmware "Booting from ROM.." message and the first kernel message in the
golden (-nographic/stdio) capture, and for capture-configuration
independence of the guest serial protocol.

## Experiments and results

1. **`-serial file:` capture of the baseline** (`baseline-serial-file-capture.log`,
   QEMU stdout: `baseline-serial-file-capture.qemu-stdout.log` — empty):
   - ZERO ESC bytes anywhere in the capture.
   - The firmware text section (SeaBIOS banner, iPXE lines, "Booting from
     ROM..") is absent; the capture starts directly with the kernel banner.
   - Consequence: had the burst been guest-emitted, it would be the FIRST
     bytes of this capture (the guest writes it before the banner replay,
     same COM1, same chardev path as the kernel text that IS captured).
     It is not there.
   - **Conclusion: the burst is a host-side stdio-chardev artifact, not
     guest kernel output.** (The leading burst — present byte-identically
     in BOTH -nographic captures before "SeaBIOS" — is the same layer's
     terminal init at QEMU start.) The specific trigger of the second
     burst (baseline-image-correlated: present in both baseline -nographic
     runs, absent in all 7 Ferrinux -nographic runs) is not fully
     attributed; candidates involve QEMU's serial model / stdio chardev
     interaction (e.g., the baseline 8250 driver's multi-port probe
     pattern). It is non-text terminal control noise; text-based
     differential comparison is unaffected. Revisit only if it becomes
     material. strace was unavailable on the host (exit 127) — noted.

2. **Capture-configuration independence of the guest protocol**:
   golden kernel section (from the banner, offset 294 in the -nographic
   capture) vs the -serial file: capture kernel section:
   - First **1782 bytes byte-identical** — covering the Linux version
     banner, "Command line:", "BIOS-provided physical RAM map:", and the
     complete BIOS-e820 mem/gap block (the entire M-B.2/M-B.3 compared
     surface) plus NX/APIC/DMI lines.
   - First divergence: TSC calibration ("3686.256" vs "3686.229 MHz") and
     subsequent timestamps — expected per-run nondeterminism (PLAN.md:
     nondeterministic behavior compared as permitted outcomes +
     invariants, not byte traces).

## Files

| file | what it is |
|---|---|
| `baseline-serial-file-capture.log` | baseline bzImage, `-display none -serial file:...`, same machine/mem/smp/initramfs/append as the golden; kernel-section-only capture (firmware text routed elsewhere by the capture configuration) |
| `baseline-serial-file-capture.qemu-stdout.log` | QEMU stdout for that run (empty — serial went to the file chardev) |

Raw -nographic captures: `tests/golden/reference-defconfig-boot.log`
(golden, burst present after "ROM..") and `tests/golden/ferrinux-mb2-boot.log`
(Ferrinux, no burst). Historical -nographic run logs with burst presence:
`/home/jeremy/ferrinux-ref/qemu-logs/reference-defconfig-boot-20261217T0218*Z.log`
(2 runs, burst) vs `ferrinux-mb1-*`/`ferrinux-mb2-*` (7 runs, no burst).
