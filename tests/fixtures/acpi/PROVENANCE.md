# ACPI fixture provenance

Captured 2026-12-18 from the pinned differential VM (QEMU 11.1.4,
q35, SeaBIOS-built AML by QEMU hw/acpi/aml-build.c AmlBuilder), by the
ferrinux payload's temporary gated table dumper (`ferrinux.dump36`,
commit 100b186). Logs: `/home/jeremy/ferrinux-ref/qemu-logs/
ferrinux-mb36dbg-{256,512,2048,4096}-20261218T06*.log`. Every table
blob reconstructed from the serial hex dump validates its ACPI 8-bit
checksum (sum & 0xff == 0), proving byte-exact capture. DSDT creator
BXPC / rev 1 (ACPI-1.0 string encoding: no length prefix).

These are firmware data captures used ONLY as test inputs for
rust/drivers/acpi/acpi-parse host tests; they are not linked into the kernel and
carry no code. Memory sizes 256/512/2048/4096 correspond to the four
golden configurations (the -4096 golden maps to the m4096 capture).
