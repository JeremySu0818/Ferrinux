//! `memfd_create()` (mm/memfd.c:513) and
//! `sanitize_flags()` (mm/memfd.c:415) over the
//! fs-core tables. The shmem file body is modeled
//! as a regular file over an anon inode named
//! `"memfd:<name>"`; seal state is a registry
//! field. `vm.memfd_noexec` scope is a caller
//! parameter (default 0 = no restriction).

use super::dentry::DentryTable;
use super::fdtable::FdTable;
use super::inode::InodeTable;
use super::mount::Path;
use super::open::{FileTable, O_RDWR};
use super::truncate::O_LARGEFILE;
use super::{
    EACCES, EINVAL, ENFILE, FMODE_CAN_READ, FMODE_CAN_WRITE, FMODE_READ, FMODE_WRITE, NIL, S_IFREG,
};

/// `MFD_*` (uapi/linux/memfd.h).
pub const MFD_CLOEXEC: u32 = 0x0001;
pub const MFD_ALLOW_SEALING: u32 = 0x0002;
pub const MFD_HUGETLB: u32 = 0x0004;
pub const MFD_NOEXEC_SEAL: u32 = 0x0008;
pub const MFD_EXEC: u32 = 0x0010;
/// `MFD_ALL_FLAGS` (mm/memfd.c:351).
pub const MFD_ALL_FLAGS: u32 =
    MFD_CLOEXEC | MFD_ALLOW_SEALING | MFD_HUGETLB | MFD_NOEXEC_SEAL | MFD_EXEC;
/// `HUGETLB_FLAG_ENCODE_SHIFT` / `_MASK`
/// (uapi/asm-generic/hugetlb_encode.h).
pub const MFD_HUGE_SHIFT: u32 = 26;
pub const MFD_HUGE_MASK: u32 = 0x3f;
/// `MFD_NAME_PREFIX` (mm/memfd.c:347).
pub const MFD_NAME_PREFIX: &[u8] = b"memfd:";
/// `MFD_NAME_MAX_LEN` (mm/memfd.c:349).
pub const MFD_NAME_MAX_LEN: usize = 255 - MFD_NAME_PREFIX.len();
/// `F_SEAL_EXEC` (uapi/linux/fcntl.h).
pub const F_SEAL_EXEC: u32 = 0x0020;
/// `MEMFD_NOEXEC_SCOPE_*` (include/linux/memfd.h).
pub const MEMFD_NOEXEC_SCOPE_NOEXEC_SEAL: i32 = 1;
pub const MEMFD_NOEXEC_SCOPE_NOEXEC_ENFORCED: i32 = 2;

/// `struct memfd` value model: name, sanitized
/// flags, and the seal mask (`F_SEAL_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memfd {
    pub name: [u8; 256],
    pub name_len: usize,
    pub flags: u32,
    pub seals: u32,
    pub allocated: bool,
}

impl Default for Memfd {
    fn default() -> Self {
        Memfd {
            name: [0; 256],
            name_len: 0,
            flags: 0,
            seals: 0,
            allocated: false,
        }
    }
}

/// The memfd registry.
#[derive(Clone, Debug)]
pub struct MemfdTable {
    pub memfds: [Option<Memfd>; 64],
}

impl Default for MemfdTable {
    fn default() -> Self {
        MemfdTable {
            memfds: core::array::from_fn(|_| None),
        }
    }
}

/// `sanitize_flags()` (mm/memfd.c:415): unknown
/// bits (allowing the huge-page encoding only
/// with `MFD_HUGETLB`), the `MFD_EXEC` /
/// `MFD_NOEXEC_SEAL` conflict, and the sysctl
/// noexec scope defaulting / enforcement.
pub fn sanitize_flags(flags: u32, noexec_scope: i32) -> Result<u32, i32> {
    if flags & MFD_HUGETLB == 0 {
        if flags & !MFD_ALL_FLAGS != 0 {
            return Err(-EINVAL);
        }
    } else if flags & !(MFD_ALL_FLAGS | (MFD_HUGE_MASK << MFD_HUGE_SHIFT)) != 0 {
        return Err(-EINVAL);
    }
    if flags & MFD_EXEC != 0 && flags & MFD_NOEXEC_SEAL != 0 {
        return Err(-EINVAL);
    }
    let mut flags = flags;
    if flags & (MFD_EXEC | MFD_NOEXEC_SEAL) == 0 {
        if noexec_scope >= MEMFD_NOEXEC_SCOPE_NOEXEC_SEAL {
            flags |= MFD_NOEXEC_SEAL;
        } else {
            flags |= MFD_EXEC;
        }
    }
    if flags & MFD_NOEXEC_SEAL == 0 && noexec_scope >= MEMFD_NOEXEC_SCOPE_NOEXEC_ENFORCED {
        return Err(-EACCES);
    }
    Ok(flags)
}

/// `memfd_create()` (mm/memfd.c:513): sanitize,
/// build the `"memfd:<name>"` dentry, allocate a
/// regular file, and install the fd.
#[allow(clippy::too_many_arguments)] // the pinned memfd_create context
pub fn memfd_create(
    fds: &mut FdTable,
    dentries: &mut DentryTable,
    inodes: &mut InodeTable,
    files: &mut FileTable,
    memfds: &mut MemfdTable,
    uname: &[u8],
    flags: u32,
    noexec_scope: i32,
) -> Result<usize, i32> {
    let flags = sanitize_flags(flags, noexec_scope)?;
    if uname.len() > MFD_NAME_MAX_LEN {
        return Err(-EINVAL);
    }
    let mut name = [0u8; 256];
    name[..MFD_NAME_PREFIX.len()].copy_from_slice(MFD_NAME_PREFIX);
    name[MFD_NAME_PREFIX.len()..MFD_NAME_PREFIX.len() + uname.len()].copy_from_slice(uname);
    let name_len = MFD_NAME_PREFIX.len() + uname.len();
    let ino = inodes.new_inode(0).map_err(|_| -ENFILE)?;
    let mut mode = S_IFREG | 0o600;
    if flags & MFD_NOEXEC_SEAL != 0 {
        mode &= !0o111; // exec bits cleared
    }
    inodes.get_mut(ino).unwrap().i_mode = mode;
    let d = dentries
        .d_alloc(NIL, &name[..name_len])
        .map_err(|_| -ENFILE)?;
    dentries.d_instantiate(d, ino);
    let f = files.alloc_empty_file(O_RDWR | O_LARGEFILE)?;
    {
        let f = files.get_mut(f).unwrap();
        f.f_path = Path {
            mnt: NIL,
            dentry: d,
        };
        f.f_mode = FMODE_READ
            | FMODE_WRITE
            | FMODE_CAN_READ
            | FMODE_CAN_WRITE
            | super::FMODE_LSEEK
            | super::FMODE_PREAD
            | super::FMODE_PWRITE
            | super::FMODE_ATOMIC_POS;
    }
    let entry = Memfd {
        name,
        name_len,
        flags,
        seals: if flags & MFD_NOEXEC_SEAL != 0 {
            F_SEAL_EXEC
        } else {
            0
        },
        allocated: true,
    };
    for slot in memfds.memfds.iter_mut() {
        if slot.is_none() {
            *slot = Some(entry);
            break;
        }
    }
    let fd = fds.alloc_fd(0)?;
    fds.install(fd, f, flags & MFD_CLOEXEC != 0)?;
    Ok(fd)
}
