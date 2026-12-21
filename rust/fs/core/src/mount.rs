//! `struct vfsmount` (fs/mount.c, include/linux/mount.h):
//! mount table, mount_nodev, mount binding.

use super::{EINVAL, ENOMEM, MAX_MOUNTS};

/// `struct vfsmount` value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vfsmount {
    /// Root dentry of this mount.
    pub mnt_root: usize,
    /// Owning superblock.
    pub mnt_sb: usize,
    /// Parent mount (NIL for the root mount).
    pub mnt_parent: usize,
    /// Dentry in the parent where this mount is bound.
    pub mnt_mountpoint: usize,
    pub mnt_flags: u32,
    pub mnt_id: u32,
    /// `mnt_id_unique` (fs/mount.h): unique until
    /// reboot, from the global `mnt_id_ctr`.
    pub mnt_id_unique: u64,
    pub mnt_devname: [u8; 32],
    pub mnt_devname_len: usize,
    pub mnt_count: u32,
    pub allocated: bool,
}

/// The mount table.
#[derive(Clone, Debug)]
pub struct MountTable {
    pub mounts: [Option<Vfsmount>; MAX_MOUNTS],
    pub next_id: u32,
    /// The global `mnt_id_ctr` (fs/namespace.c).
    pub next_unique: u64,
}

impl Default for MountTable {
    fn default() -> Self {
        MountTable {
            mounts: core::array::from_fn(|_| None),
            next_id: 1,
            next_unique: 1,
        }
    }
}

impl MountTable {
    /// `alloc_vfsmnt()` (fs/mount.c): take a free slot
    /// with a fresh `mnt_id`.
    pub fn alloc_vfsmnt(&mut self) -> Result<usize, i32> {
        for (i, slot) in self.mounts.iter_mut().enumerate() {
            if slot.is_none() {
                // `mnt_alloc_id()`: the `mnt_id` is
                // xa-allocated; `mnt_id_unique` is the
                // global monotonic counter.
                *slot = Some(Vfsmount {
                    mnt_id: self.next_id,
                    mnt_id_unique: self.next_unique,
                    mnt_count: 1,
                    allocated: true,
                    ..Default::default()
                });
                self.next_id += 1;
                self.next_unique += 1;
                return Ok(i);
            }
        }
        Err(-ENOMEM)
    }

    pub fn get(&self, handle: usize) -> Option<&Vfsmount> {
        self.mounts.get(handle).and_then(|s| s.as_ref())
    }
    pub fn get_mut(&mut self, handle: usize) -> Option<&mut Vfsmount> {
        self.mounts.get_mut(handle).and_then(|s| s.as_mut())
    }

    /// `mntget()` (fs/mount.c): bump the reference count.
    pub fn mntget(&mut self, handle: usize) -> bool {
        if let Some(m) = self.get_mut(handle) {
            m.mnt_count += 1;
            true
        } else {
            false
        }
    }

    /// `mntput()` (fs/mount.c): drop a reference; at
    /// zero free the mount.
    pub fn mntput(&mut self, handle: usize) -> bool {
        let Some(m) = self.get_mut(handle) else {
            return false;
        };
        if m.mnt_count == 0 {
            return false;
        }
        m.mnt_count -= 1;
        if m.mnt_count == 0 {
            self.mounts[handle] = None;
        }
        true
    }

    /// `mount_nodev()` (fs/super.c): create a mount
    /// from a superblock for a nodev filesystem (no
    /// backing device).
    pub fn mount_nodev(
        &mut self,
        sb: usize,
        root: usize,
        flags: u32,
    ) -> Result<usize, i32> {
        let handle = self.alloc_vfsmnt()?;
        let m = self.mounts[handle].as_mut().unwrap();
        m.mnt_sb = sb;
        m.mnt_root = root;
        m.mnt_flags = flags;
        Ok(handle)
    }

    /// `mount_bind()` (fs/mount.c): bind `mnt` onto
    /// `mountpoint` in `parent`.
    pub fn mount_bind(
        &mut self,
        mnt: usize,
        parent: usize,
        mountpoint: usize,
    ) -> Result<usize, i32> {
        if self.get(mnt).is_none() {
            return Err(-EINVAL);
        }
        let src = self.mounts[mnt].unwrap();
        let (sb, root, flags) = (src.mnt_sb, src.mnt_root, src.mnt_flags);
        let handle = self.alloc_vfsmnt()?;
        let m = self.mounts[handle].as_mut().unwrap();
        m.mnt_sb = sb;
        m.mnt_root = root;
        m.mnt_parent = parent;
        m.mnt_mountpoint = mountpoint;
        m.mnt_flags = flags;
        Ok(handle)
    }

    /// `lookup_mnt` by id.
    pub fn find_by_id(&self, id: u32) -> Option<usize> {
        self.mounts
            .iter()
            .position(|m| m.as_ref().is_some_and(|m| m.allocated && m.mnt_id == id))
    }

    pub fn allocated_count(&self) -> usize {
        self.mounts.iter().filter(|s| s.is_some()).count()
    }
}

/// `struct path` value model (fs/namei.c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Path {
    pub mnt: usize,
    pub dentry: usize,
}
