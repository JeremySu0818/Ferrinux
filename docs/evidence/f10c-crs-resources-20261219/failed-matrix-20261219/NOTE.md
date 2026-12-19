# F.10c first matrix attempt — FAILED (raw evidence preserved)

MATRIX verdict: 3 of 4 flag boots (256/512/2048 MiB) panicked with
`FERRINUX-PANIC-MODEL: pnp resource window out of model` immediately
after the golden `acpi PNP0C01:00: Reserved [mem 0xb0000000-0xbfffffff]`
line; flag4096 and all reg boots passed (reg boots end at the MB5A
protocol-subset sentinel and never reach the mb42f window).

Root cause: the endstate gate's below-4G window-start derivation
summed usable e820 RAM and applied min(total, 2G). QEMU places the
below-4G PCI MEM window at the first address AFTER the below-4G
System RAM footprint plus its contiguous 128 KiB reserved tail
(where the e820 map goes to a GAP) — identical to
min(configured, 2G), NOT to the usable total (which also misses the
fixed low 640K-1M hole). 4096 passed only because its total exceeds
the 2G cap. Fix: gap-walk derivation in the gate (main.rs, same
commit); the corrected host cells in resources_devres.rs already
carried the per-size truth.

Artifacts: attempts.txt (per-boot verdicts), flag-256/512/2048.log
(panic tails), build-record-f10c-first-attempt.json (flawed image
sha bfe03888870cb75db35598669dc790f94ea27f30b65f66aeef1f0b910e316a58).
