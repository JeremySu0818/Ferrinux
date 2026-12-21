//! `struct super_block` + filesystem registration
//! (fs/super.c, include/linux/fs.h): sget, register_filesystem.

use super::{ENOMEM, MAX_SUPERBLOCKS};

/// `struct super_block` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SuperBlock {
    /// Filesystem type name (e.g. "devtmpfs").
    pub s_type: [u8; 32],
    pub s_type_len: usize,
    pub s_dev: u64,
    pub s_magic: u32,
    pub s_flags: u32,
    /// `s_iflags` (`SB_I_NODEV`, ...).
    pub s_iflags: u32,
    pub s_blocksize: u32,
    pub s_blocksize_bits: u32,
    pub s_maxbytes: u64,
    pub s_time_gran: u32,
    /// Root dentry handle.
    pub s_root: usize,
    /// `s_op` operations index.
    pub s_op: u32,
    /// `s_fs_info` tag.
    pub s_fs_info: u64,
    /// Backing-device info tag (`s_bdi`).
    pub s_bdi: u64,
    pub s_count: u32,
    pub allocated: bool,
}

impl SuperBlock {
    pub fn type_name(&self) -> &[u8] {
        &self.s_type[..self.s_type_len]
    }
}

/// `struct file_system_type` (include/linux/fs.h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileSystemType {
    pub name: [u8; 32],
    pub name_len: usize,
    /// `fs_flags` (FS_REQUIRES_DEV, FS_USER_*, ...).
    pub fs_flags: u32,
    /// `mount` callback index.
    pub mount: u32,
    /// `kill_sb` callback index.
    pub kill_sb: u32,
}

impl FileSystemType {
    pub fn type_name(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

/// `FS_REQUIRES_DEV` (include/linux/mount.h).
pub const FS_REQUIRES_DEV: u32 = 1 << 0;
/// `FS_USER_OWNED` (include/linux/mount.h).
pub const FS_USER_OWNED: u32 = 1 << 1;
/// `FS_USER_VISIBLE` (include/linux/mount.h).
pub const FS_USER_VISIBLE: u32 = 1 << 2;

/// Registered filesystem types + superblocks.
#[derive(Clone, Debug)]
pub struct FileSystemRegistry {
    pub types: [Option<FileSystemType>; 16],
    pub superblocks: [Option<SuperBlock>; MAX_SUPERBLOCKS],
}

impl Default for FileSystemRegistry {
    fn default() -> Self {
        FileSystemRegistry {
            types: core::array::from_fn(|_| None),
            superblocks: core::array::from_fn(|_| None),
        }
    }
}

impl FileSystemRegistry {
    /// `register_filesystem()` (fs/super.c): add a
    /// filesystem type; a duplicate name is `-EBUSY`.
    pub fn register_filesystem(&mut self, fs_type: FileSystemType) -> i32 {
        if self
            .types
            .iter()
            .flatten()
            .any(|t| t.type_name() == fs_type.type_name())
        {
            return -16; // -EBUSY
        }
        for slot in self.types.iter_mut() {
            if slot.is_none() {
                *slot = Some(fs_type);
                return 0;
            }
        }
        -ENOMEM
    }

    pub fn find_type(&self, name: &[u8]) -> Option<usize> {
        self.types
            .iter()
            .position(|t| t.as_ref().is_some_and(|t| t.type_name() == name))
    }

    /// `unregister_filesystem()` (fs/super.c): remove a
    /// registered type by name. Returns whether one
    /// was present.
    pub fn unregister_filesystem(&mut self, name: &[u8]) -> bool {
        if let Some(pos) = self.find_type(name) {
            self.types[pos] = None;
            true
        } else {
            false
        }
    }

    /// `sget()` (fs/super.c): find an existing
    /// superblock for `fs_type` + `dev`, or allocate a
    /// fresh one. `get_sb` fills the root via the
    /// caller callback.
    pub fn sget(
        &mut self,
        fs_type: &[u8],
        dev: u64,
        get_sb: impl FnOnce(&mut SuperBlock),
    ) -> Result<usize, i32> {
        for (i, slot) in self.superblocks.iter().enumerate() {
            if let Some(sb) = slot {
                if sb.allocated && sb.type_name() == fs_type && sb.s_dev == dev {
                    return Ok(i);
                }
            }
        }
        for (i, slot) in self.superblocks.iter_mut().enumerate() {
            if slot.is_none() {
                let mut sb = SuperBlock {
                    s_dev: dev,
                    s_count: 1,
                    allocated: true,
                    ..Default::default()
                };
                sb.s_type_len = fs_type.len().min(32);
                sb.s_type[..sb.s_type_len].copy_from_slice(&fs_type[..sb.s_type_len]);
                get_sb(&mut sb);
                *slot = Some(sb);
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }

    pub fn get(&self, handle: usize) -> Option<&SuperBlock> {
        self.superblocks.get(handle).and_then(|s| s.as_ref())
    }
    pub fn get_mut(&mut self, handle: usize) -> Option<&mut SuperBlock> {
        self.superblocks.get_mut(handle).and_then(|s| s.as_mut())
    }

    /// `sput()` (fs/super.c): drop a superblock
    /// reference; at zero the superblock is torn down.
    pub fn sput(&mut self, handle: usize) -> bool {
        let Some(sb) = self.get_mut(handle) else {
            return false;
        };
        if sb.s_count == 0 {
            return false;
        }
        sb.s_count -= 1;
        if sb.s_count == 0 {
            self.superblocks[handle] = None;
        }
        true
    }

    /// `get_superblock()` by root dentry (the
    /// `mnt->mnt_sb` accessor).
    pub fn sb_for_root(&self, root: usize) -> Option<usize> {
        self.superblocks.iter().position(|s| {
            s.as_ref()
                .is_some_and(|sb| sb.allocated && sb.s_root == root)
        })
    }
}

/// `sget_user()` (fs/super.c): sget with an idmap;
/// modeled as `sget` (idmap is a recorded seam).
pub fn sget_user(
    reg: &mut FileSystemRegistry,
    fs_type: &[u8],
    dev: u64,
    get_sb: impl FnOnce(&mut SuperBlock),
) -> Result<usize, i32> {
    reg.sget(fs_type, dev, get_sb)
}

/// `s_is_read_only()` (include/linux/fs.h).
pub fn s_is_read_only(sb: &SuperBlock) -> bool {
    sb.s_flags & super::MS_RDONLY != 0
}

/// `s_is_dev` / `s_is_removed` helpers.
pub fn sb_dev_name(sb: &SuperBlock) -> Option<u64> {
    if sb.s_dev == 0 {
        None
    } else {
        Some(sb.s_dev)
    }
}
