// Ferrinux — drivers/base/container.c (pinned v7.3.9).
// ≙ container_dev_init (container.c:34-45). The container bus's
// devices (pnponly containers) arrive with PNP/ACPI (F.10);
// .online = trivial_online / .offline = container_offline are
// hotplug-era legs.

use crate::model::*;
use crate::subsys::subsys_system_register;
use kobject::KobjectTable;

/// ≙ `const struct bus_type container_subsys` (container.c:26-32:
/// .name/.dev_name "container", .online/.offline hotplug legs).
pub static CONTAINER_SUBSYS: BusType = BusType {
    name: b"container",
    dev_name: Some(b"container"),
    match_fn: None, // container_subsys has no .match
    probe: None,
    remove: None,
    driver_override: false,
};

/// ≙ `container_dev_init()` (container.c:34-45). FAILURE HERE IS
/// NOT a panic upstream — pr_err "%s() failed: %d\n" and continue;
/// the print-ring record preserves the divergence (a golden boot
/// never carries it; the payload's print gate catches).
pub fn container_dev_init(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    system_kobj: kobject::Kid,
) -> i32 {
    let (_root, e) = subsys_system_register(model, tab, &CONTAINER_SUBSYS, system_kobj);
    if e != 0 {
        model.record_print(PRINT_CONTAINER_ERR, b"container", b"", e);
    }
    e
}
