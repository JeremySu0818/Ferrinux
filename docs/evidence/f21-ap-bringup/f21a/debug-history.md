# F.21a — first-boot debug chain (trampoline + AP rendezvous)

The trampoline blob (`.tramp`, `global_asm` in
`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`) and the AP
rendezvous were debugged live on the m4096 spot boot. Each stage was
root-caused from a QEMU `-d int` exception trace (`traces/f21-d*.log`)
correlated against the blob's own disassembly — the LLVM integrated
assembler encodes the `.tramp` section in 64-bit mode (objdump
misparses it), so every encoding claim below was checked against the
RAW section bytes (`tramp-final.bin` / `tramp-final.hex`, 304 B,
extracted with
`objcopy -O binary --only-section=.tramp <release-elf>`), never a
64-bit-mode disassembly. The release ELF (not the cargo debug link
stub) is the blob ground truth:
`rust/target/x86_64-unknown-none/release/ferrinux-x86-64`.

| fix | boot signature | root cause (evidence) | fix |
|-----|----------------|-----------------------|-----|
| fix4 | `#GP(0x10)` / `#DF` at blob `+0x77`, CS=9e00 | the indirect `ljmpl *(%ebx)` (the 16→32 transition) — LLVM omits the `66` operand-size prefix in `.code16`, so it encoded an **m16:16** far pointer (selector read at `[ebx+2]`), not m16&32; the fetched selector was garbage → #GP | replaced both transitions with self-patched `.byte` `ea` templates reached by a relative `jmp` (§design 5.1) |
| fix5 | triple fault (QEMU exit 0 under `-no-reboot`) after `Bringing up secondary CPUs ...` | the per-AP stack arrays `F21_AP_STACKS`/`F21_AP_SCRATCH` were plain `[[u8; N]]` (align-1); the blob's `movabsq $F21_AP_STACKS` produced an odd target and a misaligned slot top | wrapped both in `#[repr(align(4096))]` newtypes (+ `#[allow(dead_code)]`, the blob `movabsq` is the consumer); verified 0x11e3000 / 0x11f3000 in `nm` |
| fix6 | `#GP(0x10)` at blob `+0x6d` (the ljmp16 template) | — (superseded; see fix7: the selector 0x10 was wrong for a 32-bit-mode far branch and masked the real cause below) | (changed ljmp16 selector 0x10 → 0x08; see fix7 for the real cause) |
| fix7 | `#GP(0x08)` at blob `+0x6d` | the blob read the gdtr/idtr/CR3 **slots** while DS/ES/SS were based at 0xe0000: the prologue did `shll $4,%eax` **before** `movw %ax,%ds/es/ss`, so `%ax` held the shifted low half (0xe000 for vector 0x9e); GDTR/CR3 therefore loaded as 0 (`-d int`: `GDT= 0 0`, `CR3=0`) and every slot read fetched ROM garbage | reordered the prologue to C's parity (trampoline_64.S:67-70): load `%ds/%es/%ss` from the UN-shifted `%ax` FIRST, then `shll $4` → `%ebp` |
| fix8 | `#GP(0x08)` at blob `+0x9c` (the ljmp64 template), AP state now textbook (CS=0x08, SS=0x18, CR3=0x15e000 stub map, EFER=0x500) | the ljmp64 template carried a `66` prefix; in `.code32` that flips the far-branch offset to **ptr16:16**, so QEMU read the selector from a byte straddling the patched immediate's tail (0x0009 → `#GP(0x08)`) | removed the `66` from ljmp64 (bare `ea imm32 sel16` is the 32-bit-mode encoding) and moved its patch store from `ljmp64 + 2` to `ljmp64 + 1`; ljmp16 keeps its `66` (16-bit mode `ea` is ptr16:16 by default) |
| fix9 | `FERRINUX-PANIC-MODEL f21 wait-online-timeout 0x1` (announce `#1 #2 #3` printed, no AP online) | the BSP wait phase stored `F21_CALLIN[cpu] = 2` (release) IMMEDIATELY; the not-yet-SIPI-arrived AP later stored `1` over it, then spun for `>= 2` while the BSP spun for the online bit → deadlock | the release now follows the alive report: spin `F21_CALLIN[cpu] >= 1` before storing `2` (the `cpuhp_ap_sync_alive` control side; also the serialization that makes the shared tsc_sync counters safe) — §design 5.7 |
| fix10 | `FERRINUX-PANIC-MODEL f21 sync-source-warps 0x9d9b` (~40 K ticks) | `f21_check_tsc_warp` used `swap(now)` which reads `now` BEFORE grabbing `prev`; a peer's later TSC read can then land as `prev > now` — a FALSE warp (C reads `prev` before `now` inside `sync_lock`, so `prev` retired strictly earlier and `prev <= now` on any monotonic clock) | replaced the swap with a CAS-retry loop that reproduces C's critical-section ORDER (prev load → rdtsc → CAS-store `now`) — §design 5.6 |
| fix11 | build error E0384 (`let (prev, now)` reassigned in the CAS loop) | Rust borrow detail | `let mut prev; let mut now;` |
| fix12 | `smp: Brought up 1 node, 15 CPUs` | `f21_bringup_secondary_cpus` returned the ONLINE MASK (0xF = 15), not the count | return `online.count_ones() as u64` |
| fix13 | `FERRINUX-PANIC-MODEL f21 memline-totalram-fold observed 1012983 expected 1012840` (+143 pages) | the trampoline page + `0..1 MiB` blanket were reserved at KICK time, AFTER the buddy model folded `totalram`, breaking the `totalram == mb45f_totalram_base(memory, reserved)` fold identity | hoisted the placement into `f21_reserve_real_mode()` at the C `x86_platform.realmode_reserve()` position (setup.c:1136: after `e820__memblock_setup` so `alloc_range` sees the populated memory list, before `reserve_initrd` :1185) — §design 5.5 |
| fix14 | **clean**: `Brought up 1 node, 4 CPUs`, zero sentinels, `FERRINUX-MB5A: done` reached | — (a later attempt first hit `tramp-alloc-fail 0x100000` when the reservation call was placed before `e820__memblock_setup` — an empty memory list; fixed by the setup.c:1136 position above) | LANDED |

## Functional witnesses (fix14, `f21a-m4096-boot.log`)

- The `online.count_ones() == ncpus` endstate gate passed (no
  `online-drift`/`callin-drift` panic): all three APs genuinely
  landed through the blob, resolved their CPU from the live APIC-ID
  map, ran the TSC-sync target rendezvous, and set their online bits.
  Without a real SIPI-landed AP the boot PANICS — the printed
  `Brought up 1 node, 4 CPUs` is downstream of that gate.
- No `sync-warp` / `sync-unsync-tsc` / `sync-adjust-era` /
  `sync-reliable-era` sentinel fired → the TSC rendezvous ran for
  real against the BSP source leg and passed silently (the golden
  family's outcome).
- The `FERRINUX-MB5A: done` marker is reached; the `Brought up 1 node,
  4 CPUs` line is byte-identical to golden L155 (timestamp-
  normalized). The calibrate trio (L152-154) + `Total of 4
  processors activated` (L156) remain the F.21b honest absences
  (inventory 08 B-33-2), unchanged from the mb33 era.

## Tooling note

`objdump -d -M intel` disassembles `.tramp` in 64-bit mode and
mis-decodes the `.code16`/`.code32` bytes; every encoding fact in
this unit was verified against `objcopy --only-section=.tramp` raw
bytes and `nm` symbol offsets. capstone 5.0.7 was installed in a venv
(`/tmp/opencode/cs-venv`) for cross-checks but the final verification
was direct byte inspection against the nm offsets.
