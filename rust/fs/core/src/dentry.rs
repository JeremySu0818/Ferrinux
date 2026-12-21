//! `struct dentry` (fs/dcache.c, include/linux/dcache.h):
//! allocation, instantiate, add, put/get, drop.

use super::{
    DCACHE_DISCONNECTED, DCACHE_REFERENCED, ENOMEM, MAX_DENTRIES, NAME_MAX, NIL,
};

/// `struct dentry` value model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dentry {
    pub name: [u8; 64],
    pub name_len: usize,
    /// Parent dentry handle.
    pub parent: usize,
    /// Attached inode, or `NIL` for a negative dentry.
    pub d_inode: usize,
    pub sb: usize,
    pub d_flags: u32,
    pub d_seq: u32,
    pub d_fsdata: u64,
    /// Reference count (`d_count`).
    pub count: u32,
    pub hashed: bool,
    pub allocated: bool,
    /// Set by `d_drop()` (the model tracks hash
    /// membership explicitly; v7.3.9 has no flag bit).
    pub unhashed: bool,
}

impl Default for Dentry {
    fn default() -> Self {
        Dentry {
            name: [0; 64],
            name_len: 0,
            parent: NIL,
            d_inode: NIL,
            sb: NIL,
            d_flags: 0,
            d_seq: 0,
            d_fsdata: 0,
            count: 0,
            hashed: false,
            allocated: false,
            unhashed: false,
        }
    }
}

impl Dentry {
    pub fn is_negative(&self) -> bool {
        self.d_inode == NIL
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

/// The dentry table (hash chain modeled as a linear
/// scan over the parent's children).
#[derive(Clone, Debug)]
pub struct DentryTable {
    pub dentries: [Option<Dentry>; MAX_DENTRIES],
}

impl Default for DentryTable {
    fn default() -> Self {
        DentryTable {
            dentries: core::array::from_fn(|_| None),
        }
    }
}

impl DentryTable {
    /// `d_alloc()` (fs/dcache.c): allocate an unhashed
    /// dentry for `name` under `parent`.
    pub fn d_alloc(&mut self, parent: usize, name: &[u8]) -> Result<usize, i32> {
        if name.len() > NAME_MAX || name.len() > 64 {
            return Err(-36); // -ENAMETOOLONG
        }
        for (i, slot) in self.dentries.iter_mut().enumerate() {
            if slot.is_none() {
                let mut d = Dentry {
                    parent,
                    count: 1,
                    allocated: true,
                    ..Default::default()
                };
                d.name_len = name.len();
                d.name[..name.len()].copy_from_slice(name);
                *slot = Some(d);
                return Ok(i);
            }
        }
        Err(ENOMEM)
    }

    pub fn get(&self, handle: usize) -> Option<&Dentry> {
        self.dentries.get(handle).and_then(|s| s.as_ref())
    }
    pub fn get_mut(&mut self, handle: usize) -> Option<&mut Dentry> {
        self.dentries.get_mut(handle).and_then(|s| s.as_mut())
    }

    /// `d_instantiate()` (fs/dcache.c): attach an inode
    /// to a (negative) dentry.
    pub fn d_instantiate(&mut self, handle: usize, inode: usize) {
        if let Some(d) = self.get_mut(handle) {
            d.d_inode = inode;
            d.d_flags |= DCACHE_REFERENCED;
        }
    }

    /// `d_add()` (fs/dcache.c): instantiate and hash a
    /// dentry under its parent.
    pub fn d_add(&mut self, handle: usize, inode: usize) {
        self.d_instantiate(handle, inode);
        if let Some(d) = self.get_mut(handle) {
            d.hashed = true;
            d.unhashed = false;
        }
    }

    /// `dget()` (fs/dcache.c): take a reference.
    pub fn dget(&mut self, handle: usize) -> Option<usize> {
        if let Some(d) = self.get_mut(handle) {
            d.count += 1;
            Some(handle)
        } else {
            None
        }
    }

    /// `dput()` (fs/dcache.c): drop a reference; at
    /// zero the dentry is freed (negative dentries are
    /// dropped, positive ones kept for the model —
    /// `d_drop` handles the eviction).
    pub fn dput(&mut self, handle: usize) -> bool {
        let Some(d) = self.get_mut(handle) else {
            return false;
        };
        if d.count == 0 {
            return false;
        }
        d.count -= 1;
        if d.count == 0 && d.is_negative() {
            self.dentries[handle] = None;
        }
        true
    }

    /// `d_drop()` (fs/dcache.c): unhash a dentry.
    pub fn d_drop(&mut self, handle: usize) {
        if let Some(d) = self.get_mut(handle) {
            d.hashed = false;
            d.unhashed = true;
        }
    }

    /// `d_invalidate()` (fs/dcache.c): disconnect a
    /// dentry from its parent.
    pub fn d_invalidate(&mut self, handle: usize) {
        if let Some(d) = self.get_mut(handle) {
            d.d_flags |= DCACHE_DISCONNECTED;
        }
    }

    /// `d_lookup()` (fs/dcache.c): find a hashed child
    /// of `parent` named `name`.
    pub fn d_lookup(&self, parent: usize, name: &[u8]) -> Option<usize> {
        for (i, slot) in self.dentries.iter().enumerate() {
            if let Some(d) = slot {
                if d.allocated && d.hashed && d.parent == parent && d.name_str() == name {
                    return Some(i);
                }
            }
        }
        None
    }

    /// `d_find_alias()` (fs/dcache.c): find a dentry
    /// already attached to `inode`.
    pub fn d_find_alias(&self, inode: usize) -> Option<usize> {
        for (i, slot) in self.dentries.iter().enumerate() {
            if let Some(d) = slot {
                if d.allocated && d.d_inode == inode {
                    return Some(i);
                }
            }
        }
        None
    }

    pub fn allocated_count(&self) -> usize {
        self.dentries.iter().filter(|s| s.is_some()).count()
    }
}

/// `dput` for a NIL handle is a no-op success.
pub fn dput_nil(handle: usize) -> bool {
    handle == NIL
}
