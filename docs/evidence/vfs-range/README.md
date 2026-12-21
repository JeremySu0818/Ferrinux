# VFS audit against Linux v7.3.9

Compared at af5a7cc with the pin in docs/provenance.md. The new tests in
capacity, dentry_open, dup, fsync, open and sync_range each exposed a failure
before the fixes (before.log, first failing assertion per case).

| Pinned contract | Rust change and regression |
|---|---|
| fs/file.c alloc_fd, f_dupfd, do_dup2, ksys_dup3 | Exhaustion gives EMFILE. Only the duplication wrapper rejects a starting index at the limit with EINVAL. A reserved descriptor cannot be a source or be overwritten. Tests inspect both slots after failure and subsequent installation. |
| fs/file.c fdget, fs/sync.c CLASS(fd), fs/open.c do_dentry_open | Ordinary lookup excludes FMODE_PATH before range validation or sync callbacks. Raw duplication retains path handles. O_PATH sets NONOTIFY. |
| include/linux/fs.h OPEN_FMODE, fs/file_table.c | Access bits 3 grant neither read nor write. fs/open.c and fs/internal.h put_file_access balance early failures. Late direct-I/O rejection leaves the opened file to its owner. CONFIG_FILE_LOCKING=y in the reference defconfig. |
| fs/read_write.c unsigned_offsets and rw_verify_area | The flag comes from fop_flags, independent of llseek. On LP64 the comparison converts the wrapped negation to size_t. The old LLONG_MIN expectations were wrong. |

From the project root regenerate and compare the fixture, then run host tests.

```sh
python3 tools/oracle/vfs-range/generate.py ../ferrinux-ref/linux > /tmp/vfs-range.txt
cmp /tmp/vfs-range.txt docs/evidence/vfs-range/reference.txt
cd rust
cargo test --locked -p fs-core
cargo clippy --locked -p fs-core --all-targets
```

173 tests passed (host.log), clippy clean. Only the range arithmetic passed a
differential check (144 LP64 cases, GCC -O2 -fwrapv, no randomness). The C
prefix is read from the exact Git object. The flag is supplied directly and
the comparison ends before security and fsnotify. The rest is source review
and Rust regression testing. FMODE_RANDOM/NOREUSE already match bits 12/23
and the NORMAL capability regression passes.

Fixed storage, shared file references, RCU, final fput access release, warning
emission for invalid callbacks, real writeback, stream NULL positions, flag
propagation through all callers and non-LP64 behavior remain open. No runtime
syscall or boot claim. The earlier audit matrix predates these changes.
