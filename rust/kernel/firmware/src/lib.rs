//! Firmware-loader search over the initramfs cpio —
//! `drivers/base/firmware_loader/main.c:489`
//! (`fw_get_filesystem_firmware`) + `init/initramfs.c`
//! (newc archive parsing), pinned v7.3.9.
//!
//! The boot-era filesystem is the decompressed initramfs:
//! `populate_rootfs` unpacks it, and `kernel_read_file_from_path_initns`
//! reads from the initramfs rootfs. This crate models that
//! filesystem as the parsed newc file table of the gunzipped
//! initrd, and performs the real `fw_path` candidate walk:
//! on a miss it returns `-ENOENT` (the `-2` the
//! `Direct firmware load ... failed` print reports), on a
//! hit it returns the file bytes. Compression legs
//! (`.zst`/`.xz`) are absent: `CONFIG_FW_LOADER_COMPRESS`
//! is not set in the reference build.

#![no_std]

/// `-ENOENT` (errno.h).
pub const ENOENT: i32 = -2;
/// `-ENAMETOOLONG` (errno.h).
pub const ENAMETOOLONG: i32 = -36;
/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;
/// `-ENOMEM` (errno.h).
pub const ENOMEM: i32 = -12;
/// `-ENOSPC` (errno.h).
pub const ENOSPC: i32 = -28;

/// `UTS_RELEASE` for the pinned baseline (the
/// `/lib/firmware/updates/<release>` candidate).
pub const UTS_RELEASE: &[u8] = b"7.3.9";

/// Maximum retained decompressed initramfs size (the
/// fixture archive is 4 KiB; a larger initrd is fail-loud
/// at the populate_rootfs seam rather than silently
/// truncated).
pub const INITRAMFS_MAX: usize = 65536;

/// Maximum file-table entries retained.
pub const FW_TABLE_MAX: usize = 256;

/// One newc regular-file entry: `name` (leading `./`
/// stripped, e.g. `lib/firmware/...`), `offset`/`len`
/// into the decompressed archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FwFile {
    pub name: [u8; 128],
    pub name_len: usize,
    pub offset: usize,
    pub len: usize,
}

impl FwFile {
    pub const fn empty() -> Self {
        FwFile {
            name: [0; 128],
            name_len: 0,
            offset: 0,
            len: 0,
        }
    }
}

/// The parsed initramfs file table.
#[derive(Clone, Debug)]
pub struct FwTable {
    pub files: [Option<FwFile>; FW_TABLE_MAX],
    pub n_files: usize,
}

impl FwTable {
    pub const fn new() -> Self {
        FwTable {
            files: [const { None }; FW_TABLE_MAX],
            n_files: 0,
        }
    }

    pub fn find(&self, name: &[u8]) -> Option<&FwFile> {
        self.files[..self.n_files]
            .iter()
            .flatten()
            .find(|f| &f.name[..f.name_len] == name)
    }
}

impl Default for FwTable {
    fn default() -> Self {
        Self::new()
    }
}

fn hex_field(data: &[u8], off: usize) -> Result<u32, i32> {
    let mut v: u32 = 0;
    for i in 0..8 {
        let c = *data.get(off + i).ok_or(EINVAL)?;
        let d = match c {
            b'0'..=b'9' => (c - b'0') as u32,
            b'a'..=b'f' => (c - b'a') as u32 + 10,
            b'A'..=b'F' => (c - b'A') as u32 + 10,
            _ => return Err(EINVAL),
        };
        v = (v << 4) | d;
    }
    Ok(v)
}

/// Parse a newc (`070701`) cpio archive into the regular
/// file table (`init/initramfs.c` do_start/do_header
/// semantics: 110-byte header, hex fields, name NUL-
/// terminated and 4-byte aligned, data 4-byte aligned).
/// Directories, symlinks, and device nodes are skipped
/// (only regular files are firmware candidates). A
/// malformed archive is `-EINVAL`; a table overflow is
/// `-ENOSPC`.
pub fn parse_cpio_newc(data: &[u8], table: &mut FwTable) -> Result<usize, i32> {
    let mut pos = 0usize;
    let mut count = 0usize;
    loop {
        if pos + 110 > data.len() {
            return Err(EINVAL);
        }
        if &data[pos..pos + 6] != b"070701" {
            return Err(EINVAL);
        }
        let mode = hex_field(data, pos + 14)?;
        let filesize = hex_field(data, pos + 54)? as usize;
        let namesize = hex_field(data, pos + 94)? as usize;
        let name_start = pos + 110;
        let name_end = name_start + namesize;
        if name_end > data.len() || namesize == 0 || data[name_end - 1] != 0 {
            return Err(EINVAL);
        }
        let raw_name = &data[name_start..name_end - 1];
        let data_start = name_end + ((4 - (name_end % 4)) % 4);
        let data_end = data_start + filesize;
        if data_end > data.len() {
            return Err(EINVAL);
        }
        // Strip the leading "./" the archiver emits.
        let name = if raw_name.starts_with(b"./") {
            &raw_name[2..]
        } else {
            raw_name
        };
        if name == b"TRAILER!!!" {
            return Ok(count);
        }
        if mode & 0o170000 == 0o100000 {
            // Regular file.
            if name.len() > 128 {
                return Err(ENAMETOOLONG);
            }
            if table.n_files >= FW_TABLE_MAX {
                return Err(ENOSPC);
            }
            let mut f = FwFile::empty();
            f.name[..name.len()].copy_from_slice(name);
            f.name_len = name.len();
            f.offset = data_start;
            f.len = filesize;
            table.files[table.n_files] = Some(f);
            table.n_files += 1;
            count += 1;
        }
        pos = data_end + ((4 - (data_end % 4)) % 4);
    }
}

/// Decompress a gzip initrd into `dst` and parse its newc
/// file table (`unpack_initramfs`'s gzip leg). Returns the
/// decompressed length.
pub fn unpack_initramfs_gz(src: &[u8], dst: &mut [u8], table: &mut FwTable) -> Result<usize, i32> {
    let n = decompress_gz::gzip::gunzip_to(src, dst).map_err(|_| EINVAL)?;
    parse_cpio_newc(&dst[..n], table)?;
    Ok(n)
}

/// `fw_get_filesystem_firmware` (main.c:489): walk the
/// `fw_path` candidates for `name` (custom path skipped —
/// unset on the fixture cmdline; then
/// `/lib/firmware/updates/<release>`, `/lib/firmware/updates`,
/// `/lib/firmware/<release>`, `/lib/firmware`) and return
/// the first hit's bytes. `-ENOENT` when no candidate
/// exists (the silent `dev_dbg` leg); `-ENAMETOOLONG` when
/// a candidate path would overflow `PATH_MAX`.
pub fn fw_get_filesystem_firmware<'a>(
    table: &FwTable,
    archive: &'a [u8],
    name: &[u8],
) -> Result<&'a [u8], i32> {
    if name.is_empty() {
        return Err(EINVAL);
    }
    // Reject ".." path components (main.c name_contains_dotdot).
    if name.split(|&c| c == b'/').any(|part| part == b"..") {
        return Err(EINVAL);
    }
    // fw_path order (main.c): updates/<release>, updates,
    // <release>, plain.
    let candidates: [(&[u8], &[u8]); 4] = [
        (b"lib/firmware/updates/", UTS_RELEASE),
        (b"lib/firmware/updates/", b""),
        (b"lib/firmware/", UTS_RELEASE),
        (b"lib/firmware/", b""),
    ];
    for (base, suffix) in candidates {
        let mut path = [0u8; 256];
        let mut n = 0usize;
        for part in [
            base,
            suffix,
            if suffix.is_empty() { b"" } else { b"/" },
            name,
        ] {
            if n + part.len() > path.len() {
                return Err(ENAMETOOLONG);
            }
            path[n..n + part.len()].copy_from_slice(part);
            n += part.len();
        }
        if let Some(f) = table.find(&path[..n]) {
            return Ok(&archive[f.offset..f.offset + f.len]);
        }
    }
    Err(ENOENT)
}

/// `request_firmware` (main.c:827) for the boot era: the
/// direct filesystem search, then the platform fallback
/// (no provider on this fixture) and the sysfs fallback
/// (returns the original error). Returns the file bytes
/// or the `-ENOENT` the `Direct firmware load` print
/// reports.
pub fn request_firmware<'a>(
    table: &FwTable,
    archive: &'a [u8],
    name: &[u8],
) -> Result<&'a [u8], i32> {
    fw_get_filesystem_firmware(table, archive, name)
}
