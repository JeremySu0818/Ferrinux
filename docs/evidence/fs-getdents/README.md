# `getdents64` (fs-getdents)

Unit id `fs-getdents`. Image `7fbe9edf…`
(`dist/build-record-fs-getdents.json`).

## What landed

`fs-core::getdents` (fs/readdir.c:87, 346, 389):

- `filldir64`: `verify_dirent_name` (`-EIO` for
  empty / `>= PATH_MAX` / slash names),
  `ALIGN(19 + namlen + 1, 8)` records, `d_type`
  masked with `S_DT_MASK`, previous-entry
  `d_off` patching.
- `iterate_dir`: `-ENOTDIR` for non-directories,
  `MAY_READ` gate, dead-dir `-ENOENT`, hashed
  children in table order resuming after `f_pos`.
- `do_getdents64`: `-EBADF`, final `d_off`
  patch, `f_pos` advance, filled-byte return.

## Verification

- Host cells (`fs/core/tests/getdents.rs`, 3/3):
  encoding, walk + resume, type/permission gates.
- Matrix: `fs-getdents pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`f_op->iterate_shared` / `->readdir` hook (the
dcache walk model stands in), user-buffer
copying, signal interruption (`FILLDIR_FLAG_NOINTR`
is set by the syscall path).
