use base::model::DeviceModel;
use drivers_hid::*;
use fs_chardev::CharDevTable;
use kobject::KobjectTable;

fn harness() -> (CharDevTable, DeviceModel, KobjectTable) {
    let mut tab = KobjectTable::NEW;
    let mut model = DeviceModel::NEW;
    DeviceModel::wire_owner(&mut tab, &mut model);
    (CharDevTable::new(), model, tab)
}

#[test]
fn hidraw_init_registers_class_and_cdev() {
    let (mut chrdevs, mut model, mut tab) = harness();
    assert_eq!(hidraw_init(&mut chrdevs, &mut model, &mut tab), 0);
    assert_eq!(chrdevs.n_regions(), 1);
    assert_eq!(chrdevs.n_cdevs(), 1);
    let region = chrdevs.region(0).unwrap();
    assert_eq!(region.major, 255); // first dynamic major
    assert_eq!(region.baseminor, 0);
    assert_eq!(region.count, 64);
    assert_eq!(&region.name[..region.name_len], b"hidraw");
    assert!(model.classes.iter().any(|c| c.used));
}

#[test]
fn hidraw_init_twice_fails_on_duplicate_class_name() {
    // Real class_register rejects the duplicate "hidraw" kobject
    // name in the class kset, so a second init fails and unwinds
    // the freshly allocated chrdev region.
    let (mut chrdevs, mut model, mut tab) = harness();
    assert_eq!(hidraw_init(&mut chrdevs, &mut model, &mut tab), 0);
    assert_ne!(hidraw_init(&mut chrdevs, &mut model, &mut tab), 0);
    assert_eq!(chrdevs.n_regions(), 1);
    assert_eq!(chrdevs.n_cdevs(), 1);
}

#[test]
fn hid_quirks_init_empty_and_malformed() {
    assert_eq!(hid_quirks_init(&[], 0x03, 0), 0);
    assert_eq!(hid_quirks_init(&[b"046d:c52b:0001"], 0x03, 1), 0);
    assert_eq!(hid_quirks_init(&[b"zz:c52b:0001"], 0x03, 1), 22);
    assert_eq!(hid_quirks_init(&[b"046d:c52b"], 0x03, 1), 22);
}
