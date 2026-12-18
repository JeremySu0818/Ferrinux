# M-B.5b bootparam sanitize oracle differential — 2026-12-17

Evidence for the zeropage (`boot_params`) processing crate
(`arch/x86/kernel/bootparam/`, M-B.5b): the C-oracle differential leg. Design
note: `docs/design/x86-memory-slice.md` §3.1/§4 (M-B.5b).

## What this directory is

`run.sh` orchestrates the differential:

1. **Compile** — `oracle_main.c` includes the UNMODIFIED frozen-tree
   headers: `arch/x86/include/asm/bootparam_utils.h` (the real
   `sanitize_boot_params`, static inline) + `arch/x86/include/uapi/asm/
   bootparam.h` (the real `struct boot_params`) + their uapi include
   chain (screen_info.h, apm_bios.h, edd.h, setup_data.h, ist.h),
   against minimal stub headers (`stub/linux/{types,ioctl,array_size}.h`
   — the real header carries the note "This file is included from
   multiple environments. Do not add completing #includes to make it
   standalone." (bootparam_utils.h:8-11): the includer provides the
   environment; the stub mirrors that, ARRAY_SIZE included before the
   header). Include resolution documented in run.sh. `_Static_assert`s
   pin `sizeof(struct boot_params) == 0x1000` and
   `offsetof(sentinel) == 0x1ef` against the Rust crate's constants.
2. **Run both sides over the SAME corpus** — `scenarios.txt` (6
   scenarios: sentinel ff/00/01/80/fe × fill patterns 31·i+17,
   7·i+3, 255·i+1, all-zero, 13·i+11) through the REAL
   `sanitize_boot_params` (oracle) and the Rust `bootparam::sanitize`
   (`FERRINUX_BOOTPARAM_DUMP`); full 4096-byte result hex per scenario.
3. **Diff** — byte comparison of the dumps.

## Verdict of the recorded run

**DIFF-PASS: 12 dump lines identical** (6 scenarios × full 4096-byte
hex results).

## Finding recorded during this unit: the eddbuf preserve length

The FIRST run caught a real defect — in the Rust crate (and in the
design note's §3.1 table), not the oracle:

- Initial preserve list said `eddbuf = (0xd00, 216)` — derived by
  wrongly subtracting `_pad9`'s size (276) from eddbuf's span:
  0xeec − 0xd00 = 492; 492 − 276 = 216; 216/6 = 36 = "sizeof(edd_info)".
  The subtraction was invalid — eddbuf and `_pad9` are ADJACENT
  (eddbuf 0xd00..0xeec, `_pad9[276]` 0xeec..0x1000), not overlapping.
- Truth: `sizeof(struct edd_info) = 82` (8 header bytes + 74-byte
  packed `edd_device_params`, include/uapi/linux/edd.h:173-181 +
  definition); `sizeof(eddbuf) = EDDMAXNR(6) × 82 = 492`, ending
  0xeec — exactly where `_pad9` starts. The oracle (real `sizeof` via
  `BOOT_PARAM_PRESERVE`) preserved 0xd00..0xeec; the Rust side zeroed
  0xdd8..0xeec → 275 differing bytes (276 minus one pattern byte that
  happens to be 0).
- Fix: preserve length 492; design note §3.1 table corrected WITH the
  wrong-derivation record (transparency); re-run: DIFF-PASS.
- All 19 other preserve fields matched byte-exactly in the first run
  (divergence started exactly at 0xdd8 = 0xd00+216).
- Lesson recorded: hand-derived struct sizes MUST be oracle-verified
  before use — the arithmetic "check" that passed here was circular
  (it validated the wrong decomposition).

## Not covered here (tracked elsewhere)

- Boot-path differential with a NON-COMPLIANT loader (sentinel set in
  the real zeropage): unverified — would require a custom loader image
  (design note §4 M-B.5b records this; QEMU's loader is spec-compliant,
  sentinel == 0, so the payload path is a no-op there — regression
  gate: the M-B.3/M-B.5a/M-B.5b boots).