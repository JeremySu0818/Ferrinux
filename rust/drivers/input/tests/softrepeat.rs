//! input_enable_softrepeat / input_repeat_key host cells
//! (drivers/input/input.c:87-101, 2288-2323).

use base::model::{DeviceModel, NONE};
use base::BaseRegistry;
use input::{
    input_enable_softrepeat, input_event, input_repeat_key, input_set_capability,
    InputCore, EV_KEY, EV_REP, EV_SYN,
};

/// `KEY_A` (uapi/linux/input-event-codes.h:37).
const KEY_A: u32 = 30;
use kobject::KobjectTable;

fn world() -> (KobjectTable, BaseRegistry, DeviceModel, InputCore) {
    let mut tab = KobjectTable::NEW;
    let mut reg = BaseRegistry::NEW;
    let mut model = DeviceModel::NEW;
    DeviceModel::wire_owner(&mut tab, &mut model);
    assert_eq!(base::devices_init(&mut tab, &mut reg), 0);
    assert_eq!(base::buses_init(&mut tab, &mut reg), 0);
    assert_eq!(base::classes_init(&mut tab, &mut reg), 0);
    model.bind_registry(&reg, &tab);
    assert_eq!(input::input_init(&mut model, &mut tab), 0);
    (tab, reg, model, InputCore::new())
}

fn make_key_dev(core: &mut InputCore, model: &mut DeviceModel, tab: &mut KobjectTable) -> usize {
    let idx = input::devm_input_allocate_device(core, model, tab, NONE).unwrap();
    input_set_capability(&mut core.devs[idx], EV_KEY, KEY_A);
    input_set_capability(&mut core.devs[idx], EV_REP, 0);
    idx
}

#[test]
fn press_arms_repeat_and_timer_fires() {
    let (mut tab, _reg, mut model, mut core) = world();
    let idx = make_key_dev(&mut core, &mut model, &mut tab);
    input_enable_softrepeat(&mut core, idx, 250, 33);
    core.now_jiffies = 1000;
    assert_eq!(input_event(&mut core, idx, EV_KEY, KEY_A, 1), Ok(()));
    assert_eq!(input_event(&mut core, idx, EV_SYN, 0, 0), Ok(()));
    assert_eq!(core.devs[idx].repeat, Some((KEY_A, 1250)));
    // Too early: no fire.
    assert!(!input_repeat_key(&mut core, idx, 1249));
    // At expiry: value-2 + SYN flush, re-armed at +33.
    assert!(input_repeat_key(&mut core, idx, 1250));
    assert_eq!(core.last_flush_n, 1);
    assert_eq!(core.last_flush[0].ev, EV_KEY);
    assert_eq!(core.last_flush[0].code, KEY_A);
    assert_eq!(core.last_flush[0].value, 2);
    assert_eq!(core.devs[idx].repeat, Some((KEY_A, 1283)));
}

#[test]
fn release_disarms() {
    let (mut tab, _reg, mut model, mut core) = world();
    let idx = make_key_dev(&mut core, &mut model, &mut tab);
    input_enable_softrepeat(&mut core, idx, 250, 33);
    core.now_jiffies = 0;
    assert_eq!(input_event(&mut core, idx, EV_KEY, KEY_A, 1), Ok(()));
    assert_eq!(input_event(&mut core, idx, EV_SYN, 0, 0), Ok(()));
    assert!(core.devs[idx].repeat.is_some());
    assert_eq!(input_event(&mut core, idx, EV_KEY, KEY_A, 0), Ok(()));
    assert_eq!(input_event(&mut core, idx, EV_SYN, 0, 0), Ok(()));
    assert_eq!(core.devs[idx].repeat, None);
    assert!(!input_repeat_key(&mut core, idx, 10_000));
}

#[test]
fn no_softrepeat_no_arm() {
    let (mut tab, _reg, mut model, mut core) = world();
    let idx = make_key_dev(&mut core, &mut model, &mut tab);
    // rep[] zero + timer function unset: press arms nothing.
    assert_eq!(input_event(&mut core, idx, EV_KEY, KEY_A, 1), Ok(()));
    assert_eq!(input_event(&mut core, idx, EV_SYN, 0, 0), Ok(()));
    assert_eq!(core.devs[idx].repeat, None);
}

#[test]
fn inhibited_repeat_does_not_fire() {
    let (mut tab, _reg, mut model, mut core) = world();
    let idx = make_key_dev(&mut core, &mut model, &mut tab);
    input_enable_softrepeat(&mut core, idx, 250, 33);
    core.now_jiffies = 0;
    assert_eq!(input_event(&mut core, idx, EV_KEY, KEY_A, 1), Ok(()));
    assert_eq!(input_event(&mut core, idx, EV_SYN, 0, 0), Ok(()));
    core.devs[idx].inhibited = true;
    assert!(!input_repeat_key(&mut core, idx, 250));
    assert_eq!(core.devs[idx].repeat, None);
}
