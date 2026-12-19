// Ferrinux — drivers/base/class.c class registry (pinned v7.3.9).
//
// ≙ class_register (class.c:178-233) + class_unregister
// (class.c:235-247 shape). The ns_type/namespace cross-checks
// (class.c:186-196) are recorded: no class modelled in this window
// has ns_type or a namespace, so both -EINVAL pr_err legs are
// honest absences. class_interfaces / class_dirs sysfs legs absent.

use crate::model::*;
use kobject::{KobjectTable, NIL};

/// ≙ `class_register()`.
pub fn class_register(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    ty: &'static ClassType,
) -> i32 {
    let cid = model.alloc_class();
    if cid == NONE {
        return ENOMEM; // kzalloc_obj(cp)
    }
    let ksid = tab.kset_create_with(ty.name, NIL, Some(&CLASS_KTYPE), model.class_kset);
    if ksid == NIL {
        model.free_class_slot(cid);
        return ENOMEM; // kobject_set_name leg
    }
    // :204-210 klist_init(klist_devices) / INIT_LIST_HEAD(interfaces)
    // / kset_init(&cp->glue_dirs) — the bare glue-dirs kset:
    let glue = tab.kset_alloc_bare();
    if glue == NIL {
        let ko = tab.ksets[ksid as usize].kobj;
        tab.free_kset_rec(ksid);
        tab.free_slot(ko);
        model.free_class_slot(cid);
        return ENOMEM;
    }
    {
        let c = &mut model.classes[cid as usize];
        c.ksid = ksid;
        c.kobj = tab.ksets[ksid as usize].kobj;
        c.glue_ksid = glue;
        let n = ty.name.len().min(kobject::NAME_MAX);
        c.name[..n].copy_from_slice(&ty.name[..n]);
        c.name_len = n as u8;
        c.ty = Some(ty);
    }
    let error = tab.kset_register(ksid); // :218 — class_kset has NO
                                         // uevent filter (class.c:650 kset_create_and_add("class", NULL,
                                         // ...)), so the class subsys's own KOBJ_ADD lands the ADD flag.
    if error != 0 {
        let ko = tab.ksets[ksid as usize].kobj;
        tab.free_kset_rec(ksid); // err_out: kfree(cp)
        tab.free_kset_rec(glue);
        tab.free_slot(ko);
        model.free_class_slot(cid);
        return error;
    }
    // :223 sysfs_create_groups(cp->subsys.kobj, cls->class_groups)
    // — sysfs leg absent (and no class here declares groups whose
    // failure leg would kobject_del the subsys).
    0
}

/// ≙ `class_unregister()` (class.c:235-247) + the class_dirs cleanup
/// inside class_destroy (class.c:110-121): the final kset_put drives
/// class_release_bridge, which also frees the bare glue-dirs kset.
/// RECORDED: this window never unregisters a class that still has
/// glue directories (the cleanup loop's live state is not produced).
pub fn class_unregister(model: &mut DeviceModel, tab: &mut KobjectTable, ty: &'static ClassType) {
    let cid = match model
        .classes
        .iter()
        .position(|c| c.used && matches!(c.ty, Some(t) if core::ptr::eq(t, ty)))
    {
        Some(c) => c as Cid,
        None => return,
    };
    let ksid = model.classes[cid as usize].ksid;
    tab.kset_unregister(ksid); // -> class_release_bridge
}
