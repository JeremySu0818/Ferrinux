//! Host cells for the F.10b input core + acpi-button probe pair:
//! the synthetic fixed-button object pair drives the REAL probe
//! through the REAL device/input core to the golden L300-L301
//! renders, plus the explicit out-of-model legs.

use acpi_button::{
    acpi_button_probe, ButtonAdev, ButtonCore, ButtonCtx, ButtonErr, BUTTON_ACPI_IDS,
    BUTTON_HANDLER_ID, DRIVER_NAME,
};
use acpi_parse::fixed_events::{FixedEventTable, ACPI_EVENT_POWER_BUTTON, ACPI_EVENT_SLEEP_BUTTON};
use base::model::{DeviceModel, NONE};
use base::platform::{platform_bus_init, platform_device_register, PlatformDeviceInit};
use base::BaseRegistry;
use input::{InputCore, INPUT_CLASS};
use kobject::{KobjectTable, PATH_BUF};

struct World {
    tab: KobjectTable,
    _reg: BaseRegistry,
    model: DeviceModel,
    input: InputCore,
    buttons: ButtonCore,
    events: FixedEventTable,
    /// Live resource tree (the buttons' `pdevinfo.res` is empty, so
    /// the roots stay NIL — the platform resource loop never runs).
    tree: resource::ResourceTree,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            _reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
            input: InputCore::new(),
            buttons: ButtonCore::new(),
            events: FixedEventTable::NEW,
            tree: resource::ResourceTree::NEW,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(base::devices_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(base::buses_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(base::classes_init(&mut w.tab, &mut w._reg), 0);
        w.model.bind_registry(&w._reg, &w.tab);
        assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
        // input_init (subsys era in the baseline; the class must
        // exist before the level-6 probe): class_register(input).
        assert_eq!(input::input_init(&mut w.model, &mut w.tab), 0);
        assert_eq!(w.model.print_count, 0);
        w
    }
    fn path(&self, kid: u32) -> Vec<u8> {
        let mut buf = [0u8; PATH_BUF];
        let n = self.tab.kobject_get_path(kid, &mut buf).expect("path");
        buf[..n].to_vec()
    }
    fn pdev(&mut self, name: &[u8], companion: &[u8]) -> u32 {
        let (did, err) = platform_device_register(
            &mut self.model,
            &mut self.tab,
            &mut self.tree,
            resource::NIL,
            resource::NIL,
            &PlatformDeviceInit {
                pname: name,
                id: None,
        id_auto: false,
                parent: NONE,
                companion: Some(companion),
                res: &[],
            },
        );
        assert_eq!(err, 0, "pdev {name:?}");
        did
    }
    fn drain_renders(&mut self) -> Vec<Vec<u8>> {
        // The payload render contract: input events -> "input:
        // <name> as <path>", button events -> "ACPI: button:
        // <name> [<bid>]". This test renders in the probe's event
        // order.
        let mut out = Vec::new();
        for i in 0..self.input.nevts {
            let input::InputEvent::Registered {
                name,
                name_len,
                path,
                path_len,
            } = self.input.events[i];
            {
                let mut line = b"input: ".to_vec();
                line.extend_from_slice(&name[..name_len]);
                line.extend_from_slice(b" as ");
                line.extend_from_slice(&path[..path_len]);
                out.push(line);
            }
        }
        self.input.drain_events();
        for i in 0..self.buttons.nevts {
            let acpi_button::ButtonEvent::Probed {
                input_name,
                name_len,
                bid,
                bid_len,
            } = self.buttons.events[i];
            {
                let mut line = b"ACPI: button: ".to_vec();
                line.extend_from_slice(&input_name[..name_len]);
                line.extend_from_slice(b" [");
                line.extend_from_slice(&bid[..bid_len]);
                line.push(b']');
                out.push(line);
            }
        }
        self.buttons.drain_events();
        out
    }
}

/// The full golden pair: synthetic LNXPWRBN platform device +
/// fixed-button object → probe → input0 path + both renders +
/// object endstate.
#[test]
fn f10b_power_button_probe_golden_pair() {
    let mut w = World::new();
    let pdev = w.pdev(b"LNXPWRBN:00", b"LNXPWRBN");

    let mut ctx = ButtonCtx {
        core: &mut w.buttons,
        input: &mut w.input,
        fixed_events: &mut w.events,
    };
    let adev = ButtonAdev {
        device_type: acpi_parse::devices::BUS_TYPE_POWER_BUTTON,
        bus_id: b"PWRF",
        hid: b"LNXPWRBN",
    };
    acpi_button_probe(&mut ctx, &mut w.model, &mut w.tab, pdev, &adev).expect("probe");

    // Golden L300-L301 renders, in probe order.
    let lines = w.drain_renders();
    assert_eq!(
        lines,
        vec![
            b"input: Power Button as /devices/platform/LNXPWRBN:00/input/input0".to_vec(),
            b"ACPI: button: Power Button [PWRF]".to_vec(),
        ]
    );

    // The input object endstate (input.c state fields).
    let idev = &w.input.devs[0];
    assert!(idev.used && idev.registered);
    assert_eq!(idev.number, 0, "input_no ATOMIC_INIT(-1) first inc");
    assert_eq!(idev.name_str(), b"Power Button");
    assert_eq!(idev.phys_str(), b"LNXPWRBN/button/input0");
    assert!(idev.ev_has(input::EV_SYN), "__set_bit(EV_SYN) at register");
    assert!(idev.ev_has(input::EV_KEY));
    assert!(
        idev.has_key(116) && idev.has_key(143),
        "KEY_POWER+KEY_WAKEUP"
    );
    assert!(!idev.has_key(142), "no KEY_SLEEP on a power button");
    assert_eq!(idev.bustype, 0x19, "BUS_HOST");
    assert_eq!(idev.product, 1, "ACPI_BUTTON_TYPE_POWER");

    // Device hierarchy endstate: input0 under the class glue dir
    // "input" under the platform device under the platform bus.
    let kid = w.model.dev_kobj(idev.dev);
    assert_eq!(w.tab.name(kid), b"input0");
    assert_eq!(w.path(kid), b"/devices/platform/LNXPWRBN:00/input/input0");
    let glue = w.tab.slots[kid as usize].parent;
    assert_eq!(w.tab.name(glue), b"input", "class_dir glue");
    let pkid = w.tab.slots[glue as usize].parent;
    assert_eq!(w.tab.name(pkid), b"LNXPWRBN:00");
    assert_eq!(w.path(pkid), b"/devices/platform/LNXPWRBN:00");
    // the input device carries the class (get_device_parent branch)
    let d = w.model.dev(idev.dev).unwrap();
    assert!(core::ptr::eq(d.class.unwrap(), &INPUT_CLASS));
    assert_eq!(d.parent, pdev, "input parent = the platform device");

    // The ACPICA fixed-event table leg (button.c:619-630).
    let s = &w.events.slots[ACPI_EVENT_POWER_BUTTON as usize];
    assert!(s.installed && s.enabled && s.handler_id == BUTTON_HANDLER_ID);
    assert!(!w.events.slots[ACPI_EVENT_SLEEP_BUTTON as usize].installed);

    // The button record.
    let b = &w.buttons.recs[0];
    assert!(b.used);
    assert_eq!(b.btype, acpi_button::ACPI_BUTTON_TYPE_POWER);
    assert_eq!(b.class, b"button/power");
    assert_eq!(b.pdev, pdev);

    // The device carries the companion (platform_match input) and
    // the driver leg data is in place for the payload DriverType.
    assert_eq!(w.model.dev(pdev).unwrap().acpi_hid_len, 8);
    assert_eq!(
        BUTTON_ACPI_IDS.len(),
        5,
        "button_device_ids table (payload DriverType.acpi_ids)"
    );
    assert_eq!(DRIVER_NAME, b"acpi-button");
}

/// The SLEEP leg is fully implemented (never observable on this
/// VM family — FADT bit5 SET — but REAL in the model): a synthetic
/// sleep button yields input1 with KEY_SLEEP and event slot 1.
#[test]
fn f10b_sleep_button_probe_leg() {
    let mut w = World::new();
    // The power button first (numbering: input0 then input1).
    let p0 = w.pdev(b"LNXPWRBN:00", b"LNXPWRBN");
    let p1 = w.pdev(b"LNXSLPBN:00", b"LNXSLPBN");

    {
        let mut ctx = ButtonCtx {
            core: &mut w.buttons,
            input: &mut w.input,
            fixed_events: &mut w.events,
        };
        acpi_button_probe(
            &mut ctx,
            &mut w.model,
            &mut w.tab,
            p0,
            &ButtonAdev {
                device_type: acpi_parse::devices::BUS_TYPE_POWER_BUTTON,
                bus_id: b"PWRF",
                hid: b"LNXPWRBN",
            },
        )
        .expect("power probe");
    }
    // Golden pair first (the probe-order rendering).
    assert_eq!(
        w.drain_renders(),
        vec![
            b"input: Power Button as /devices/platform/LNXPWRBN:00/input/input0".to_vec(),
            b"ACPI: button: Power Button [PWRF]".to_vec(),
        ]
    );
    {
        let mut ctx = ButtonCtx {
            core: &mut w.buttons,
            input: &mut w.input,
            fixed_events: &mut w.events,
        };
        acpi_button_probe(
            &mut ctx,
            &mut w.model,
            &mut w.tab,
            p1,
            &ButtonAdev {
                device_type: acpi_parse::devices::BUS_TYPE_SLEEP_BUTTON,
                bus_id: b"SLPF",
                hid: b"LNXSLPBN",
            },
        )
        .expect("sleep probe");
    }

    let lines = w.drain_renders();
    assert_eq!(
        lines[0],
        b"input: Sleep Button as /devices/platform/LNXSLPBN:00/input/input1".to_vec()
    );
    assert_eq!(lines[1], b"ACPI: button: Sleep Button [SLPF]".to_vec());
    let s = &w.input.devs[1];
    assert_eq!(s.number, 1);
    assert_eq!(s.name_str(), b"Sleep Button");
    assert_eq!(s.phys_str(), b"LNXSLPBN/button/input0");
    assert!(s.has_key(142) && !s.has_key(116), "KEY_SLEEP only");
    assert_eq!(s.product, 3, "ACPI_BUTTON_TYPE_SLEEP");
    let s = &w.events.slots[ACPI_EVENT_SLEEP_BUTTON as usize];
    assert!(s.installed && s.enabled && s.handler_id == BUTTON_HANDLER_ID);
}

/// The explicit out-of-model legs (payload sentinels, never a
/// fake pass).
#[test]
fn f10b_out_of_model_legs() {
    let mut w = World::new();
    let pdev = w.pdev(b"LNXPWRBN:00", b"LNXPWRBN");

    // Lid (PNP0C0D): the proc-fs/lid machinery.
    {
        let mut ctx = ButtonCtx {
            core: &mut w.buttons,
            input: &mut w.input,
            fixed_events: &mut w.events,
        };
        let e = acpi_button_probe(
            &mut ctx,
            &mut w.model,
            &mut w.tab,
            pdev,
            &ButtonAdev {
                device_type: acpi_parse::devices::BUS_TYPE_DEVICE,
                bus_id: b"LID_",
                hid: b"PNP0C0D",
            },
        );
        assert_eq!(e, Err(ButtonErr::LidNotModeled));
    }
    // Control-method POWER (PNP0C0C): notify/GPE legs.
    {
        let mut ctx = ButtonCtx {
            core: &mut w.buttons,
            input: &mut w.input,
            fixed_events: &mut w.events,
        };
        let e = acpi_button_probe(
            &mut ctx,
            &mut w.model,
            &mut w.tab,
            pdev,
            &ButtonAdev {
                device_type: acpi_parse::devices::BUS_TYPE_DEVICE,
                bus_id: b"PWRB",
                hid: b"PNP0C0C",
            },
        );
        assert_eq!(e, Err(ButtonErr::NotifyNotModeled));
    }
    // No table entry -> NoDevice (the match leg never reaches here
    // in the real flow; shape guard).
    {
        let mut ctx = ButtonCtx {
            core: &mut w.buttons,
            input: &mut w.input,
            fixed_events: &mut w.events,
        };
        let e = acpi_button_probe(
            &mut ctx,
            &mut w.model,
            &mut w.tab,
            pdev,
            &ButtonAdev {
                device_type: acpi_parse::devices::BUS_TYPE_POWER_BUTTON,
                bus_id: b"XXXX",
                hid: b"XXXX0000",
            },
        );
        assert_eq!(e, Err(ButtonErr::NoDevice));
    }
    // Probe-failure endstate: the lid/device-noDevice cases fail
    // BEFORE any input allocation (no console events); the
    // control-method case registers its input FIRST (upstream
    // :749-757 order) so its `input: ` line IS printed, then the
    // notify leg fails and the devm unwinding releases the slot
    // state (the dd probe-fail line the golden never shows would
    // follow — the payload sentinel fires before any render).
    assert_eq!(w.input.nevts, 1, "control-method input line printed");
    let input::InputEvent::Registered {
        name,
        name_len,
        path,
        path_len,
    } = w.input.events[0];
    assert_eq!(&name[..name_len], b"Power Button");
    assert_eq!(
        core::str::from_utf8(&path[..path_len]).unwrap(),
        "/devices/platform/LNXPWRBN:00/input/input0"
    );
    assert_eq!(w.buttons.nevts, 0);
    assert!(!w.input.devs[0].used, "devm unwind released the slot");
    assert!(!w.events.slots[0].installed);

    // Fixed-event slot collision shape (double install on the same
    // event) — the table refuses; modeled via direct table use.
    assert_eq!(
        w.events.install(ACPI_EVENT_POWER_BUTTON, BUTTON_HANDLER_ID),
        Ok(())
    );
    assert_eq!(
        w.events
            .install(ACPI_EVENT_POWER_BUTTON, BUTTON_HANDLER_ID)
            .err(),
        Some(acpi_parse::fixed_events::FixedEventError::AlreadyExists)
    );
}

/// `acpi_button_event` (button.c:511-515) + the deferred
/// `acpi_button_notify` power-button path: HANDLED return,
/// queueing, KEY_POWER press/release + sync batches, the
/// pushed counter, and the suspended/WAKE gates.
#[test]
fn f10b_button_event_notify_power() {
    let mut w = World::new();
    let pdev = w.pdev(b"LNXPWRBN:00", b"LNXPWRBN");
    let mut ctx = ButtonCtx {
        core: &mut w.buttons,
        input: &mut w.input,
        fixed_events: &mut w.events,
    };
    let adev = ButtonAdev {
        device_type: acpi_parse::devices::BUS_TYPE_POWER_BUTTON,
        bus_id: b"PWRF",
        hid: b"LNXPWRBN",
    };
    acpi_button_probe(&mut ctx, &mut w.model, &mut w.tab, pdev, &adev).expect("probe");
    let _ = w.drain_renders();

    // The fixed-event handler queues the notify (deferred
    // OSL_NOTIFY_HANDLER execution) and reports HANDLED.
    assert_eq!(acpi_button::acpi_button_event(&mut w.buttons, 0), 1);
    assert_eq!(w.buttons.npending, 1);
    assert_eq!(
        w.buttons.pending[0].unwrap().event,
        acpi_button::ACPI_BUTTON_NOTIFY_STATUS
    );
    assert_eq!(w.buttons.recs[0].pushed, 0, "deferred: not yet notified");

    acpi_button::drain_notifies(&mut w.buttons, &mut w.input);
    assert_eq!(w.buttons.npending, 0);
    assert_eq!(w.buttons.wakeups, 1);
    assert_eq!(w.buttons.recs[0].pushed, 1);
    // The last flush is the release: EV_KEY KEY_POWER value 0.
    assert_eq!(w.input.last_flush_n, 1);
    assert_eq!(w.input.last_flush[0].ev, input::EV_KEY);
    assert_eq!(w.input.last_flush[0].code, 116); // KEY_POWER
    assert_eq!(w.input.last_flush[0].value, 0);
    assert_eq!(
        w.input.devs[0].key[116 / 64] & (1u64 << (116 % 64)),
        0,
        "released"
    );

    // Suspended: wakeup counted, no key report.
    w.buttons.recs[0].suspended = true;
    acpi_button::acpi_button_notify(
        &mut w.buttons,
        &mut w.input,
        0,
        acpi_button::ACPI_BUTTON_NOTIFY_STATUS,
    );
    assert_eq!(w.buttons.wakeups, 2);
    assert_eq!(w.buttons.recs[0].pushed, 1, "no report while suspended");

    // WAKE event: wakeup counted, no key report.
    w.buttons.recs[0].suspended = false;
    acpi_button::acpi_button_notify(
        &mut w.buttons,
        &mut w.input,
        0,
        acpi_button::ACPI_BUTTON_NOTIFY_WAKE,
    );
    assert_eq!(w.buttons.wakeups, 3);
    assert_eq!(w.buttons.recs[0].pushed, 1, "no report on WAKE");

    // Unsupported event: complete no-op.
    acpi_button::acpi_button_notify(&mut w.buttons, &mut w.input, 0, 99);
    assert_eq!(w.buttons.wakeups, 3);
}

/// A sleep button reports KEY_SLEEP (the keybit leg).
#[test]
fn f10b_button_notify_sleep_keycode() {
    let mut w = World::new();
    let pdev = w.pdev(b"LNXSLPBN:00", b"LNXSLPBN");
    let mut ctx = ButtonCtx {
        core: &mut w.buttons,
        input: &mut w.input,
        fixed_events: &mut w.events,
    };
    let adev = ButtonAdev {
        device_type: acpi_parse::devices::BUS_TYPE_SLEEP_BUTTON,
        bus_id: b"SLPF",
        hid: b"LNXSLPBN",
    };
    acpi_button_probe(&mut ctx, &mut w.model, &mut w.tab, pdev, &adev).expect("probe");
    let _ = w.drain_renders();
    acpi_button::acpi_button_notify(
        &mut w.buttons,
        &mut w.input,
        0,
        acpi_button::ACPI_BUTTON_NOTIFY_STATUS,
    );
    assert_eq!(w.buttons.recs[0].pushed, 1);
    assert_eq!(w.input.last_flush[0].code, 142); // KEY_SLEEP
}

/// The input core numbering + path machinery WITHOUT the button:
/// a plain input device under the platform bus directly (parent
/// class-less ⇒ glue dir under /devices/platform) — proves the
/// glue/path render is the input core's, not button-specific.
#[test]
fn f10b_input_core_plain_allocation() {
    let mut w = World::new();
    let pdev = w.pdev(b"myhost", b"HID0001");
    let idx =
        input::devm_input_allocate_device(&mut w.input, &mut w.model, &mut w.tab, pdev).unwrap();
    {
        let d = &mut w.input.devs[idx];
        input::input_set_name(d, b"Test Input");
        input::input_set_capability(d, input::EV_KEY, 1); // KEY_ESC
        d.bustype = input::BUS_HOST;
    }
    input::input_register_device(&mut w.input, &mut w.model, &mut w.tab, idx).unwrap();
    let kid = w.model.dev_kobj(w.input.devs[idx].dev);
    assert_eq!(w.tab.name(kid), b"input0");
    assert_eq!(w.path(kid), b"/devices/platform/myhost/input/input0");
    assert!(w.input.devs[idx].ev_has(input::EV_SYN));
    // dev->name render leg (input.c:2441): an UNNAMED input
    // renders "Unspecified device".
    assert_eq!(w.input.nevts, 1);
    let input::InputEvent::Registered { name, name_len, .. } = w.input.events[0];
    assert_eq!(&name[..name_len], b"Test Input");
}
