//! F.18b derivation guard (docs/design/f18b-sigframe.md): the
//! reference-config fixture path through the F.18b crate MUST
//! reproduce the golden's `signal: max sigframe size: 1440`
//! (m4096 L145 / defconfig L140). Re-derives the whole chain from
//! the crate's pinned constants — any constants edit that drifts
//! the value fails here, not in a boot.

use signal::{
    fpu_get_fpstate_size, fpu_init_system_xstate_size_legacy, max_sigframe_size,
    SIZEOF_FREGS_STATE, SIZEOF_FXREGS_STATE, SIZEOF_SIGFRAME_IA32,
};

#[test]
fn fixture_path_is_golden_1440() {
    // Fixture (pinned): FPU present, FXSR present, XSAVE absent
    // (the golden shows only "x87 FPU will use FXSAVE", no
    // XSAVE-feature lines).
    let max_size = fpu_init_system_xstate_size_legacy(true, true).unwrap();
    assert_eq!(max_size, SIZEOF_FXREGS_STATE); // 512
    assert_eq!(SIZEOF_FREGS_STATE, 112);
    let fpu_default = fpu_get_fpstate_size(max_size, false, true);
    // 512 + (IA32_EMULATION && FXSR) -> +112.
    assert_eq!(fpu_default, 512 + 112);
    let m = max_sigframe_size(fpu_default, SIZEOF_SIGFRAME_IA32);
    // round_up(732 + 15 + 624 + 63, 16) = round_up(1434, 16).
    assert_eq!(SIZEOF_SIGFRAME_IA32, 732);
    assert_eq!(m, 1440, "golden L145 must stay derivable");
}

#[test]
fn legacy_fpregs_only_fixture_variant() {
    // FPU present, no FXSR: max = fregs 112, no IA32 extra leg
    // (use_fxsr false) -> fpu_default 112.
    let max_size = fpu_init_system_xstate_size_legacy(true, false).unwrap();
    assert_eq!(max_size, 112);
    let fpu_default = fpu_get_fpstate_size(max_size, false, false);
    assert_eq!(fpu_default, 112);
    let m = max_sigframe_size(fpu_default, SIZEOF_SIGFRAME_IA32);
    // 732 + 15 + 112 + 63 = 922 -> round_up(922, 16) = 928.
    assert_eq!(m, 928);
}

#[test]
fn no_fpu_arm_is_out_of_model() {
    assert!(fpu_init_system_xstate_size_legacy(false, true).is_none());
}

#[test]
fn round_up_edges() {
    // Exact multiple stays; +1 steps to the next block.
    assert_eq!(max_sigframe_size(624, 732), 1440); // 1434 -> 1440
                                                   // Exact-multiple edge: choose fpu_default Y with
                                                   // (732 + 15 + Y + 63) % 16 == 0 -> (810 + Y) % 16 == 0 -> Y=6:
                                                   // total 816 stays 816.
    assert_eq!(max_sigframe_size(6, 732), 816);
}
