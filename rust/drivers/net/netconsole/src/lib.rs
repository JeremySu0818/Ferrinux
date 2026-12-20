//! `drivers/net/netconsole.c` subset (pinned v7.3.9).
//!
//! Functional model of `init_netconsole` and the legs it drives
//! on the reference configuration (`CONFIG_NETCONSOLE=y`,
//! `CONFIG_NETCONSOLE_DYNAMIC` unset, `CONFIG_IPV6` set):
//!
//! - the `netconsole=` cmdline `__setup` value, split on `;`
//!   into per-target configs (`alloc_param_target`);
//! - `netconsole_parser_cmdline`: `[src-port]@[src-ip]/[dev|mac],
//!   [tgt-port]@<tgt-ip>[/tgt-mac]`, with `+`/`r` prefixes;
//! - `netpoll_setup` binding model (dev_name or dev_mac present);
//! - the `target_list`, the `netconsole` workqueue
//!   (`alloc_workqueue("netconsole", WQ_UNBOUND, 0)`), the
//!   `netconsole_netdev_notifier` registration, and the
//!   `dynamic_netconsole_init` no-op for the non-dynamic build;
//! - conditional `register_console` of the `netcon_ext` /
//!   `netcon` consoles, gated on `console_type_needed`.
//!
//! The `network logging started` print is emitted by the
//! payload only when `init_netconsole` returns success here.
//!
//! Honest absences: `netpoll_setup`'s real `dev_get_by_name`
//! binding (no net_device core exists yet — presence of a
//! dev_name or a valid dev_mac models the lookup), packet
//! emission (`write_msg`/`netpoll_send_*`), configfs dynamic
//! reconfiguration, and the skb-pool refill work. The
//! `netconsole_netdev_event` deactivation/resume transitions
//! are modeled; their packet paths are not.

#![no_std]

pub const MAX_PARAM_LENGTH: usize = 256;
pub const IFNAMSIZ: usize = 16;
pub const ETH_ALEN: usize = 6;
pub const MAX_TARGETS: usize = 16;

/// `CONS_BASIC` / `CONS_EXTENDED` (netconsole.c:2742-2752).
pub const CONS_BASIC: u32 = 1 << 0;
pub const CONS_EXTENDED: u32 = 1 << 1;

pub const EINVAL: i32 = 22;
pub const ENOMEM: i32 = 12;
pub const ENODEV: i32 = 19;
pub const EBUSY: i32 = 16;
pub const ENOENT: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InetAddr {
    V4([u8; 4]),
    V6([u8; 16]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    Disabled,
    Enabled,
    Deactivated,
}

/// `struct netpoll` subset: the fields `netconsole_parser_cmdline`
/// and `netcons_netpoll_setup` touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Netpoll {
    pub dev_name: [u8; IFNAMSIZ],
    pub dev_name_len: usize,
    pub dev_mac: [u8; ETH_ALEN],
    pub local_ip: InetAddr,
    pub remote_ip: InetAddr,
    pub ipv6: bool,
    pub local_port: u16,
    pub remote_port: u16,
    pub remote_mac: [u8; ETH_ALEN],
}

impl Default for Netpoll {
    fn default() -> Self {
        Netpoll {
            dev_name: [0; IFNAMSIZ],
            dev_name_len: 0,
            dev_mac: [0xff; ETH_ALEN], // eth_broadcast_addr
            local_ip: InetAddr::V4([0; 4]),
            remote_ip: InetAddr::V4([0; 4]),
            ipv6: false,
            local_port: 0,
            remote_port: 0,
            remote_mac: [0; ETH_ALEN],
        }
    }
}

/// `struct netconsole_target` subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetconsoleTarget {
    pub extended: bool,
    pub release: bool,
    pub state: TargetState,
    pub np: Netpoll,
    /// `resume_wq` queued flag (netdev REGISTER/CHANGENAME leg).
    pub resume_queued: bool,
}

impl Default for NetconsoleTarget {
    fn default() -> Self {
        Self::new()
    }
}

impl NetconsoleTarget {
    pub const fn new() -> Self {
        NetconsoleTarget {
            extended: false,
            release: false,
            state: TargetState::Disabled,
            np: Netpoll {
                dev_name: [0; IFNAMSIZ],
                dev_name_len: 0,
                dev_mac: [0xff; ETH_ALEN],
                local_ip: InetAddr::V4([0; 4]),
                remote_ip: InetAddr::V4([0; 4]),
                ipv6: false,
                local_port: 0,
                remote_port: 0,
                remote_mac: [0; ETH_ALEN],
            },
            resume_queued: false,
        }
    }
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// `mac_pton` (lib/net_utils.c): `xx:xx:xx:xx:xx:xx`.
pub fn mac_pton(s: &[u8]) -> Option<[u8; ETH_ALEN]> {
    if s.len() != 17 {
        return None;
    }
    let mut mac = [0u8; ETH_ALEN];
    for i in 0..ETH_ALEN {
        let hi = hex_val(*s.get(i * 3)?)?;
        let lo = hex_val(*s.get(i * 3 + 1)?)?;
        if i + 1 < ETH_ALEN && s[i * 3 + 2] != b':' {
            return None;
        }
        mac[i] = (hi << 4) | lo;
    }
    Some(mac)
}

/// `kstrtou16` (base 10): digits only, no sign, ≤ u16::MAX.
fn kstrtou16(s: &[u8]) -> Option<u16> {
    if s.is_empty() {
        return None;
    }
    let mut v: u32 = 0;
    for &c in s {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((c - b'0') as u32)?;
        if v > u16::MAX as u32 {
            return None;
        }
    }
    Some(v as u16)
}

fn parse_ipv4(s: &[u8]) -> Option<[u8; 4]> {
    let mut parts = [0u8; 4];
    let mut n = 0;
    let mut cur: u32 = 0;
    let mut have_digit = false;
    for &c in s.iter().chain(core::iter::once(&b'.')) {
        if c == b'.' {
            if !have_digit || cur > 255 || n >= 4 {
                return None;
            }
            parts[n] = cur as u8;
            n += 1;
            cur = 0;
            have_digit = false;
        } else if c.is_ascii_digit() {
            cur = cur.checked_mul(10)?.checked_add((c - b'0') as u32)?;
            have_digit = true;
        } else {
            return None;
        }
    }
    if n != 4 {
        return None;
    }
    Some(parts)
}

fn parse_ipv6(s: &[u8]) -> Option<[u8; 16]> {
    // IPv6 text form with at most one `::` compression, per
    // in6_pton. Embedded IPv4 tails are not produced by the
    // netconsole parser paths exercised here and are rejected.
    if s.is_empty() || s.contains(&b'.') {
        return None;
    }
    let mut head: [u16; 8] = [0; 8];
    let mut nhead = 0usize;
    let mut tail: [u16; 8] = [0; 8];
    let mut ntail = 0usize;
    let mut compressed = false;
    let mut i = 0usize;
    let mut cur: u32 = 0;
    let mut have_digit = false;
    while i < s.len() {
        match s[i] {
            b':' => {
                if have_digit {
                    if compressed {
                        if ntail >= 8 {
                            return None;
                        }
                        tail[ntail] = cur as u16;
                        ntail += 1;
                    } else {
                        if nhead >= 8 {
                            return None;
                        }
                        head[nhead] = cur as u16;
                        nhead += 1;
                    }
                    cur = 0;
                    have_digit = false;
                }
                if s.get(i + 1) == Some(&b':') {
                    if compressed {
                        return None;
                    }
                    compressed = true;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F' => {
                cur = cur.checked_mul(16)?.checked_add(hex_val(s[i])? as u32)?;
                if cur > 0xffff {
                    return None;
                }
                have_digit = true;
                i += 1;
            }
            _ => return None,
        }
    }
    if have_digit {
        if compressed {
            if ntail >= 8 {
                return None;
            }
            tail[ntail] = cur as u16;
            ntail += 1;
        } else {
            if nhead >= 8 {
                return None;
            }
            head[nhead] = cur as u16;
            nhead += 1;
        }
    }
    let mut out = [0u16; 8];
    if compressed {
        if nhead + ntail >= 8 {
            return None;
        }
        let fill = 8 - nhead - ntail;
        out[..nhead].copy_from_slice(&head[..nhead]);
        out[nhead + fill..].copy_from_slice(&tail[..ntail]);
    } else {
        if nhead != 8 {
            return None;
        }
        out.copy_from_slice(&head);
    }
    let mut bytes = [0u8; 16];
    for (k, g) in out.iter().enumerate() {
        bytes[k * 2] = (g >> 8) as u8;
        bytes[k * 2 + 1] = *g as u8;
    }
    Some(bytes)
}

/// `netpoll_parse_ip_addr`: 0 = IPv4, 1 = IPv6, -1 = failure.
pub fn netpoll_parse_ip_addr(s: &[u8]) -> Result<(InetAddr, bool), i32> {
    if s.is_empty() {
        return Err(-1);
    }
    if let Some(v4) = parse_ipv4(s) {
        return Ok((InetAddr::V4(v4), false));
    }
    if let Some(v6) = parse_ipv6(s) {
        return Ok((InetAddr::V6(v6), true));
    }
    Err(-1)
}

/// `netconsole_parser_cmdline` (netconsole.c:2527). Mutates `opt`
/// positionally like the C version; returns the parsed target
/// fields on success, `Err(-1)` on `parse_failed`.
pub fn netconsole_parser_cmdline(opt: &[u8]) -> Result<Netpoll, i32> {
    let mut np = Netpoll::default();
    let mut ipversion_set = false;
    let mut cur = opt;

    // [src-port]@
    if cur.first() != Some(&b'@') {
        let Some(delim) = cur.iter().position(|&c| c == b'@') else {
            return Err(-1);
        };
        np.local_port = kstrtou16(&cur[..delim]).ok_or(-1)?;
        cur = &cur[delim..];
    }
    cur = &cur[1..]; // skip '@'

    // [src-ip]/
    if cur.first() != Some(&b'/') {
        ipversion_set = true;
        let Some(delim) = cur.iter().position(|&c| c == b'/') else {
            return Err(-1);
        };
        let (addr, is_v6) = netpoll_parse_ip_addr(&cur[..delim]).map_err(|_| -1)?;
        np.local_ip = addr;
        np.ipv6 = is_v6;
        cur = &cur[delim..];
    }
    cur = &cur[1..]; // skip '/'

    // [dev|mac],
    if cur.first() != Some(&b',') {
        let Some(delim) = cur.iter().position(|&c| c == b',') else {
            return Err(-1);
        };
        let dev = &cur[..delim];
        np.dev_name = [0; IFNAMSIZ];
        np.dev_name_len = 0;
        np.dev_mac = [0xff; ETH_ALEN];
        if !dev.contains(&b':') {
            if dev.len() >= IFNAMSIZ {
                return Err(-1);
            }
            np.dev_name[..dev.len()].copy_from_slice(dev);
            np.dev_name_len = dev.len();
        } else if let Some(mac) = mac_pton(dev) {
            np.dev_mac = mac;
        } else {
            return Err(-1);
        }
        cur = &cur[delim..];
    }
    cur = &cur[1..]; // skip ','

    // [tgt-port]@
    if cur.first() != Some(&b'@') {
        let Some(delim) = cur.iter().position(|&c| c == b'@') else {
            return Err(-1);
        };
        np.remote_port = kstrtou16(&cur[..delim]).ok_or(-1)?;
        cur = &cur[delim..];
    }
    cur = &cur[1..]; // skip '@'

    // dst ip/
    let Some(delim) = cur.iter().position(|&c| c == b'/') else {
        return Err(-1);
    };
    let (addr, is_v6) = netpoll_parse_ip_addr(&cur[..delim]).map_err(|_| -1)?;
    np.remote_ip = addr;
    if ipversion_set && np.ipv6 != is_v6 {
        return Err(-1);
    }
    np.ipv6 = is_v6;
    cur = &cur[delim + 1..];

    // [tgt-mac]
    if !cur.is_empty() {
        np.remote_mac = mac_pton(cur).ok_or(-1)?;
    }
    Ok(np)
}

/// `bound_by_mac` (netconsole.c:322).
pub fn bound_by_mac(np: &Netpoll) -> bool {
    np.dev_mac != [0xff; ETH_ALEN]
}

/// `netcons_netpoll_setup` binding model: the lookup succeeds
/// when a device name or a valid (non-broadcast) MAC was given.
/// Honest absence: no `dev_get_by_name` binding exists yet.
pub fn netpoll_setup_ok(np: &Netpoll) -> bool {
    np.dev_name_len > 0 || bound_by_mac(np)
}

/// `deactivated_target_match` (netconsole.c:597).
pub fn deactivated_target_match(
    nt: &NetconsoleTarget,
    dev_name: &[u8],
    dev_addr: &[u8; ETH_ALEN],
) -> bool {
    if nt.state != TargetState::Deactivated {
        return false;
    }
    if bound_by_mac(&nt.np) {
        return nt.np.dev_mac == *dev_addr;
    }
    nt.np.dev_name_len == dev_name.len() && &nt.np.dev_name[..nt.np.dev_name_len] == dev_name
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetdevEvent {
    Register,
    Unregister,
    ChangeName,
    Release,
    Join,
}

/// `struct netconsole` registry state.
#[derive(Clone, Debug)]
pub struct Netconsole {
    pub targets: [Option<NetconsoleTarget>; MAX_TARGETS],
    pub n_targets: usize,
    pub wq_allocated: bool,
    pub notifier_registered: bool,
    pub console_type_needed: u32,
    pub consoles_registered: u32,
}

impl Default for Netconsole {
    fn default() -> Self {
        Netconsole {
            targets: core::array::from_fn(|_| None),
            n_targets: 0,
            wq_allocated: false,
            notifier_registered: false,
            console_type_needed: 0,
            consoles_registered: 0,
        }
    }
}

impl Netconsole {
    pub const fn new() -> Self {
        Netconsole {
            targets: [const { None }; MAX_TARGETS],
            n_targets: 0,
            wq_allocated: false,
            notifier_registered: false,
            console_type_needed: 0,
            consoles_registered: 0,
        }
    }

    /// `alloc_param_target` (netconsole.c:2628): `+` extended,
    /// `r` release, parse, netpoll setup; on setup failure with
    /// `!CONFIG_NETCONSOLE_DYNAMIC` the whole init fails.
    pub fn alloc_param_target(&mut self, config: &[u8], _cmdline_count: usize) -> Result<(), i32> {
        let mut rest = config;
        let mut nt = NetconsoleTarget::new();
        if rest.first() == Some(&b'+') {
            nt.extended = true;
            rest = &rest[1..];
        }
        if rest.first() == Some(&b'r') {
            if !nt.extended {
                return Err(EINVAL);
            }
            nt.release = true;
            rest = &rest[1..];
        }
        nt.np = netconsole_parser_cmdline(rest).map_err(|_| EINVAL)?;
        if !netpoll_setup_ok(&nt.np) {
            return Err(ENODEV);
        }
        nt.state = TargetState::Enabled;
        if self.n_targets >= MAX_TARGETS {
            return Err(ENOMEM);
        }
        self.targets[self.n_targets] = Some(nt);
        self.n_targets += 1;
        if nt.extended {
            self.console_type_needed |= CONS_EXTENDED;
        } else {
            self.console_type_needed |= CONS_BASIC;
        }
        Ok(())
    }

    /// `alloc_workqueue("netconsole", WQ_UNBOUND, 0)`.
    pub fn alloc_workqueue(&mut self) -> Result<(), i32> {
        if self.wq_allocated {
            return Err(EBUSY);
        }
        self.wq_allocated = true;
        Ok(())
    }

    /// `register_netdevice_notifier(&netconsole_netdev_notifier)`.
    pub fn register_netdevice_notifier(&mut self) -> Result<(), i32> {
        if self.notifier_registered {
            return Err(EBUSY);
        }
        self.notifier_registered = true;
        Ok(())
    }

    /// `unregister_netdevice_notifier`.
    pub fn unregister_netdevice_notifier(&mut self) -> Result<(), i32> {
        if !self.notifier_registered {
            return Err(ENOENT);
        }
        self.notifier_registered = false;
        Ok(())
    }

    /// `dynamic_netconsole_init` for the non-dynamic build:
    /// returns 0 (no configfs subsystem).
    pub fn dynamic_netconsole_init(&self) -> i32 {
        0
    }

    /// `netconsole_netdev_event` (netconsole.c:1920): deactivation
    /// on UNREGISTER/RELEASE/JOIN, resume queueing on
    /// REGISTER/CHANGENAME for deactivated matches. Returns the
    /// stop message kind when a target was deactivated.
    pub fn netdev_event(
        &mut self,
        event: NetdevEvent,
        dev_name: &[u8],
        dev_addr: &[u8; ETH_ALEN],
    ) -> Option<&'static str> {
        if !self.notifier_registered {
            return None;
        }
        let mut stopped = false;
        for slot in self.targets[..self.n_targets].iter_mut().flatten() {
            match event {
                NetdevEvent::Register | NetdevEvent::ChangeName => {
                    if deactivated_target_match(slot, dev_name, dev_addr) {
                        slot.resume_queued = true;
                    }
                }
                NetdevEvent::Unregister | NetdevEvent::Release | NetdevEvent::Join => {
                    let dev_matches = if bound_by_mac(&slot.np) {
                        slot.np.dev_mac == *dev_addr
                    } else {
                        slot.np.dev_name_len == dev_name.len()
                            && &slot.np.dev_name[..slot.np.dev_name_len] == dev_name
                    };
                    if slot.state == TargetState::Enabled && dev_matches {
                        slot.state = TargetState::Deactivated;
                        stopped = true;
                    }
                }
            }
        }
        if stopped {
            Some(match event {
                NetdevEvent::Unregister => "unregistered",
                NetdevEvent::Release => "released slaves",
                NetdevEvent::Join => "is joining a master device",
                _ => unreachable!(),
            })
        } else {
            None
        }
    }

    /// Record a successful `register_console` of a console kind.
    pub fn note_console_registered(&mut self, kind: u32) {
        self.consoles_registered |= kind;
    }

    /// `init_netconsole` (netconsole.c:2699). On success returns
    /// `console_type_needed`; the payload registers the consoles
    /// for the set bits and prints `network logging started`.
    /// On failure all allocated targets/workqueue are torn down
    /// (the `fail:` / `undonotifier:` paths) and the error is
    /// returned.
    pub fn init_netconsole(&mut self, config: &[u8]) -> Result<u32, i32> {
        if config.iter().any(|&c| c != 0 && c != b'\n') {
            let mut count = 0usize;
            let mut rest = config;
            loop {
                let (piece, next) = match rest.iter().position(|&c| c == b';') {
                    Some(p) => (&rest[..p], Some(&rest[p + 1..])),
                    None => (rest, None),
                };
                if self.alloc_param_target(piece, count).is_err() {
                    self.cleanup();
                    return Err(EINVAL);
                }
                count += 1;
                match next {
                    Some(r) => rest = r,
                    None => break,
                }
            }
        }
        if self.alloc_workqueue().is_err() {
            self.cleanup();
            return Err(ENOMEM);
        }
        if self.register_netdevice_notifier().is_err() {
            self.cleanup();
            return Err(ENOMEM);
        }
        if self.dynamic_netconsole_init() != 0 {
            let _ = self.unregister_netdevice_notifier();
            self.cleanup();
            return Err(EINVAL);
        }
        Ok(self.console_type_needed)
    }

    fn cleanup(&mut self) {
        for slot in self.targets[..self.n_targets].iter_mut() {
            *slot = None;
        }
        self.n_targets = 0;
        self.console_type_needed = 0;
        self.wq_allocated = false;
        self.notifier_registered = false;
    }
}
