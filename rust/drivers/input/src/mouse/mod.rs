//! `drivers/input/mouse/` — the F.11c slice: the psmouse core and
//! the vendor protocol modules the pinned `psmouse_protocols[]`
//! table reaches on this family (probe ladder order:
//! focaltech → lifebook → thinking → synaptics → cypress → alps →
//! genius → ps2pp → trackpoint → intellimouse/explorer defaults).

pub mod alps;
pub mod cypress_ps2;
pub mod focaltech;
pub mod lifebook;
pub mod logips2pp;
pub mod psmouse_base;
pub mod synaptics;
pub mod trackpoint;
