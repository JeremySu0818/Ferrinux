//! `acpi_scan_handler` registry + the processor glue
//! (drivers/acpi/scan.c:89-109, drivers/acpi/acpi_processor.c:640-800):
//! handler registration, hotplug profiles, HID matching,
//! and the duplicate processor-id bookkeeping.
//!
//! Recorded absences: the `attach` bodies
//! (`acpi_processor_add` — _PDC/_OSC/idle-state era;
//! `acpi_processor_container_attach` returns 1, modelled
//! here as success), the namespace walk + AML evaluation
//! feeding `acpi_processor_check_duplicates` (callers feed
//! observed proc_ids), and `acpi_pcc_cpufreq_init`'s PCC
//! handle registration (no `\PCC` node in the fixture —
//! the lookup failure is the live outcome).

pub const ACPI_PROCESSOR_OBJECT_HID: &[u8] = b"LNXCPU";
pub const ACPI_PROCESSOR_DEVICE_HID: &[u8] = b"ACPI0007";
pub const ACPI_PROCESSOR_CONTAINER_HID: &[u8] = b"ACPI0010";

/// `CONFIG_NR_CPUS` (pinned defconfig).
pub const NR_CPUS: usize = 64;
/// Fixed handler-table capacity (registration beyond it
/// is a loud refusal, never a silent drop).
pub const MAX_SCAN_HANDLERS: usize = 16;
/// Fixed id-table capacity per handler.
pub const MAX_HANDLER_IDS: usize = 4;
pub const MAX_HID_LEN: usize = 16;

/// Which attach body a handler carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachKind {
    /// `acpi_processor_add` (acpi_processor.c:640-653).
    Processor,
    /// `acpi_processor_container_attach` (returns 1).
    ProcessorContainer,
    /// No attach callback.
    None,
}

/// `struct acpi_scan_handler` (subset): id table, attach,
/// hotplug state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanHandler {
    pub ids: [[u8; MAX_HID_LEN]; MAX_HANDLER_IDS],
    pub id_lens: [u8; MAX_HANDLER_IDS],
    pub id_count: usize,
    pub attach: AttachKind,
    pub hotplug_enabled: bool,
    /// Set by `acpi_scan_add_handler_with_hotplug` via
    /// `acpi_sysfs_add_hotplug_profile`.
    pub hotplug_profile: [u8; MAX_HID_LEN],
    pub hotplug_profile_len: u8,
}

impl ScanHandler {
    pub fn new(ids: &[&[u8]], attach: AttachKind) -> Self {
        let mut h = ScanHandler {
            ids: [[0; MAX_HID_LEN]; MAX_HANDLER_IDS],
            id_lens: [0; MAX_HANDLER_IDS],
            id_count: ids.len().min(MAX_HANDLER_IDS),
            attach,
            hotplug_enabled: false,
            hotplug_profile: [0; MAX_HID_LEN],
            hotplug_profile_len: 0,
        };
        for (i, id) in ids.iter().take(h.id_count).enumerate() {
            let n = id.len().min(MAX_HID_LEN);
            h.ids[i][..n].copy_from_slice(&id[..n]);
            h.id_lens[i] = n as u8;
        }
        h
    }

    pub fn matches(&self, hid: &[u8]) -> bool {
        (0..self.id_count).any(|i| {
            let n = self.id_lens[i] as usize;
            n == hid.len() && &self.ids[i][..n] == hid
        })
    }
}

/// `acpi_scan_handlers_list` (scan.c:94): registration
/// order is match order (first match wins).
#[derive(Default)]
pub struct ScanHandlerRegistry {
    handlers: [Option<ScanHandler>; MAX_SCAN_HANDLERS],
    len: usize,
}

impl ScanHandlerRegistry {
    /// `acpi_scan_add_handler()` (scan.c:89-96).
    pub fn acpi_scan_add_handler(&mut self, handler: Option<ScanHandler>) -> i32 {
        let Some(handler) = handler else {
            return -22; // -EINVAL
        };
        if self.len >= MAX_SCAN_HANDLERS {
            return -28; // -ENOSPC (fixed-capacity refusal)
        }
        self.handlers[self.len] = Some(handler);
        self.len += 1;
        0
    }

    /// `acpi_scan_add_handler_with_hotplug()` (scan.c:98-109).
    pub fn acpi_scan_add_handler_with_hotplug(
        &mut self,
        mut handler: ScanHandler,
        hotplug_profile_name: &[u8],
    ) -> i32 {
        let n = hotplug_profile_name.len().min(MAX_HID_LEN);
        handler.hotplug_profile[..n].copy_from_slice(&hotplug_profile_name[..n]);
        handler.hotplug_profile_len = n as u8;
        self.acpi_scan_add_handler(Some(handler))
    }

    /// First registered handler matching `hid`.
    pub fn find_match(&self, hid: &[u8]) -> Option<&ScanHandler> {
        self.handlers[..self.len]
            .iter()
            .flatten()
            .find(|h| h.matches(hid))
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn handlers(&self) -> &[Option<ScanHandler>] {
        &self.handlers[..self.len]
    }
}

/// `processor_handler` (acpi_processor.c:640-653).
pub fn processor_handler() -> ScanHandler {
    let mut h = ScanHandler::new(
        &[ACPI_PROCESSOR_OBJECT_HID, ACPI_PROCESSOR_DEVICE_HID],
        AttachKind::Processor,
    );
    h.hotplug_enabled = true;
    h
}

/// `processor_container_handler` (acpi_processor.c:666-670).
pub fn processor_container_handler() -> ScanHandler {
    ScanHandler::new(&[ACPI_PROCESSOR_CONTAINER_HID], AttachKind::ProcessorContainer)
}

/// Duplicate/unique processor-id bookkeeping
/// (acpi_processor.c:672-782). Arrays are `NR_CPUS`-wide,
/// initialized to -1.
#[derive(Debug)]
pub struct ProcessorIdTracker {
    unique: [i32; NR_CPUS],
    duplicate: [i32; NR_CPUS],
    nr_unique: usize,
    nr_duplicate: usize,
}

impl Default for ProcessorIdTracker {
    fn default() -> Self {
        ProcessorIdTracker {
            unique: [-1; NR_CPUS],
            duplicate: [-1; NR_CPUS],
            nr_unique: 0,
            nr_duplicate: 0,
        }
    }
}

impl ProcessorIdTracker {
    /// `processor_validated_ids_update()` (acpi_processor.c:676-714).
    pub fn validated_ids_update(&mut self, proc_id: i32) {
        if self.nr_unique == NR_CPUS || self.nr_duplicate == NR_CPUS {
            return;
        }
        for &d in &self.duplicate[..self.nr_duplicate] {
            if d == proc_id {
                return;
            }
        }
        for &u in &self.unique[..self.nr_unique] {
            if u == proc_id {
                self.duplicate[self.nr_duplicate] = proc_id;
                self.nr_duplicate += 1;
                return;
            }
        }
        self.unique[self.nr_unique] = proc_id;
        self.nr_unique += 1;
    }

    /// `acpi_duplicate_processor_id()` (acpi_processor.c:774-782).
    pub fn duplicate_processor_id(&self, proc_id: i32) -> bool {
        self.duplicate[..self.nr_duplicate].contains(&proc_id)
    }

    /// `acpi_processor_ids_walk()` (acpi_processor.c:720-760):
    /// the namespace-walk callback. A processor object
    /// yields its `proc_id`, a device yields its `_UID`;
    /// any other type (or failed evaluation, `id == None`)
    /// is logged and skipped — the walk never aborts.
    pub fn processor_ids_walk(&mut self, obj_type: u32, id: Option<i32>) {
        let Some(id) = id else {
            return;
        };
        if obj_type == ACPI_TYPE_PROCESSOR || obj_type == ACPI_TYPE_DEVICE {
            self.validated_ids_update(id);
        }
    }

    pub fn nr_unique(&self) -> usize {
        self.nr_unique
    }

    pub fn nr_duplicate(&self) -> usize {
        self.nr_duplicate
    }
}

/// `ACPI_TYPE_PROCESSOR` / `ACPI_TYPE_DEVICE` (actypes.h).
pub const ACPI_TYPE_PROCESSOR: u32 = 0x0c;
pub const ACPI_TYPE_DEVICE: u32 = 0x06;

/// Outcome of the PCC cpufreq probe (acpi_processor.c:180-194).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PccProbe {
    /// No `\PCC` handle (the fixture outcome): nothing registered.
    NoPccHandle,
    /// A PCC handle exists (registration body lands with PCC).
    HasPccHandle,
}

/// `acpi_processor_init()` (acpi_processor.c:786-793)
/// orchestration over the registry + id tracker. The
/// duplicate check's namespace walk is the caller's feed;
/// `pcc_handle_present` models the `\PCC` lookup.
pub fn acpi_processor_init(
    registry: &mut ScanHandlerRegistry,
    tracker: &mut ProcessorIdTracker,
    observed_proc_ids: &[i32],
    pcc_handle_present: bool,
) -> PccProbe {
    // `acpi_processor_check_duplicates()` — walk-fed update.
    for &id in observed_proc_ids {
        tracker.validated_ids_update(id);
    }
    let _ = registry.acpi_scan_add_handler_with_hotplug(processor_handler(), b"processor");
    let _ = registry.acpi_scan_add_handler(Some(processor_container_handler()));
    if pcc_handle_present {
        PccProbe::HasPccHandle
    } else {
        PccProbe::NoPccHandle
    }
}
