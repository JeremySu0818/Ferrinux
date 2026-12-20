//! Generic netlink family registry — `net/netlink/genetlink.c`
//! (pinned v7.3.9): `genl_register_family` /
//! `genl_unregister_family` / `genl_init`.
//!
//! The registry is an idr over family ids: ids are allocated
//! cyclically from `GENL_START_ALLOC` (19) to `GENL_MAX_ID`
//! (1023), with the controller family (`nlctrl`) pinned to
//! `GENL_ID_CTRL` (16). Registration validates the ops
//! (`genl_validate_ops`) and rejects duplicate names with
//! `-EEXIST`. The boot-visible effect exercised here is the
//! real registration state the `taskstats_init` print is
//! gated on (kernel/taskstats.c:688); the netlink socket
//! receive path is the recorded honest absence.

/// `-EEXIST` (errno.h).
pub const EEXIST: i32 = -17;
/// `-EINVAL` (errno.h).
pub const EINVAL: i32 = -22;
/// `-ENOENT` (errno.h).
pub const ENOENT: i32 = -2;
/// `-ENOSPC` (errno.h).
pub const ENOSPC: i32 = -28;

/// `GENL_START_ALLOC` (include/uapi/linux/genetlink.h):
/// `NLMSG_MIN_TYPE + 3`.
pub const GENL_START_ALLOC: u32 = 19;
/// `GENL_MAX_ID`.
pub const GENL_MAX_ID: u32 = 1023;
/// `GENL_ID_CTRL` (`NLMSG_MIN_TYPE`).
pub const GENL_ID_CTRL: u32 = 16;
/// `GENL_NAMSIZ`.
pub const GENL_NAMSIZ: usize = 32;
/// `GENL_ADMIN_PERM`.
pub const GENL_ADMIN_PERM: u32 = 0x01;
/// `GENL_CMD_CAP_DO`.
pub const GENL_CMD_CAP_DO: u32 = 0x02;
/// `GENL_CMD_CAP_DUMP`.
pub const GENL_CMD_CAP_DUMP: u32 = 0x04;

/// `GENL_DONT_VALIDATE_STRICT`.
pub const GENL_DONT_VALIDATE_STRICT: u32 = 0x01;
/// `GENL_DONT_VALIDATE_DUMP`.
pub const GENL_DONT_VALIDATE_DUMP: u32 = 0x02;

/// One `struct genl_ops` entry. `validate` carries the
/// `GENL_DONT_VALIDATE_*` bits (0 = strict validation);
/// `doit`/`dumpit` record handler presence for the
/// `genl_validate_ops` capability check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenlOp {
    pub cmd: u32,
    pub flags: u32,
    pub validate: u32,
    pub has_doit: bool,
    pub has_dumpit: bool,
    pub maxattr: u32,
}

impl GenlOp {
    pub const fn new(
        cmd: u32,
        flags: u32,
        validate: u32,
        has_doit: bool,
        has_dumpit: bool,
    ) -> Self {
        GenlOp {
            cmd,
            flags,
            validate,
            has_doit,
            has_dumpit,
            maxattr: 0,
        }
    }
}

/// One `struct genl_family` (the subset the boot era uses:
/// no small/split ops, no per-family module).
#[derive(Clone, Debug)]
pub struct GenlFamily {
    pub name: [u8; GENL_NAMSIZ],
    pub name_len: usize,
    pub version: u32,
    pub ops: [GenlOp; 8],
    pub n_ops: usize,
    pub resv_start_op: u32,
    pub netnsok: bool,
    pub n_mcgrps: u32,
    pub id: i32,
}

impl GenlFamily {
    pub const fn empty() -> Self {
        GenlFamily {
            name: [0; GENL_NAMSIZ],
            name_len: 0,
            version: 0,
            ops: [GenlOp::new(0, 0, 0, false, false); 8],
            n_ops: 0,
            resv_start_op: 0,
            netnsok: false,
            n_mcgrps: 0,
            id: -1,
        }
    }

    pub fn set_name(&mut self, name: &[u8]) -> Result<(), i32> {
        if name.is_empty() || name.len() >= GENL_NAMSIZ {
            return Err(EINVAL);
        }
        self.name[..name.len()].copy_from_slice(name);
        self.name_len = name.len();
        Ok(())
    }

    pub fn name_bytes(&self) -> &[u8] {
        &self.name[..self.name_len]
    }

    pub fn push_op(&mut self, op: GenlOp) -> Result<(), i32> {
        if self.n_ops >= self.ops.len() {
            return Err(ENOSPC);
        }
        self.ops[self.n_ops] = op;
        self.n_ops += 1;
        Ok(())
    }
}

/// The controller family `nlctrl` (genetlink.c:1813):
/// `CTRL_CMD_GETFAMILY` (do + dump), `CTRL_CMD_GETPOLICY`
/// (dump), `resv_start_op = CTRL_CMD_GETPOLICY + 1`,
/// one multicast group ("notify"), version 2, id pinned to
/// `GENL_ID_CTRL`.
pub fn genl_ctrl_family() -> GenlFamily {
    let mut fam = GenlFamily::empty();
    fam.set_name(b"nlctrl").expect("static name fits");
    fam.version = 0x2;
    fam.resv_start_op = 5; // CTRL_CMD_GETPOLICY (4) + 1
    fam.netnsok = true;
    fam.n_mcgrps = 1;
    // CTRL_CMD_GETFAMILY = 4, CTRL_CMD_GETPOLICY = 5.
    fam.push_op(GenlOp::new(
        4,
        GENL_CMD_CAP_DO,
        GENL_DONT_VALIDATE_STRICT,
        true,
        false,
    ))
    .expect("static ops fit");
    fam.push_op(GenlOp::new(
        4,
        GENL_CMD_CAP_DUMP,
        GENL_DONT_VALIDATE_DUMP,
        false,
        true,
    ))
    .expect("static ops fit");
    fam.push_op(GenlOp::new(5, GENL_CMD_CAP_DUMP, 0, false, true))
        .expect("static ops fit");
    fam
}

/// `genl_validate_ops` (genetlink.c:568): every op must
/// carry a DO or DUMP capability, ops at or above
/// `resv_start_op` must not carry a validate flag, and no
/// two ops may share a command id.
pub fn genl_validate_ops(family: &GenlFamily) -> Result<(), i32> {
    for i in 0..family.n_ops {
        let op = &family.ops[i];
        if op.flags & (GENL_CMD_CAP_DO | GENL_CMD_CAP_DUMP) == 0 {
            return Err(EINVAL);
        }
        if op.cmd >= family.resv_start_op && op.validate != 0 {
            return Err(EINVAL);
        }
        for j in (i + 1)..family.n_ops {
            if family.ops[j].cmd == op.cmd && family.ops[j].flags == op.flags {
                // Split ops (same cmd, different capability)
                // are legitimate; identical cmd+flags is not.
                return Err(EINVAL);
            }
        }
    }
    Ok(())
}

/// The family idr: at most 32 registered families (the boot
/// era registers a handful; overflow is `-ENOSPC`, fail-loud).
#[derive(Clone, Debug)]
pub struct GenlRegistry {
    pub families: [Option<GenlFamily>; 32],
    pub n_families: usize,
    pub next_id: u32,
}

impl GenlRegistry {
    pub const fn new() -> Self {
        GenlRegistry {
            families: [const { None }; 32],
            n_families: 0,
            next_id: GENL_START_ALLOC,
        }
    }

    pub fn find_by_name(&self, name: &[u8]) -> Option<usize> {
        self.families
            .iter()
            .position(|slot| matches!(slot, Some(f) if f.name_bytes() == name))
    }

    pub fn find_by_id(&self, id: i32) -> Option<usize> {
        self.families
            .iter()
            .position(|slot| matches!(slot, Some(f) if f.id == id))
    }

    /// Cyclic id allocation in `[GENL_START_ALLOC, GENL_MAX_ID]`
    /// (`idr_alloc_cyclic`).
    fn alloc_id(&mut self) -> Result<u32, i32> {
        for _ in 0..(GENL_MAX_ID - GENL_START_ALLOC + 1) {
            let id = self.next_id;
            self.next_id = if id >= GENL_MAX_ID {
                GENL_START_ALLOC
            } else {
                id + 1
            };
            if self.find_by_id(id as i32).is_none() {
                return Ok(id);
            }
        }
        Err(ENOSPC)
    }

    /// `genl_register_family` (genetlink.c:777): validate,
    /// reject duplicate names, allocate an id (pinned for
    /// `nlctrl`), store the family. Returns the assigned id.
    pub fn genl_register_family(&mut self, family: &mut GenlFamily) -> Result<i32, i32> {
        genl_validate_ops(family)?;
        if self.find_by_name(family.name_bytes()).is_some() {
            return Err(EEXIST);
        }
        if self.n_families >= self.families.len() {
            return Err(ENOSPC);
        }
        let id = if family.name_bytes() == b"nlctrl" {
            if self.find_by_id(GENL_ID_CTRL as i32).is_some() {
                return Err(EEXIST);
            }
            GENL_ID_CTRL
        } else {
            self.alloc_id()?
        };
        family.id = id as i32;
        self.families[self.n_families] = Some(family.clone());
        self.n_families += 1;
        Ok(id as i32)
    }

    /// `genl_unregister_family` (genetlink.c:845): remove by
    /// id. Returns 0 on success, `-ENOENT` when absent.
    pub fn genl_unregister_family(&mut self, id: i32) -> Result<(), i32> {
        let idx = self.find_by_id(id).ok_or(ENOENT)?;
        self.families[idx] = None;
        self.n_families -= 1;
        // Compact (preserves registration order).
        let mut write = idx;
        for read in (idx + 1)..self.families.len() {
            if self.families[read].is_some() {
                self.families[write] = self.families[read].take();
                self.families[read] = None;
                write += 1;
            }
        }
        Ok(())
    }
}

impl Default for GenlRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// `genl_init` (genetlink.c:1926, core_initcall): register
/// the controller family. The pernet netlink socket leg is
/// the recorded honest absence (no net_device era yet).
pub fn genl_init(reg: &mut GenlRegistry) -> Result<(), i32> {
    let mut ctrl = genl_ctrl_family();
    reg.genl_register_family(&mut ctrl).map(|_| ())
}
