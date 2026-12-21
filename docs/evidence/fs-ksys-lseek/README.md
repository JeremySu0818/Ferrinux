# `ksys_lseek` / `llseek` shape (fs-ksys-lseek)

Unit id `fs-ksys-lseek`. Image `739f7195…`
(`dist/build-record-fs-ksys-lseek.json`).

## What landed

`fs-core::ksys_lseek` (fs/read_write.c:402, 428)
over the landed `vfs_llseek`:

- `ksys_lseek`: `-EBADF` gate, `whence > SEEK_MAX`
  `-EINVAL`, result pass-through (the LFS
  narrowing check is unreachable at 64-bit off_t).
- `llseek_offset`: `(high << 32) | low` assembly.
- `llseek_syscall_gate`: the `whence > SEEK_MAX`
  `-EINVAL` gate.

## Verification

- Host cells (`fs/core/tests/ksys_lseek.rs`, 2/2):
  gate ordering, SEEK_HOLE/SEEK_MAX acceptance,
  `-ESPIPE` / `-EINVAL` pass-through, offset
  assembly.
- Matrix: `fs-ksys-lseek pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

The `->llseek` hook and the user `result`
`copy_to_user` (`-EFAULT` leg) are caller-side.
