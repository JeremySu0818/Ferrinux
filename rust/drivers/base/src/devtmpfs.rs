//! devtmpfs node request construction
//! (drivers/base/devtmpfs.c:160-320): the create/delete
//! request builders (thread gate, mode defaults, device
//! type bits), the parent-directory walk of
//! `create_path`, and the request queue. The VFS
//! submission (`dev_mkdir` / `vfs_mknod` / `notify_change`)
//! is a caller seam — no VFS core exists yet.
//!
//! Mode bits: `S_IFCHR` 0o020000, `S_IFBLK` 0o060000.

pub const S_IFCHR: u32 = 0o020000;
pub const S_IFBLK: u32 = 0o060000;
/// Default request mode when the devnode supplies none.
pub const DEVTMPFS_DEFAULT_MODE: u32 = 0o600;
/// Parent directory mode used by `create_path`.
pub const DEVTMPFS_DIR_MODE: u32 = 0o755;

/// A `struct req` (devtmpfs.c): one pending node op.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevtmpfsReq {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// The devnode name (caller-supplied; empty = none).
    pub name: [u8; 64],
    pub name_len: usize,
    pub is_block: bool,
    /// Create (`true`) or delete (`false`).
    pub create: bool,
}

impl Default for DevtmpfsReq {
    fn default() -> Self {
        DevtmpfsReq {
            mode: 0,
            uid: 0,
            gid: 0,
            name: [0; 64],
            name_len: 0,
            is_block: false,
            create: false,
        }
    }
}

/// `devtmpfs_create_node()` (devtmpfs.c:160): build a
/// create request. Returns `None` when the devtmpfs
/// thread is not running (no-op success upstream) or
/// the devnode name is missing (`-ENOMEM` upstream).
pub fn devtmpfs_create_node(
    thread_running: bool,
    devnode: Option<(&[u8], u32, u32, u32)>,
    is_blockdev: bool,
) -> Result<Option<DevtmpfsReq>, i32> {
    if !thread_running {
        return Ok(None);
    }
    let Some((name, mode, uid, gid)) = devnode else {
        return Err(-12); // -ENOMEM
    };
    if name.len() > req_name_capacity() {
        return Err(-36); // -ENAMETOOLONG (model capacity)
    }
    let mut req = DevtmpfsReq {
        mode: if mode == 0 { DEVTMPFS_DEFAULT_MODE } else { mode },
        uid,
        gid,
        name_len: name.len(),
        is_block: is_blockdev,
        create: true,
        ..Default::default()
    };
    req.name[..req.name_len].copy_from_slice(name);
    Ok(Some(req))
}

/// `devtmpfs_delete_node()` (devtmpfs.c:206): build a
/// delete request (mode 0).
pub fn devtmpfs_delete_node(thread_running: bool, devnode: Option<&[u8]>) -> Result<Option<DevtmpfsReq>, i32> {
    if !thread_running {
        return Ok(None);
    }
    let Some(name) = devnode else {
        return Err(-12);
    };
    if name.len() > req_name_capacity() {
        return Err(-36); // -ENAMETOOLONG (model capacity)
    }
    let mut req = DevtmpfsReq {
        name_len: name.len(),
        ..Default::default()
    };
    req.name[..req.name_len].copy_from_slice(name);
    Ok(Some(req))
}

/// The fixed devnode-name capacity of the model
/// `DevtmpfsReq` (upstream allocates the string
/// dynamically).
pub const fn req_name_capacity() -> usize {
    64
}

/// The full inode mode for a create request:
/// `mode | S_IFBLK` for block devices, `| S_IFCHR`
/// otherwise.
pub fn devtmpfs_request_mode(req: &DevtmpfsReq) -> u32 {
    if req.is_block {
        req.mode | S_IFBLK
    } else {
        req.mode | S_IFCHR
    }
}

/// `create_path()` (devtmpfs.c:245): the parent
/// directories of `nodepath`, each truncated at the
/// next `/` (the final component is not a directory).
/// Returns the parent paths in creation order plus
/// an overflow flag (set when a parent was dropped
/// for exceeding the fixed 8-entry / 128-byte model
/// capacity — upstream allocates dynamically).
pub fn create_path_parents(nodepath: &[u8]) -> ([([u8; 128], usize); 8], bool) {
    let mut out = [([0u8; 128], 0usize); 8];
    let mut overflow = false;
    let mut count = 0usize;
    let mut start = 0usize;
    for (i, &b) in nodepath.iter().enumerate() {
        if b == b'/' && i > start {
            // A parent directory ends here (skip leading
            // slash runs and the trailing separator).
            let parent = &nodepath[..i];
            if count >= out.len() || parent.len() > 128 {
                overflow = true;
            } else {
                out[count].0[..parent.len()].copy_from_slice(parent);
                out[count].1 = parent.len();
                count += 1;
            }
            start = i + 1;
        }
    }
    (out, overflow)
}

/// The pending request queue (the devtmpfs workqueue).
#[derive(Clone, Copy, Debug, Default)]
pub struct DevtmpfsQueue {
    pub pending: [Option<DevtmpfsReq>; 16],
    pub count: usize,
}

impl DevtmpfsQueue {
    /// `devtmpfs_submit_req()`: enqueue a request.
    pub fn submit(&mut self, req: DevtmpfsReq) -> i32 {
        if self.count >= self.pending.len() {
            return -28; // -ENOSPC (queue full)
        }
        self.pending[self.count] = Some(req);
        self.count += 1;
        0
    }

    /// Drain one request (the worker's pop).
    pub fn drain_one(&mut self) -> Option<DevtmpfsReq> {
        if self.count == 0 {
            return None;
        }
        let req = self.pending[0];
        self.pending.copy_within(1.., 0);
        self.pending[self.count - 1] = None;
        self.count -= 1;
        req
    }
}
