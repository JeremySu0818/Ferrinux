# `do_signalfd4` (fs-signalfd)

Unit id `fs-signalfd`. Image `6c3df24e…`
(`dist/build-record-fs-signalfd.json`).

## What landed

`fs-core::signalfd` (fs/signalfd.c:267):

- `SignalfdTable` registry; `i_private` tags the
  ctx, `i_fop` carries the `signalfd_fops`
  identity.
- `do_signalfd4`: `SFD_CLOEXEC | SFD_NONBLOCK`
  mask, `sigdelsetmask` sanitization (KILL/STOP
  cleared), new-fd creation or mask update on an
  existing signalfd (`-EBADF` / `-EINVAL` gates).

## Verification

- Host cells (`fs/core/tests/signalfd.rs`, 2/2).
- Matrix: `fs-signalfd pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Signal delivery, `signotset` internal
representation, read/poll semantics.
