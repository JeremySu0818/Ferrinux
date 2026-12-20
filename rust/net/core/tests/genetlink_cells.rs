//! Host cells for the generic-netlink registry
//! (net/netlink/genetlink.c): controller registration, id
//! allocation, duplicate-name rejection, ops validation,
//! and unregister.

use net_core::genetlink::{
    genl_ctrl_family, genl_init, genl_validate_ops, GenlFamily, GenlOp, GenlRegistry,
    GENL_CMD_CAP_DO, GENL_ID_CTRL,
};

fn taskstats_family() -> GenlFamily {
    let mut fam = GenlFamily::empty();
    fam.set_name(b"TASKSTATS").unwrap();
    fam.version = 1;
    fam.resv_start_op = 3; // CGROUPSTATS_CMD_GET (2) + 1
    fam.netnsok = true;
    fam.push_op(GenlOp::new(1, GENL_CMD_CAP_DO, 1, true, false))
        .unwrap(); // TASKSTATS_CMD_GET
    fam.push_op(GenlOp::new(2, GENL_CMD_CAP_DO, 1, true, false))
        .unwrap(); // CGROUPSTATS_CMD_GET
    fam
}

#[test]
fn genl_init_registers_nlctrl_at_id_16() {
    let mut reg = GenlRegistry::new();
    assert_eq!(genl_init(&mut reg), Ok(()));
    assert_eq!(reg.n_families, 1);
    let fam = reg.families[0].as_ref().unwrap();
    assert_eq!(fam.name_bytes(), b"nlctrl");
    assert_eq!(fam.id, GENL_ID_CTRL as i32);
    assert_eq!(fam.version, 0x2);
    assert_eq!(fam.n_ops, 3);
}

#[test]
fn duplicate_name_is_eexist() {
    let mut reg = GenlRegistry::new();
    genl_init(&mut reg).unwrap();
    let mut second = genl_ctrl_family();
    assert_eq!(reg.genl_register_family(&mut second), Err(-17));
}

#[test]
fn taskstats_allocates_first_cyclic_id() {
    let mut reg = GenlRegistry::new();
    genl_init(&mut reg).unwrap();
    let mut fam = taskstats_family();
    assert_eq!(reg.genl_register_family(&mut fam), Ok(19));
    assert_eq!(fam.id, 19);
    assert_eq!(reg.find_by_name(b"TASKSTATS"), Some(1));
    // Second registration of the same name is rejected.
    let mut again = taskstats_family();
    assert_eq!(reg.genl_register_family(&mut again), Err(-17));
}

#[test]
fn validate_ops_rejects_bad_capability_and_duplicate_flags() {
    let mut fam = GenlFamily::empty();
    fam.set_name(b"BAD").unwrap();
    fam.resv_start_op = 3;
    fam.push_op(GenlOp::new(1, 0, 0, true, false)).unwrap();
    assert_eq!(genl_validate_ops(&fam), Err(-22));
    let mut fam2 = GenlFamily::empty();
    fam2.set_name(b"BAD2").unwrap();
    fam2.resv_start_op = 3;
    fam2.push_op(GenlOp::new(1, GENL_CMD_CAP_DO, 0, true, false))
        .unwrap();
    fam2.push_op(GenlOp::new(1, GENL_CMD_CAP_DO, 0, true, false))
        .unwrap();
    assert_eq!(genl_validate_ops(&fam2), Err(-22));
}

#[test]
fn split_ops_same_cmd_different_capability_are_valid() {
    let fam = genl_ctrl_family();
    assert_eq!(genl_validate_ops(&fam), Ok(()));
}

#[test]
fn unregister_removes_and_frees_id() {
    let mut reg = GenlRegistry::new();
    genl_init(&mut reg).unwrap();
    let mut fam = taskstats_family();
    let id = reg.genl_register_family(&mut fam).unwrap();
    assert_eq!(reg.genl_unregister_family(id), Ok(()));
    assert_eq!(reg.find_by_name(b"TASKSTATS"), None);
    assert_eq!(reg.n_families, 1);
    assert_eq!(reg.genl_unregister_family(id), Err(-2));
}
