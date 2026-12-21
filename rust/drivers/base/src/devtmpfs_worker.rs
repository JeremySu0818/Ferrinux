//! `devtmpfs_work_loop` / `handle_create` /
//! `handle_remove` (drivers/base/devtmpfs.c:160-430)
//! on the fs-core tables: the parent-directory walk
//! (`create_path` / `delete_path`), `vfs_mkdir` /
//! `vfs_mknod` / `vfs_unlink` / `vfs_rmdir`, the
//! `dev_mynode` ownership check, and the request
//! queue drain. `notify_change` is modeled as the
//! direct uid/gid/mode update; `start_creating_path`
//! / `start_removing_path` are modeled as component
//! resolution from the devtmpfs root.

use super::devtmpfs::{devtmpfs_request_mode, DevtmpfsQueue};
use fs_core::create::{vfs_mkdir, vfs_mknod, vfs_rmdir, vfs_unlink};
use fs_core::dentry::DentryTable;
use fs_core::inode::InodeTable;
use fs_core::{NIL, S_IFBLK, S_IFCHR, S_IFMT};

/// `&thread` identity marker stored in `i_private`
/// for kernel-created devtmpfs nodes.
pub const DEVTMPFS_THREAD_TAG: u64 = 0x6465767470746d74; // "devtptmt"

/// The `idx`-th non-empty, non-`.` component of a
/// slash-separated name.
fn component_at(name: &[u8], idx: usize) -> Option<&[u8]> {
    let mut seen = 0usize;
    for part in name.split(|b| *b == b'/') {
        if part.is_empty() || part == b"." {
            continue;
        }
        if seen == idx {
            return Some(part);
        }
        seen += 1;
    }
    None
}

fn component_count(name: &[u8]) -> usize {
    name.split(|b| *b == b'/')
        .filter(|c| !c.is_empty() && *c != b".")
        .count()
}

/// Resolve the first `n` components of `name` from
/// `root`.
fn resolve_prefix(dentries: &DentryTable, root: usize, name: &[u8], n: usize) -> Option<usize> {
    let mut cur = root;
    for i in 0..n {
        cur = dentries.d_lookup(cur, component_at(name, i)?)?;
    }
    Some(cur)
}

fn root_sb(inodes: &InodeTable, dentries: &DentryTable, root: usize) -> Option<usize> {
    let d = dentries.get(root)?;
    inodes.get(d.d_inode).map(|i| i.i_sb)
}

/// `dev_mkdir` + `create_path` (devtmpfs.c:255-280):
/// create every missing parent directory of `name`
/// with mode 0755, tolerating `-EEXIST`.
fn create_parents(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    root: usize,
    name: &[u8],
) -> i32 {
    let n = component_count(name);
    if n <= 1 {
        return 0;
    }
    let Some(sb) = root_sb(inodes, dentries, root) else {
        return -2; // -ENOENT
    };
    for i in 1..n {
        let parent = resolve_prefix(dentries, root, name, i - 1).unwrap_or(root);
        let comp = component_at(name, i - 1).unwrap();
        let child = match dentries.d_lookup(parent, comp) {
            Some(d) => d,
            None => match dentries.d_alloc(parent, comp) {
                Ok(d) => d,
                Err(e) => return e,
            },
        };
        let err = vfs_mkdir(inodes, dentries, parent, child, 0o755, |inodes, _p| {
            inodes.new_inode(sb)
        });
        if err != 0 && err != -17 {
            return err;
        }
        // `dev_mkdir` marks kernel-created inodes.
        if let Some(d) = dentries.get(child) {
            if let Some(inode) = inodes.get_mut(d.d_inode) {
                inode.i_private = DEVTMPFS_THREAD_TAG;
            }
        }
    }
    0
}

/// `handle_create()` (devtmpfs.c:282): create parent
/// directories if needed, `vfs_mknod` the leaf with
/// `devt`, apply uid/gid/mode, and mark the inode
/// as kernel-created.
#[allow(clippy::too_many_arguments)] // the pinned handle_create context
pub fn handle_create(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    root: usize,
    name: &[u8],
    mode: u32,
    uid: u32,
    gid: u32,
    devt: u64,
) -> i32 {
    let n = component_count(name);
    if n == 0 {
        return -2; // -ENOENT
    }
    let err = create_parents(inodes, dentries, root, name);
    if err != 0 {
        return err;
    }
    let parent = resolve_prefix(dentries, root, name, n - 1).unwrap_or(root);
    let leaf_comp = component_at(name, n - 1).unwrap();
    let leaf = match dentries.d_lookup(parent, leaf_comp) {
        Some(d) => d,
        None => match dentries.d_alloc(parent, leaf_comp) {
            Ok(d) => d,
            Err(e) => return e,
        },
    };
    let Some(sb) = root_sb(inodes, dentries, root) else {
        return -2;
    };
    let err = vfs_mknod(inodes, dentries, parent, leaf, mode, devt, |inodes, _p| {
        inodes.new_inode(sb)
    });
    if err != 0 {
        return err;
    }
    if let Some(d) = dentries.get(leaf) {
        if let Some(inode) = inodes.get_mut(d.d_inode) {
            inode.i_mode = mode;
            inode.i_uid = uid;
            inode.i_gid = gid;
            inode.i_private = DEVTMPFS_THREAD_TAG;
        }
    }
    0
}

/// `dev_mynode()` (devtmpfs.c:360): the inode was
/// created by the devtmpfs thread, its type matches
/// the device class, and its `rdev` matches `devt`.
fn dev_mynode(inode: &fs_core::inode::Inode, is_block: bool, devt: u64) -> bool {
    if inode.i_private != DEVTMPFS_THREAD_TAG {
        return false;
    }
    let want = if is_block { S_IFBLK } else { S_IFCHR };
    if inode.i_mode & S_IFMT != want {
        return false;
    }
    inode.i_rdev == devt
}

/// `handle_remove()` (devtmpfs.c:385): if the node is
/// ours, reset its permissions and `vfs_unlink` it,
/// then `delete_path` the now-empty parents.
pub fn handle_remove(
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    root: usize,
    name: &[u8],
    is_block: bool,
    devt: u64,
) -> i32 {
    let n = component_count(name);
    if n == 0 {
        return -2;
    }
    let Some(leaf) = resolve_prefix(dentries, root, name, n) else {
        return -2;
    };
    let parent = resolve_prefix(dentries, root, name, n - 1).unwrap_or(root);
    let Some(d) = dentries.get(leaf) else {
        return -2;
    };
    let inode_handle = d.d_inode;
    let mut err = 0;
    let mut deleted = false;
    if let Some(inode) = inodes.get(inode_handle) {
        if dev_mynode(inode, is_block, devt) {
            // Reset permissions for hardlink holders.
            if let Some(inode) = inodes.get_mut(inode_handle) {
                inode.i_uid = 0;
                inode.i_gid = 0;
                inode.i_mode &= !0o777;
            }
            err = vfs_unlink(inodes, dentries, parent, leaf);
            if err == 0 || err == -2 {
                deleted = true;
            }
            if err != 0 && err != -2 {
                return err;
            }
        }
    }
    if !deleted {
        return err;
    }
    // delete_path: rmdir parents innermost-first,
    // stopping at the first failure.
    for i in (1..n).rev() {
        let grandparent = resolve_prefix(dentries, root, name, i - 1).unwrap_or(root);
        let Some(dir_d) = resolve_prefix(dentries, root, name, i) else {
            break;
        };
        let owned = inodes
            .get(dentries.get(dir_d).map(|d| d.d_inode).unwrap_or(NIL))
            .is_some_and(|inode| inode.i_private == DEVTMPFS_THREAD_TAG);
        if !owned {
            break;
        }
        if vfs_rmdir(inodes, dentries, grandparent, dir_d) != 0 {
            break;
        }
    }
    err
}

/// `devtmpfs_work_loop()` (devtmpfs.c:430): drain the
/// request queue, dispatching creates and deletes.
/// Returns one result per request, in queue order
/// (capacity matches the queue's 16 slots). `devt`
/// is the `dev->devt` seam applied to every request.
pub fn devtmpfs_work_loop(
    queue: &mut DevtmpfsQueue,
    inodes: &mut InodeTable,
    dentries: &mut DentryTable,
    root: usize,
    devt: u64,
) -> ([i32; 16], usize) {
    let mut results = [0i32; 16];
    let mut count = 0;
    while let Some(req) = queue.drain_one() {
        if count >= results.len() {
            break;
        }
        let name = &req.name[..req.name_len];
        results[count] = if req.create {
            handle_create(
                inodes,
                dentries,
                root,
                name,
                devtmpfs_request_mode(&req),
                req.uid,
                req.gid,
                devt,
            )
        } else {
            handle_remove(inodes, dentries, root, name, req.is_block, devt)
        };
        count += 1;
    }
    (results, count)
}
