# Boot-environment drift: QEMU 11.2.0 ATAPI IDENTIFY change

## Symptom

From 2026-12-23T13:56Z onward (first seen in the
`mxb-reclaim-retention-20261223` matrix, repeated by
`mxb-backing-b3` on the committed B3 image, and by solo
`driftsolo-*` boots), every payload boot panics at
`f27a_port_probe` with `FERRINUX-PANIC-MODEL: portprobe
device-drift out of model 0x2` right after printing

    ata3.00: ATAPI: QEMU DVD-ROM, 2.5+, max UDMA/100
    ata3.00: applying bridge limits
    ata3.00: configured for UDMA/100

— lines identical to the goldens (`tests/golden/
reference-defconfig-boot.log`). cmp verdicts PASS (the drift
truncates the boot before any compared window diverges); the
completion sentinel never appears. Host load is NOT the
differentiator (the B3 matrix failed at load ~9).

## The predicate

The guard (main.rs `f27a_port_probe`) requires, besides the
printed fields (all proven correct by the log), two inputs
invisible to the output on this fixture:
`id.knobble == true` and `configured_mask == UDMA/100`. With
device max UDMA/100 the mode-string checks pass regardless of
the knobble cap, so the ONLY silently-failing predicate is
`knobble` (`drivers/ata`: `ata_id_is_sata` = word 93 == 0 &&
word 80-as-signed >= 0x20; `knobble = !is_sata`, mirroring
libata's `ata_dev_knobble`/SEMA version heuristic).

## Cause (meta-file evidence, control experiment)

Every boot log carries a `.meta` with the QEMU version. The
record splits cleanly (4093 boots `11.1.4` vs 54 boots
`11.2.0`; the boundary is 2026-12-23T06:57Z/07:04Z):

| boot | qemu | outcome |
|---|---|---|
| mxb-offline-inc1-rerun-reg2048-20261223T095253Z | 11.1.4 | completion sentinel (GREEN) |
| mxb-backing-b3-reg2048-20261223T163259Z (B3 image) | 11.2.0 | device-drift 0x2 |
| ctrl-c4e0-20261223T205800Z (payload b61e507a = c4e0ac1 rebuilt) | 11.2.0 | device-drift 0x2 |
| ctrl-q1114-20261223T210552Z (SAME payload binary, pinned qemu) | 11.1.4 | completion sentinel (GREEN) |

The control pair fixes the payload binary (sha256
b61e507af057766ae9df6c5567b79f603d2e57d3ee778530cc547296d5c9bd7e,
built in a clean worktree at `c4e0ac1` — the code that produced
the last green matrices) and varies ONLY the QEMU binary:
11.2.0 drifts, 11.1.4 completes. QEMU 11.2.0 changed the ATAPI
device's IDENTIFY words 80/93 so `ata_id_is_sata` is true →
`ata_dev_knobble` false → the fixture identity the goldens
capture (which prints `applying bridge limits`, i.e. knobble)
no longer holds. The portprobe model guard did its job: it
fail-louds on real fixture drift instead of printing a
model-inconsistent stream.

Timeline: the host package `qemu-system-x86` went
11.1.4-1 -> 11.2.0-1 at 2026-12-21T23:38+0800 (pacman.log).
Boots until 2026-12-23T06:57Z still executed 11.1.4 (the
harness resolves `qemu-system-x86_64` from PATH; an earlier
11.1.4-era binary source existed then and is gone — mechanism
not reconstructed, immaterial to the conclusion). From
2026-12-23T07:04Z every boot executes 11.2.0 and drifts.

## Action (no host mutation)

The host package is NOT downgraded (host system stays as the
user upgraded it). The pinned QEMU 11.1.4 binary was extracted
from the pacman cache
(`qemu-system-x86-11.1.4-1-x86_64.pkg.tar.zst` + the 11.1.4
`qemu-system-x86-firmware` member, plus the existing firmware
blobs) into
`/home/jeremy/ferrinux-ref/qemu-11.1.4/usr/bin/qemu-system-x86_64`
(outside the repo, next to the other frozen boot-environment
assets: initramfs, qemu-logs). `tools/qemu/run_kernel.sh` now
honors `FERRINUX_QEMU` (defaults to PATH `qemu-system-x86_64`);
gate runs must set it to the pinned binary so the `.meta`
version line matches the goldens' provenance. Re-creating the
pin: extract the cached packages into any directory and point
`FERRINUX_QEMU` at the binary.

Recreate command:

    mkdir -p ~/ferrinux-ref/qemu-11.1.4 && cd ~/ferrinux-ref/qemu-11.1.4
    P=/var/cache/pacman/pkg
    tar --zstd -xf $P/qemu-system-x86-11.1.4-1-x86_64.pkg.tar.zst usr/bin/qemu-system-x86_64
    tar --zstd -xf $P/qemu-system-x86-firmware-11.1.4-1-x86_64.pkg.tar.zst usr/share
    cp -n /usr/share/qemu/* usr/share/qemu/   # SeaBIOS blobs (ABI-stable)

## Raw artifacts (this directory)

* `ctrl-c4e0-drift-qemu11.2.0.log{,.meta}` — control payload,
  pinned-era code, drift under 11.2.0.
* `ctrl-q1114-green-qemu11.1.4.log{,.meta}` — SAME payload
  binary, completion under pinned 11.1.4.
* `meta-green-era.txt` — the four key `.meta` files above.

## Consequence for gates

The boot matrix (B5, reclaim re-run, and every future
completion-sentinel gate) must run with `FERRINUX_QEMU` set to
the pinned binary until the goldens are deliberately recaptured
under a newer QEMU — which would require recapturing all four
memory configs from the pinned C reference build under the same
binary and re-auditing the `knobble` expectation. Until then,
`portprobe device-drift` on unfixed PATH boots is an
environment signature, not a payload regression.
