# Run /init (evidence)

Unit id `init` (recurrence-audit queue, final item).
Image `72fccb33…` (`dist/build-record-init.json`).

## What landed

The fixture's static `/init` ELF runs to completion in
ring 3:

- `rust/fs/binfmt-elf` — ELF64 parse (ET_EXEC,
  EM_X86_64), PT_LOAD plan, initial-stack layout
  (argv/envp/auxv with AT_PHDR/AT_PHENT/AT_PHNUM).
- `rust/kernel/syscall` — dispatch for write(1),
  uname(63), getpid(172), reboot(169) with magic/cmd
  validation; -ENOSYS otherwise.
- Payload: finds `/init` in the unpacked initramfs
  table, copies PT_LOAD segments (identity-mapped),
  splits the ELF/stack 2 MiB pages into 4 KiB user
  mappings (clearing the reserved D bit in upper
  levels), arms IA32_STAR/LSTAR/FMASK + EFER.SCE,
  reloads the payload GDT (entry32 never runs — the
  decompressor hands off to entry64), and iretq's to
  ring 3 with IF masked (no per-CPU kernel stack
  switch for IRQs yet). The `syscall_entry` stub
  switches to a dedicated kernel stack, dispatches,
  and `sysretq`s back.
- A diagnostic #PF handler prints CR2 (kept; vector
  14 only).

## Verification

- Matrix: label **init pass=20 fail=0 (of 20)**; all
  8 boots reach the MB5A marker via the init's own
  shutdown. Log tail is byte-identical to the golden
  (Run /init → FERRINUX-INIT started → uname →
  done).
- Host tests: fs-binfmt-elf 3/3, kernel-syscall 3/3;
  workspace 1125 individual tests, 0 failures.
  fmt clean, clippy clean.

## Honest absences

Only the four syscalls the fixture's init uses; no
fork/execve from userspace, no dynamic linking, no
separate user address space (shared identity map),
no IRQ kernel-stack switch (user IF masked).
