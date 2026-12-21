//! The procfs `ioports`/`iomem` seq dump (kernel/resource.c:93-175):
//! `r_start`/`r_next` pre-order iteration and `r_show`
//! formatting. `MAX_IORES_LEVEL = 8`.

use crate::{ResourceTree, Rid, NIL};

pub const MAX_IORES_LEVEL: usize = 8;

/// One formatted `r_show` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceLine {
    pub buf: [u8; 128],
    pub len: usize,
}

impl ResourceLine {
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

fn push_hex(buf: &mut [u8; 128], len: &mut usize, v: u64, width: usize) {
    let mut tmp = [0u8; 16];
    let mut n = 0;
    let mut x = v;
    loop {
        tmp[n] = b"0123456789abcdef"[(x & 0xf) as usize];
        n += 1;
        x >>= 4;
        if x == 0 {
            break;
        }
    }
    while n < width {
        tmp[n] = b'0';
        n += 1;
    }
    while n > 0 {
        n -= 1;
        buf[*len] = tmp[n];
        *len += 1;
    }
}

impl ResourceTree {
    /// `r_start()` (resource.c:99-113): the `pos`-th resource
    /// in pre-order from `root`'s child chain (0-indexed);
    /// `None` when `pos` runs past the last entry.
    pub fn r_start(&self, root: Rid, pos: u64) -> Option<Rid> {
        let mut l = pos;
        let mut p = self.child(root);
        while p != NIL {
            if l == 0 {
                return Some(p);
            }
            l -= 1;
            p = self.next_resource(p, false, NIL).unwrap_or(NIL);
        }
        None
    }

    /// `r_next()` (resource.c:115-122): the next pre-order
    /// entry, climbing to siblings (subtree_root NULL).
    pub fn r_next(&self, p: Rid) -> Option<Rid> {
        self.next_resource(p, false, NIL)
    }

    /// `r_show()` (resource.c:128-165): the formatted line.
    /// Without `cap_sys_admin` the start/end print as 0.
    /// Depth is capped at `MAX_IORES_LEVEL` parent hops.
    pub fn r_show(&self, root: Rid, r: Rid, cap_sys_admin: bool) -> ResourceLine {
        let rec = self.slot(r).expect("r_show of live resource");
        let mut depth = 0usize;
        let mut p = r;
        while depth < MAX_IORES_LEVEL {
            let parent = self.parent(p);
            if parent == root {
                break;
            }
            depth += 1;
            if parent == NIL {
                break;
            }
            p = parent;
        }
        let width = if self.slots[root as usize].end < 0x10000 {
            4
        } else {
            8
        };
        let (start, end) = if cap_sys_admin {
            (rec.start, rec.end)
        } else {
            (0, 0)
        };
        let mut buf = [0u8; 128];
        let mut len = 0usize;
        for _ in 0..depth * 2 {
            buf[len] = b' ';
            len += 1;
        }
        push_hex(&mut buf, &mut len, start, width);
        buf[len] = b'-';
        len += 1;
        push_hex(&mut buf, &mut len, end, width);
        buf[len] = b' ';
        len += 1;
        buf[len] = b':';
        len += 1;
        buf[len] = b' ';
        len += 1;
        if rec.name_len == 0 {
            buf[len..len + 5].copy_from_slice(b"<BAD>");
            len += 5;
        } else {
            buf[len..len + rec.name_len as usize]
                .copy_from_slice(&rec.name[..rec.name_len as usize]);
            len += rec.name_len as usize;
        }
        buf[len] = b'\n';
        len += 1;
        ResourceLine { buf, len }
    }
}
