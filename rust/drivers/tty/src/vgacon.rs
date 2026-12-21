//! F.VT — `drivers/video/console/vgacon.c` (pinned v7.3.9, all cites
//! line-verified). The CON_INITCALL slice: `vgacon_register_screen`,
//! `vgacon_startup`, `vgacon_init`, `vgacon_cursor` +
//! `vgacon_set_cursor_size`, `vgacon_switch`, `vgacon_set_origin`,
//! `vgacon_save_screen`, `vgacon_set_palette`/`vga_set_palette`,
//! `vgacon_build_attr` and the EMPTY `vgacon_putcs` — the register-
//! exact device legs behind golden L116 `Console: colour VGA+ 80x25`
//! (design docs/design/fvt-vt-console.md §4.1/§10).
//!
//! Every register/VRAM access goes through the injected [`VgaIo`] —
//! the payload implements it with the real `inb`/`outb`/`outw` and
//! the identity-mapped 0xB8000 window (`VGA_MAP_MEM` era: no ioremap
//! layer yet, recorded deviation); host cells drive an emulated
//! register file + VRAM array and assert the EXACT access ledger
//! (design §10 "the exact golden device ledger").
//!
//! Recorded era scope (design §4.4): the scroll (0x3C4/0x3C5
//! hardscroll), blank/VESA, font, resize (`vgacon_doresize`),
//! scrolldelta and deinit legs stay UNIMPLEMENTED here — `no-scroll`
//! is absent from the pinned cmdline (`vga_hardscroll_user_enable`
//! keeps its default true, vgacon.c:95), `vga_is_gfx`/
//! `vga_palette_blanked`/`vga_vesa_blanked` are 0/false at this era,
//! and every path that would reach those legs is out-of-model
//! (fail-loud at the payload layer, never a silent skip).

use crate::vt::{DrvTag, VcData};

// --- ports (include/video/vga.h:40-65) ------------------------------
/// `VGA_CRT_IC` (vga.h:60) — CRTC index (color emulation).
pub const VGA_CRT_IC: u16 = 0x3D4;
/// `VGA_CRT_DC` (vga.h:40) — CRTC data (color emulation).
pub const VGA_CRT_DC: u16 = 0x3D5;
/// `VGA_CRT_IM`/`VGA_CRT_DM` (monochrome pair) — the mode-7 arms
/// (branch fidelity; not taken on the golden family).
pub const VGA_CRT_IM: u16 = 0x3B4;
pub const VGA_CRT_DM: u16 = 0x3B5;
/// `VGA_ATT_W` (vga.h:43) — attribute controller data WRITE port.
pub const VGA_ATT_W: u16 = 0x3C0;
/// `VGA_IS1_RC` (vga.h:50) — Input Status #1 (read resets the
/// attribute index/data flip-flop).
pub const VGA_IS1_RC: u16 = 0x3DA;
/// `VGA_PEL_IW` (vga.h:65) — DAC write index.
pub const VGA_PEL_IW: u16 = 0x3C8;
/// `VGA_PEL_D` (vga.h:52) — DAC data.
pub const VGA_PEL_D: u16 = 0x3C9;
/// `VGA_PEL_MSK` (vga.h:53) — DAC mask.
pub const VGA_PEL_MSK: u16 = 0x3C6;

// --- CRTC register indices (include/video/vga.h:84-106) -------------
pub const VGA_CRTC_H_DISP: u8 = 0x01;
pub const VGA_CRTC_OVERFLOW: u8 = 0x07;
pub const VGA_CRTC_MAX_SCAN: u8 = 0x09;
pub const VGA_CRTC_CURSOR_START: u8 = 0x0A;
pub const VGA_CRTC_CURSOR_END: u8 = 0x0B;
pub const VGA_CRTC_START_ADDR_H: u8 = 0x0C;
pub const VGA_CRTC_START_ADDR_L: u8 = 0x0D;
pub const VGA_CRTC_CURSOR_LOC_H: u8 = 0x0E;
pub const VGA_CRTC_CURSOR_LOC_L: u8 = 0x0F;
pub const VGA_CRTC_V_SYNC_END: u8 = 0x11;
pub const VGA_CRTC_V_DISP_END: u8 = 0x12;
pub const VGA_CRTC_OFFSET: u8 = 0x13;
pub const VGA_CRTC_MODE: u8 = 0x17;

/// `VIDEO_TYPE_*` (include/uapi/linux/screen_info.h:51-69).
pub const VIDEO_TYPE_MDA: u32 = 0x10;
pub const VIDEO_TYPE_CGA: u32 = 0x11;
pub const VIDEO_TYPE_EGAM: u32 = 0x20;
pub const VIDEO_TYPE_EGAC: u32 = 0x21;
pub const VIDEO_TYPE_VGAC: u32 = 0x22;
pub const VIDEO_TYPE_VLFB: u32 = 0x23;
pub const VIDEO_TYPE_EFI: u32 = 0x70;

/// `VIDEO_FLAGS_NOCURSOR` (include/uapi/linux/screen_info.h:71).
pub const VIDEO_FLAGS_NOCURSOR: u8 = 1 << 0;

/// `VGA_FONTWIDTH` (vgacon.c:63).
pub const VGA_FONTWIDTH: u32 = 8;

/// The identity `VGA_MAP_MEM` window base in the payload's [0,4 GiB)
/// map (vgacon.c:326 era — no ioremap layer; recorded deviation).
pub const VGA_VRAM_BASE: usize = 0xB8000;

/// `color_table` (drivers/tty/vt/vt.c:1399-1400).
pub const COLOR_TABLE: [u8; 16] = [0, 4, 2, 6, 1, 5, 3, 7, 8, 12, 10, 14, 9, 13, 11, 15];
/// `default_red[]` (vt.c:1404-1407).
pub const DEFAULT_RED: [u8; 16] = [
    0x00, 0xaa, 0x00, 0xaa, 0x00, 0xaa, 0x00, 0xaa, 0x55, 0xff, 0x55, 0xff, 0x55, 0xff, 0x55, 0xff,
];
/// `default_grn[]` (vt.c:1409-1412).
pub const DEFAULT_GRN: [u8; 16] = [
    0x00, 0x00, 0xaa, 0x55, 0x00, 0x00, 0xaa, 0xaa, 0x55, 0x55, 0xff, 0xff, 0x55, 0x55, 0xff, 0xff,
];
/// `default_blu[]` (vt.c:1414-1417).
pub const DEFAULT_BLU: [u8; 16] = [
    0x00, 0x00, 0x00, 0x00, 0xaa, 0xaa, 0xaa, 0xaa, 0x55, 0x55, 0x55, 0x55, 0xff, 0xff, 0xff, 0xff,
];

/// The zeropage `struct screen_info` subset the vgacon legs read
/// (include/uapi/linux/screen_info.h:11-24 field offsets). The
/// payload reads these LIVE from the runtime zeropage (the boot
/// stub's SeaBIOS-era capture; design §3) and hands a copy here in
/// the `setup_arch`-era register leg — never synthesized.
#[derive(Clone, Copy, Debug)]
pub struct ScreenInfo {
    /// `orig_x` @+0x00 (`unsigned char`).
    pub orig_x: u8,
    /// `orig_y` @+0x01 (`unsigned short` — u16 in C).
    pub orig_y: u16,
    /// `orig_video_mode` @+0x06.
    pub orig_video_mode: u8,
    /// `orig_video_cols` @+0x07.
    pub orig_video_cols: u8,
    /// `flags` @+0x08.
    pub flags: u8,
    /// `orig_video_ega_bx` @+0x0a.
    pub orig_video_ega_bx: u16,
    /// `orig_video_lines` @+0x0e.
    pub orig_video_lines: u8,
    /// `orig_video_isVGA` @+0x0f.
    pub orig_video_isvga: u8,
    /// `orig_video_points` @+0x10.
    pub orig_video_points: u16,
}

/// The device-access seam (design §5.5): byte in/out for the
/// `inb_p`/`outb_p` legs, the 16-bit `outw` for `write_vga`'s two
/// back-to-back word writes (vgacon.c:120-131), the 16-bit
/// `scr_readw`/`scr_writew` on the 0xB8000 window (offsets RELATIVE
/// to [`VGA_VRAM_BASE`]), and the `request_resource` ioport claims
/// (vgacon.c:218/:232/:244/:266/:277/:284 — return value IGNORED in
/// C, mirrored).
pub trait VgaIo {
    fn in8(&mut self, addr: u16) -> u8;
    fn out8(&mut self, addr: u16, val: u8);
    fn out16(&mut self, addr: u16, val: u16);
    fn vram_rd16(&mut self, off: usize) -> u16;
    fn vram_wr16(&mut self, off: usize, val: u16);
    fn claim_ioport(&mut self, name: &[u8], start: u16, end: u16);
}

/// The vgacon.c file-scope state (the module globals of the era).
#[derive(Clone, Copy, Debug)]
pub struct VgaCon {
    /// `vga_si` — installed by the setup-era register leg (None =
    /// the leg never ran; con_init would take the dummy path =
    /// out-of-model, design S-1).
    pub si: Option<ScreenInfo>,
    /// `vga_installed` mirrors `conswitchp = &vga_con` (the payload
    /// copies it into `VtCore::conswitchp` at the same instant).
    pub installed: bool,
    /// `vga_video_type`.
    pub video_type: u32,
    /// `vga_can_do_color`.
    pub can_do_color: bool,
    /// `vga_vram_size` (0x8000 on the golden VGA+ arm).
    pub vram_size: u32,
    /// `vga_video_port_reg` / `vga_video_port_val`.
    pub port_reg: u16,
    pub port_val: u16,
    /// `vga_video_font_height` / `vga_default_font_height`.
    pub font_height: u32,
    pub default_font_height: u32,
    /// `vga_scan_lines`.
    pub scan_lines: u32,
    /// `vga_video_num_columns` / `vga_video_num_lines`.
    pub num_cols: u32,
    pub num_lines: u32,
    /// `vgacon_xres` / `vgacon_yres`.
    pub xres: u32,
    pub yres: u32,
    /// `vga_hardscroll_user_enable` (module default true, :95 —
    /// `no-scroll` is absent from the pinned cmdline) /
    /// `vga_hardscroll_enabled`.
    pub hardscroll_user_enable: bool,
    pub hardscroll_enabled: bool,
    /// `vga_rolled_over` / `vga_is_gfx` / `vga_palette_blanked` /
    /// `vga_512_chars` — era-zero state.
    pub rolled_over: usize,
    pub is_gfx: bool,
    pub palette_blanked: bool,
    pub five12_chars: bool,
    /// `cursor_size_lastfrom` / `cursor_size_lastto` (:55-56,
    /// initial 0/0).
    pub cursor_lastfrom: i32,
    pub cursor_lastto: i32,
    /// The `static int vga_bootup_console` hack flag inside
    /// `vgacon_save_screen` (:1118).
    pub bootup_console: bool,
    /// Whether `vgacon_startup` already ran (C runs it exactly once
    /// from con_init in this era).
    pub startup_done: bool,
    /// The global `global_cursor_default` (vt.c:158, init -1) that
    /// `vgacon_init` (:408-410) fills from the LIVE si->flags;
    /// stored here because the vgacon leg owns the assignment.
    pub global_cursor_default: i32,
    /// `vga_vesa_blanked` (vgacon.c:107) — the VESA-blank save
    /// block is live (set by `vga_vesa_blank`).
    pub vesa_blanked: bool,
    /// `struct vgastate` (vgacon.c:96-105): the register save
    /// block `vga_vesa_blank` snapshots before suspending the
    /// display. `vgabase` is `port_reg - 4` (0x3D0 color).
    pub vga_state: VgaState,
}

impl VgaCon {
    pub const fn new() -> Self {
        VgaCon {
            si: None,
            installed: false,
            video_type: 0,
            can_do_color: false,
            vram_size: 0,
            port_reg: 0,
            port_val: 0,
            font_height: 0,
            default_font_height: 0,
            num_cols: 0,
            num_lines: 0,
            scan_lines: 0,
            xres: 0,
            yres: 0,
            hardscroll_user_enable: true, // vgacon.c:95
            hardscroll_enabled: false,
            rolled_over: 0,
            is_gfx: false,
            palette_blanked: false,
            five12_chars: false,
            cursor_lastfrom: 0,
            cursor_lastto: 0,
            bootup_console: false,
            startup_done: false,
            global_cursor_default: -1, // vt.c:158
            vesa_blanked: false,
            vga_state: VgaState::new(),
        }
    }
}

/// `struct vgastate` (vgacon.c:96-105) — the VESA-blank
/// register save block.
#[derive(Clone, Copy, Debug, Default)]
pub struct VgaState {
    pub seq_ctrl_index: u8,
    pub crt_ctrl_index: u8,
    pub crt_misc_io: u8,
    pub horizontal_total: u8,
    pub horiz_display_end: u8,
    pub start_horiz_retrace: u8,
    pub end_horiz_retrace: u8,
    pub overflow: u8,
    pub start_vert_retrace: u8,
    pub end_vert_retrace: u8,
    pub mode_control: u8,
    pub clocking_mode: u8,
}

impl VgaState {
    pub const fn new() -> Self {
        VgaState {
            seq_ctrl_index: 0,
            crt_ctrl_index: 0,
            crt_misc_io: 0,
            horizontal_total: 0,
            horiz_display_end: 0,
            start_horiz_retrace: 0,
            end_horiz_retrace: 0,
            overflow: 0,
            start_vert_retrace: 0,
            end_vert_retrace: 0,
            mode_control: 0,
            clocking_mode: 0,
        }
    }
}

/// `enum vesa_blank_mode` (include/video/vga.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VesaBlankMode {
    NoBlanking = 0,
    VSyncSuspend = 1,
    HSyncSuspend = 2,
    BlankMax = 3,
}

impl VesaBlankMode {
    /// The `vesa_blank_mode + 1` arithmetic of vt.c (the
    /// `enum` value used as a mode selector); out-of-range
    /// values clamp to the VSYNC arm (the C enum has no
    /// other reachable value past BlankMax).
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => VesaBlankMode::NoBlanking,
            1 => VesaBlankMode::VSyncSuspend,
            2 => VesaBlankMode::HSyncSuspend,
            _ => VesaBlankMode::BlankMax,
        }
    }
}

impl Default for VgaCon {
    fn default() -> Self {
        Self::new()
    }
}

/// `vgacon_register_screen()` (vgacon.c:1217-1225): the setup_arch-
/// era install leg (arch/x86/kernel/setup.c:1263-1267 ← the
/// `parse_boot_params` copy of `boot_params.screen_info`,
/// setup.c:531-534; design R-1). Idempotent on a NULL si or a
/// second call, exactly as C.
pub fn register_screen(vga: &mut VgaCon, si: ScreenInfo) {
    if vga.si.is_some() {
        return; // `if (!si || vga_si) return;` (si: Option handles NULL)
    }
    vga.installed = true; // conswitchp = &vga_con
    vga.si = Some(si); // vga_si = si
}

/// Why `vgacon_startup` refused the hardware (C's `goto no_vga` —
/// the dummy_con path, out-of-model for the golden family: the
/// payload fail-loud S-1/S-2 sentinel decodes these).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupRefused {
    /// `!vga_si` (:188) — the install leg never ran.
    SiNull,
    /// `orig_video_isVGA == VIDEO_TYPE_VLFB` (:189-190).
    VesaLfb,
    /// `orig_video_isVGA == VIDEO_TYPE_EFI` (:191).
    EfiFb,
    /// `orig_video_lines == 0` (:204).
    ZeroLines,
    /// `orig_video_cols == 0` (:205).
    ZeroCols,
    /// VGA16 modes 0x0D/0x0E/0x10/0x12/0x6A (:209-214).
    Vga16Mode,
    /// The VRAM presence probe failed (:339-353) — the pattern
    /// readbacks mismatched (the saved words ARE restored first,
    /// exactly as C).
    VramProbe,
}

/// `vgacon_startup()` (vgacon.c:184-369) in full C order. Returns
/// `display_desc` on success. All state assignments mirror the
/// branch chain (:216-323); the palette legs (:291-307) and the
/// VRAM presence probe (:335-357) run as the REAL device accesses
/// through `io`, interleaved EXACTLY where C performs them.
pub fn startup(vga: &mut VgaCon, io: &mut dyn VgaIo) -> Result<&'static [u8], StartupRefused> {
    let si = match vga.si {
        Some(si) => si,
        None => return Err(StartupRefused::SiNull),
    };
    // :188-192 (the no_vga gates)
    if si.orig_video_isvga as u32 == VIDEO_TYPE_VLFB {
        return Err(StartupRefused::VesaLfb);
    }
    if si.orig_video_isvga as u32 == VIDEO_TYPE_EFI {
        return Err(StartupRefused::EfiFb);
    }
    // :204-206
    if si.orig_video_lines == 0 {
        return Err(StartupRefused::ZeroLines);
    }
    if si.orig_video_cols == 0 {
        return Err(StartupRefused::ZeroCols);
    }
    // :209-214
    if matches!(si.orig_video_mode, 0x0D | 0x0E | 0x10 | 0x12 | 0x6A) {
        return Err(StartupRefused::Vga16Mode);
    }

    // :216-218
    vga.num_lines = si.orig_video_lines as u32;
    vga.num_cols = si.orig_video_cols as u32;
    // vgastate.vgabase = NULL (the vga_w io dispatch inside
    // vga_set_palette, vga.h:246-252)

    let desc: &[u8];
    let mut font_height_override: Option<u32> = None;
    // :220-323 the branch chain
    if si.orig_video_mode == 7 {
        // Monochrome display (:220-256; fidelity branch — the
        // golden family never takes it)
        // vga_vram_base = 0xb0000 — recorded as the pre-map value;
        // the model keeps the identity map only for 0xB8000, and a
        // mono selection is out-of-model (the payload gates
        // desc == b"VGA+").
        vga.port_reg = VGA_CRT_IM;
        vga.port_val = VGA_CRT_DM;
        if (si.orig_video_ega_bx & 0xff) != 0x10 {
            vga.video_type = VIDEO_TYPE_EGAM;
            vga.vram_size = 0x8000;
            desc = b"EGA+";
            io.claim_ioport(b"ega", 0x3B0, 0x3BF); // :226-234
        } else {
            vga.video_type = VIDEO_TYPE_MDA;
            vga.vram_size = 0x2000;
            desc = b"*MDA";
            io.claim_ioport(b"mda", 0x3B0, 0x3BB); // :237-250
            io.claim_ioport(b"mda", 0x3BF, 0x3BF);
            font_height_override = Some(14); // :255
        }
    } else {
        // Color (:258-317)
        vga.can_do_color = true;
        vga.port_reg = VGA_CRT_IC;
        vga.port_val = VGA_CRT_DC;
        if (si.orig_video_ega_bx & 0xff) != 0x10 {
            vga.vram_size = 0x8000;
            if si.orig_video_isvga == 0 {
                vga.video_type = VIDEO_TYPE_EGAC;
                desc = b"EGA";
                io.claim_ioport(b"ega", 0x3C0, 0x3DF); // :266-273
            } else {
                vga.video_type = VIDEO_TYPE_VGAC;
                desc = b"VGA+";
                io.claim_ioport(b"vga+", 0x3C0, 0x3DF); // :275-285

                // :291-296 the attribute-palette normalize — REAL
                // device traffic: 16 x { inb_p(0x3DA); outb_p(i,
                // 0x3C0); outb_p(i, 0x3C0) } (the 0x3DA read resets
                // the attribute flip-flop) then outb_p(0x20,0x3C0)
                // (write palette-index 0x20: enable the palette).
                for i in 0..16u8 {
                    io.in8(VGA_IS1_RC);
                    io.out8(VGA_ATT_W, i);
                    io.out8(VGA_ATT_W, i);
                }
                io.out8(VGA_ATT_W, 0x20);

                // :302-307 the DAC restore to the default colours.
                for i in 0..16usize {
                    io.out8(VGA_PEL_IW, COLOR_TABLE[i]);
                    io.out8(VGA_PEL_D, DEFAULT_RED[i]);
                    io.out8(VGA_PEL_D, DEFAULT_GRN[i]);
                    io.out8(VGA_PEL_D, DEFAULT_BLU[i]);
                }
            }
        } else {
            vga.video_type = VIDEO_TYPE_CGA;
            vga.vram_size = 0x2000;
            desc = b"*CGA";
            io.claim_ioport(b"cga", 0x3D4, 0x3D5); // :310-315
            font_height_override = Some(8); // :316
        }
    }

    // :326-329 VGA_MAP_MEM: the identity window (recorded deviation:
    // no ioremap era — a NULL mapping cannot occur for 0xB8000 here;
    // the probe below is the real presence test).
    // vga_vram_end = vga_vram_base + vga_vram_size; (:329 — derived)

    // :335-357 the VRAM presence probe — REAL 0xB8000 accesses in
    // the exact C order, restore-on-failure included.
    let saved1 = io.vram_rd16(0);
    let saved2 = io.vram_rd16(2);
    io.vram_wr16(0, 0xAA55);
    io.vram_wr16(2, 0x55AA);
    if io.vram_rd16(0) != 0xAA55 || io.vram_rd16(2) != 0x55AA {
        io.vram_wr16(0, saved1);
        io.vram_wr16(2, saved2);
        return Err(StartupRefused::VramProbe);
    }
    io.vram_wr16(0, 0x55AA);
    io.vram_wr16(2, 0xAA55);
    if io.vram_rd16(0) != 0x55AA || io.vram_rd16(2) != 0xAA55 {
        io.vram_wr16(0, saved1);
        io.vram_wr16(2, saved2);
        return Err(StartupRefused::VramProbe);
    }
    io.vram_wr16(0, saved1);
    io.vram_wr16(2, saved2);

    // :359-367 the EGAC/VGAC/EGAM family.
    if matches!(
        vga.video_type,
        VIDEO_TYPE_EGAC | VIDEO_TYPE_VGAC | VIDEO_TYPE_EGAM
    ) {
        vga.hardscroll_enabled = vga.hardscroll_user_enable;
        vga.default_font_height = si.orig_video_points as u32; // LIVE
        vga.font_height = si.orig_video_points as u32; // LIVE
        vga.scan_lines = vga.font_height * vga.num_lines;
    }

    // :322-323
    vga.xres = vga.num_cols * VGA_FONTWIDTH;
    vga.yres = vga.scan_lines;

    vga.startup_done = true;
    if let Some(fh) = font_height_override {
        vga.font_height = fh; // the MDA/CGA arms (:255/:316)
    }
    Ok(desc)
}

/// `write_vga()` (vgacon.c:120-131): the two back-to-back `outw`s
/// at the CRTC index port — reproduce the EXACT access width and
/// byte split (the C code writes `reg + (val & 0xff00)` then
/// `reg + 1 + ((val << 8) & 0xff00)`; the portio layer byte-splits
/// each into an index write at `port` and a data write at
/// `port + 1`; CR[reg] receives `val >> 8` and CR[reg+1] receives
/// `val & 0xff` — parity with C byte-for-byte, no "fix").
pub fn write_vga(io: &mut dyn VgaIo, port_reg: u16, reg: u8, val: u32) {
    let v1 = (reg as u32 + (val & 0xff00)) as u16;
    io.out16(port_reg, v1);
    let v2 = (reg as u32 + 1 + ((val << 8) & 0xff00)) as u16;
    io.out16(port_reg, v2);
}

/// `vga_set_mem_top()` (vgacon.c:134-137): `write_vga(12,
/// (c->vc_visible_origin - vga_vram_base) / 2)`.
pub fn set_mem_top(io: &mut dyn VgaIo, vga: &VgaCon, visible_origin: usize) {
    write_vga(
        io,
        vga.port_reg,
        VGA_CRTC_START_ADDR_H,
        ((visible_origin - VGA_VRAM_BASE) / 2) as u32,
    );
}

/// `vgacon_init()` (vgacon.c:372-411), `init = true` (the default
/// console — vgacon cannot be a module). State-only (no device
/// legs). The uni_pagedict legs are the recorded unimap absence
/// (design §4.4); `global_cursor_default` fills from the LIVE
/// si->flags (:408-410).
pub fn vgacon_init(vga: &mut VgaCon, vc: &mut VcData, init: bool) {
    let _ = init; // init==true era: the manual dimension assignment
    vc.vc_can_do_color = vga.can_do_color;
    vc.vc_scan_lines = vga.scan_lines;
    vc.vc_font_height = vga.font_height;
    vc.vc_cell_height = vga.font_height;
    // :389-393 (init arm)
    vc.vc_cols = vga.num_cols;
    vc.vc_rows = vga.num_lines;
    vc.vc_complement_mask = 0x7700; // :395
    if vga.five12_chars {
        vc.vc_hi_font_mask = 0x0800; // :396-398
    }
    // :400-407 the unimap legs: recorded absent (design §4.4).
    // :408-410
    if vga.global_cursor_default == -1 {
        let si = vga.si.expect("install leg ran (register_screen)");
        vga.global_cursor_default = i32::from(si.flags & VIDEO_FLAGS_NOCURSOR == 0);
    }
}

/// `vgacon_set_cursor_size()` (vgacon.c:479-508) with the
/// `cursor_size_lastfrom/lastto` memo (initial 0/0). The CR
/// 0x0A/0x0B reads are LIVE read-modify-writes (design R-2).
pub fn set_cursor_size(vga: &mut VgaCon, io: &mut dyn VgaIo, from: i32, to: i32) {
    if from == vga.cursor_lastfrom && to == vga.cursor_lastto {
        return; // :482-484
    }
    vga.cursor_lastfrom = from;
    vga.cursor_lastto = to;
    // :488-496 (vga_video_type >= VIDEO_TYPE_VGAC on the golden
    // family; the else arm (curs=cure=0) is MDA/CGA-era fidelity)
    let (mut curs, mut cure) = if vga.video_type >= VIDEO_TYPE_VGAC {
        io.out8(vga.port_reg, VGA_CRTC_CURSOR_START);
        let s = io.in8(vga.port_val) as i32;
        io.out8(vga.port_reg, VGA_CRTC_CURSOR_END);
        let e = io.in8(vga.port_val) as i32;
        (s, e)
    } else {
        (0, 0)
    };
    curs = (curs & 0xc0) | from; // :498-499
    cure = (cure & 0xe0) | to;
    io.out8(vga.port_reg, VGA_CRTC_CURSOR_START); // :501-504
    io.out8(vga.port_val, curs as u8);
    io.out8(vga.port_reg, VGA_CRTC_CURSOR_END);
    io.out8(vga.port_val, cure as u8);
}

/// `vgacon_cursor()` (vgacon.c:510-573): the `KD_TEXT` gate, the
/// `vgacon_restore_screen` no-op check (:177-182 —
/// `vc_origin != vc_visible_origin` forces a scrolldelta, which is
/// the recorded runtime-era absence; here both origins are always
/// equal on the golden path — a mismatch is a payload gate), the
/// `write_vga(14, (vc_pos - vga_vram_base)/2)` cursor-position pair
/// and the `CUR_SIZE` ladder (:536-571). `global cursor` semantics
/// per design R-2.
pub fn vgacon_cursor(vga: &mut VgaCon, io: &mut dyn VgaIo, vc: &VcData, enable: bool) {
    if vc.vc_mode != crate::vt::KD_TEXT {
        return; // :514-516
    }
    // vgacon_restore_screen (:177-182 via :520): NO-OP iff origins
    // equal; a mismatch would be the unmodeled scrolldelta.
    debug_assert_eq!(vc.vc_origin, vc.vc_visible_origin);

    let c_height = vc.vc_cell_height; // :522

    // :524 — cursor position (the CR 0x0E/0x0F pair, write_vga
    // order: CR[0x0E] receives the HIGH byte, CR[0x0F] the LOW).
    // Every cursor leg in this era runs with the VRAM origin (the
    // payload's endstate gate asserts the invariant; a shadow
    // origin here is a broken init order).
    debug_assert!(vc.vc_pos >= VGA_VRAM_BASE);
    write_vga(
        io,
        vga.port_reg,
        VGA_CRTC_CURSOR_LOC_H,
        ((vc.vc_pos - VGA_VRAM_BASE) / 2) as u32,
    );

    if !enable {
        // :528-533 hide: (31,30) on VGAC+
        if vga.video_type >= VIDEO_TYPE_VGAC {
            set_cursor_size(vga, io, 31, 30);
        } else {
            set_cursor_size(vga, io, 31, 31);
        }
        return;
    }
    // :536-571 the CUR_SIZE ladder (c_height = 16 on the golden
    // family: the `c_height < 10` arms are legacy fidelity).
    match vc.vc_cursor_type & 0xf {
        crate::vt::CUR_UNDERLINE => set_cursor_size(
            vga,
            io,
            (c_height - if c_height < 10 { 2 } else { 3 }) as i32,
            (c_height - if c_height < 10 { 1 } else { 2 }) as i32,
        ),
        crate::vt::CUR_TWO_THIRDS => set_cursor_size(
            vga,
            io,
            (c_height / 3) as i32,
            (c_height - if c_height < 10 { 1 } else { 2 }) as i32,
        ),
        crate::vt::CUR_LOWER_THIRD => set_cursor_size(
            vga,
            io,
            (c_height * 2 / 3) as i32,
            (c_height - if c_height < 10 { 1 } else { 2 }) as i32,
        ),
        crate::vt::CUR_LOWER_HALF => set_cursor_size(
            vga,
            io,
            (c_height / 2) as i32,
            (c_height - if c_height < 10 { 1 } else { 2 }) as i32,
        ),
        crate::vt::CUR_NONE => {
            if vga.video_type >= VIDEO_TYPE_VGAC {
                set_cursor_size(vga, io, 31, 30);
            } else {
                set_cursor_size(vga, io, 31, 31);
            }
        }
        _ => set_cursor_size(vga, io, 1, c_height as i32), // default: CUR_BLOCK/others
    }
}

/// `vgacon_switch()` (vgacon.c:619-649): state + the shadow→VRAM
/// `scr_memcpyw` + the xres/yres no-doresize check. NO register
/// ports (design R-3 — the 0x3C4/0x3C5 hardscroll leg belongs to
/// `vgacon_scroll`, runtime era). Returns the C `update` value
/// (false → redraw_screen skips its do_update_region leg).
pub fn vgacon_switch(vga: &mut VgaCon, io: &mut dyn VgaIo, vc: &VcData) -> bool {
    let x = vc.vc_cols * VGA_FONTWIDTH;
    let y = vc.vc_rows * vc.vc_cell_height;
    let rows = match vga.si {
        Some(si) => (si.orig_video_lines as u32) * vga.default_font_height / vc.vc_cell_height,
        None => 0, // unreachable here (startup ran); gate-safe
    };
    // :630-631 "save screen size here as it's the only way we can
    // spot the screen has been resized".
    vga.num_cols = vc.vc_cols;
    vga.num_lines = vc.vc_rows;

    if !vga.is_gfx {
        // :637-640 scr_memcpyw(vc_origin, vc_screenbuf,
        // min(vc_screenbuf_size, vga_vram_size)) — REAL VRAM writes
        // of the shadow content at the CURRENT origin (VRAM on the
        // golden path).
        let count = core::cmp::min(vc.vc_screenbuf_size as usize, vga.vram_size as usize) / 2;
        let origin_off = vc.vc_origin - VGA_VRAM_BASE;
        for w in 0..count {
            io.vram_wr16(origin_off + w * 2, vc.vc_screenbuf[w]);
        }
        // :642-646 the doresize gate — on the pinned SeaBIOS family
        // x == vgacon_xres and y == vgacon_yres (and the rows
        // condition holds), so vgacon_doresize NEVER runs; reaching
        // it would be the runtime resize absence (the payload
        // endstate gate, design §4.4).
        let si = vga.si.expect("startup ran");
        let would_resize = (vga.xres != x || vga.yres != y)
            && (vc.vc_cols.is_multiple_of(2)
                && vc.vc_cols <= si.orig_video_cols as u32
                && vc.vc_rows <= rows);
        debug_assert!(
            !would_resize,
            "vgacon_doresize is unmodeled (runtime-era resize)"
        );
    }
    false // :648 "Redrawing not needed"
}

/// `vgacon_set_origin()` (vgacon.c:1105-1113): the `vga_is_gfx` /
/// `console_blanked` gates, origin = visible_origin =
/// `vga_vram_base` (NO CR reads in v7.3.9 — design R-3 correction),
/// `vga_set_mem_top`, `vga_rolled_over = 0`, returns true.
pub fn vgacon_set_origin(
    vga: &mut VgaCon,
    io: &mut dyn VgaIo,
    vc: &mut VcData,
    console_blanked: bool,
) -> bool {
    if vga.is_gfx || (console_blanked && !vga.palette_blanked) {
        return false; // :1107-1109
    }
    vc.vc_origin = VGA_VRAM_BASE;
    vc.vc_visible_origin = VGA_VRAM_BASE;
    set_mem_top(io, vga, vc.vc_visible_origin); // :1111
    vga.rolled_over = 0;
    true
}

/// `vgacon_save_screen()` (vgacon.c:1116-1135): the FIRST-call hack
/// (state.x/y = the LIVE `si->orig_x/orig_y`) + the REAL
/// `scr_memcpyw(vc_screenbuf, vc_origin, min(screenbuf_size,
/// vga_vram_size))` VRAM→shadow copy.
pub fn vgacon_save_screen(vga: &mut VgaCon, io: &mut dyn VgaIo, vc: &mut VcData) {
    if !vga.bootup_console {
        // :1121-1128 (the bootup-console parameters hack)
        vga.bootup_console = true;
        if let Some(si) = vga.si {
            vc.state.x = si.orig_x as usize;
            vc.state.y = si.orig_y as usize;
        }
    }
    // :1131-1134
    if !vga.is_gfx {
        let count = core::cmp::min(vc.vc_screenbuf_size as usize, vga.vram_size as usize) / 2;
        let origin_off = vc.vc_origin - VGA_VRAM_BASE;
        for w in 0..count {
            vc.vc_screenbuf[w] = io.vram_rd16(origin_off + w * 2);
        }
    }
}

/// `vgacon_set_palette()` (vgacon.c:664-670) gate + the
/// `vga_set_palette()` body (:651-662, `vga_w` with `vgabase` NULL
/// → the io ports, vga.h:246-252): out 0x3C6 = 0xff then the
/// 16×(DAC index + r/g/b) stream with the vc palette words
/// shifted `>> 2`. `is_visible` is the vt layer's
/// `con_is_visible(vc)` (console_struct.h:238).
pub fn vgacon_set_palette(vga: &VgaCon, io: &mut dyn VgaIo, vc: &VcData, is_visible: bool) {
    if vga.video_type != VIDEO_TYPE_VGAC || vga.palette_blanked || !is_visible {
        return;
    }
    io.out8(VGA_PEL_MSK, 0xff);
    for (i, entry) in COLOR_TABLE.iter().enumerate() {
        io.out8(VGA_PEL_IW, *entry);
        for k in 0..3usize {
            io.out8(VGA_PEL_D, (vc.vc_palette[i * 3 + k] >> 2) as u8);
        }
    }
}

/// `vgacon_build_attr()` (vgacon.c:1139-1160) — the vt-layer
/// `build_attr` dispatch target (vt.c:678-684) used by
/// `update_attr` (the `vc_video_erase_char` value the csi_J fill
/// writes). `intensity` follows `enum vc_intensity`
/// (console_struct.h:25-29: HALF_BRIGHT=0, NORMAL=1, BOLD=2).
#[allow(clippy::too_many_arguments)]
pub fn vgacon_build_attr(
    vga: &VgaCon,
    vc: &VcData,
    color: u8,
    intensity: u32,
    blink: bool,
    underline: bool,
    reverse: bool,
    italic: bool,
) -> u8 {
    let mut attr = color;
    if vga.can_do_color {
        if italic {
            attr = (attr & 0xF0) | vc.vc_itcolor;
        } else if underline {
            attr = (attr & 0xF0) | vc.vc_ulcolor;
        } else if intensity == crate::vt::VCI_HALF_BRIGHT {
            attr = (attr & 0xF0) | vc.vc_halfcolor;
        }
    }
    if reverse {
        // C: `((attr >> 4) | (attr << 4)) & 0x77` — a nibble swap,
        // i.e. rotate_left(4) on the u8 (identical under the mask).
        attr = (attr & 0x88) | (attr.rotate_left(4) & 0x77);
    }
    if blink {
        attr ^= 0x80;
    }
    if intensity == crate::vt::VCI_BOLD {
        attr ^= 0x08;
    }
    if !vga.can_do_color {
        if italic {
            attr = (attr & 0xF8) | 0x02;
        } else if underline {
            attr = (attr & 0xF8) | 0x01;
        } else if intensity == crate::vt::VCI_HALF_BRIGHT {
            attr = (attr & 0xF0) | 0x08;
        }
    }
    attr
}

/// `vgacon_putcs()` (vgacon.c:1192-1193): the EMPTY function in
/// v7.3.9 — `do_update_region`'s per-run dispatch performs NO
/// device leg (design R-4; the real visible clear is csi_J's
/// scr_memsetw directly into VRAM). Kept as a named no-op so the
/// dispatch site reads like C.
pub fn vgacon_putcs(_vc: &VcData, _s_first: u16, _count: usize, _ypos: usize, _xpos: usize) {}

/// The `consw` identity used by the vt-layer dispatch (design §5.3:
/// enum dispatch keyed on the DrvTag model — no dyn).
pub const VGA_CON: DrvTag = DrvTag::Vga;

/// `vgacon_scrolldelta()` (vgacon.c:139-177): the scrollback
/// offset arithmetic over the VRAM wrap (`vga_rolled_over` is
/// the era's 0 — no rollover yet), then `vga_set_mem_top`.
/// `lines == 0` restores the visible origin to the screen
/// origin (the "turn scrollback off" leg).
pub fn vgacon_scrolldelta(vga: &mut VgaCon, io: &mut dyn VgaIo, vc: &mut VcData, lines: i32) {
    let scr_end = vc.vc_scr_end.wrapping_sub(VGA_VRAM_BASE);
    let vorigin = vc.vc_visible_origin.wrapping_sub(VGA_VRAM_BASE);
    let origin = vc.vc_origin.wrapping_sub(VGA_VRAM_BASE);
    let margin = vc.vc_size_row as usize * 4;
    let (from, wrap): (usize, usize) = if vga.rolled_over > scr_end + margin {
        (scr_end, vga.rolled_over + vc.vc_size_row as usize)
    } else {
        (0, vga.vram_size as usize)
    };
    let from_off = ((vorigin.wrapping_sub(from).wrapping_add(wrap)) as i64 % wrap as i64)
        + i64::from(lines) * (vc.vc_size_row as i64);
    let avail = (origin.wrapping_sub(from).wrapping_add(wrap)) % wrap;
    let mut margin = margin as i64;
    if (avail as i64) < 2 * margin {
        margin = 0;
    }
    let mut from_off = from_off;
    if from_off < margin {
        from_off = 0;
    }
    if from_off > avail as i64 - margin {
        from_off = avail as i64;
    }
    vc.vc_visible_origin = VGA_VRAM_BASE + ((from as i64 + from_off) % wrap as i64) as usize;
    set_mem_top(io, vga, vc.vc_visible_origin);
}

// ===========================================================================
// Console blanking (vgacon.c:688-830) — the `con_blank` dispatch.
// ===========================================================================

/// `vga_r` (vga.h:233-236): indexed CRTC register read.
/// (Used by the VESA save leg's CRTC reads via the explicit
/// index/data pairs in `vga_vesa_blank`; kept for the
/// register-level callers.)
#[allow(dead_code)]
fn read_vga(io: &mut dyn VgaIo, port_reg: u16, reg: u8) -> u8 {
    io.out8(port_reg, reg);
    io.in8(port_reg.wrapping_add(1))
}

/// `vga_w` (vga.h:238-241): indexed CRTC register write.
fn write_vga8(io: &mut dyn VgaIo, port_reg: u16, reg: u8, val: u8) {
    io.out8(port_reg, reg);
    io.out8(port_reg.wrapping_add(1), val);
}

/// `vga_rseq` (vga.h:242-245): sequencer register read (0x3C4/0x3C5).
fn read_seq(io: &mut dyn VgaIo, reg: u8) -> u8 {
    io.out8(0x3C4, reg);
    io.in8(0x3C5)
}

/// `vga_wseq` (vga.h:246-249): sequencer register write.
fn write_seq(io: &mut dyn VgaIo, reg: u8, val: u8) {
    io.out8(0x3C4, reg);
    io.out8(0x3C5, val);
}

/// `VGA_SEQ_CLOCK_MODE` (vga.h:88).
pub const VGA_SEQ_CLOCK_MODE: u8 = 0x01;
/// Sequencer index port (0x3C4; `VGA_SEQ_I` in vga.h is the
/// port-base-relative offset — the model uses absolute ports).
pub const VGA_SEQ_PORT: u16 = 0x3C4;
/// `VGA_MIS_R` (vga.h:51) — miscellaneous read port.
pub const VGA_MIS_R: u16 = 0x3CC;
/// `VGA_MIS_W` (vga.h:52) — miscellaneous write port.
pub const VGA_MIS_W: u16 = 0x3C2;
/// `BLANK` (vgacon.c:64): the blank fill word (space, attr 7).
pub const BLANK_WORD: u16 = 0x0720;

/// `vga_vesa_blank()` (vgacon.c:688-756): snapshot the
/// CRTC/sequencer state once, enable video, then suspend
/// vertical (and optionally horizontal) sync. The
/// `raw_spin_lock_irq(&vga_lock)` legs are the recorded
/// lock-era absence (single boot thread).
fn vga_vesa_blank(vga: &mut VgaCon, io: &mut dyn VgaIo, mode: VesaBlankMode) {
    if !vga.vesa_blanked {
        vga.vga_state.seq_ctrl_index = io.in8(VGA_SEQ_PORT);
        vga.vga_state.crt_ctrl_index = io.in8(vga.port_reg);
        vga.vga_state.crt_misc_io = io.in8(VGA_MIS_R);
        io.out8(vga.port_reg, 0x00);
        vga.vga_state.horizontal_total = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x01);
        vga.vga_state.horiz_display_end = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x04);
        vga.vga_state.start_horiz_retrace = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x05);
        vga.vga_state.end_horiz_retrace = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x07);
        vga.vga_state.overflow = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x10);
        vga.vga_state.start_vert_retrace = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x11);
        vga.vga_state.end_vert_retrace = io.in8(vga.port_val);
        io.out8(vga.port_reg, 0x17);
        vga.vga_state.mode_control = io.in8(vga.port_val);
        vga.vga_state.clocking_mode = read_seq(io, VGA_SEQ_CLOCK_MODE);
    }
    // "0x20" is VIDEO_ENABLE_bit in register 01 of sequencer.
    write_seq(io, VGA_SEQ_CLOCK_MODE, vga.vga_state.clocking_mode | 0x20);
    if vga.vga_state.crt_misc_io & 0x80 == 0x80 {
        io.out8(VGA_MIS_W, vga.vga_state.crt_misc_io & 0xEF);
    }
    if mode as u32 & 1 != 0 {
        // VESA_VSYNC_SUSPEND: EndVertRetrace -> 0x40, StartVertRetrace -> 0xFF.
        io.out8(vga.port_reg, 0x10);
        io.out8(vga.port_val, 0xFF);
        io.out8(vga.port_reg, 0x11);
        io.out8(vga.port_val, 0x40);
        io.out8(vga.port_reg, 0x07);
        io.out8(vga.port_val, vga.vga_state.overflow | 0x84);
    }
    if mode as u32 & 2 != 0 {
        // VESA_HSYNC_SUSPEND: EndHorizRetrace -> 0, StartHorizRetrace -> 0xFF.
        io.out8(vga.port_reg, 0x04);
        io.out8(vga.port_val, 0xFF);
        io.out8(vga.port_reg, 0x05);
        io.out8(vga.port_val, 0x00);
    }
    io.out8(VGA_SEQ_PORT, vga.vga_state.seq_ctrl_index);
    io.out8(vga.port_reg, vga.vga_state.crt_ctrl_index);
}

/// `vga_vesa_unblank()` (vgacon.c:758-787): restore the
/// snapshot taken by `vga_vesa_blank`.
fn vga_vesa_unblank(vga: &mut VgaCon, io: &mut dyn VgaIo) {
    io.out8(VGA_MIS_W, vga.vga_state.crt_misc_io);
    write_vga8(io, vga.port_reg, 0x00, vga.vga_state.horizontal_total);
    write_vga8(io, vga.port_reg, 0x01, vga.vga_state.horiz_display_end);
    write_vga8(io, vga.port_reg, 0x04, vga.vga_state.start_horiz_retrace);
    write_vga8(io, vga.port_reg, 0x05, vga.vga_state.end_horiz_retrace);
    write_vga8(io, vga.port_reg, 0x07, vga.vga_state.overflow);
    write_vga8(io, vga.port_reg, 0x10, vga.vga_state.start_vert_retrace);
    write_vga8(io, vga.port_reg, 0x11, vga.vga_state.end_vert_retrace);
    write_vga8(io, vga.port_reg, 0x17, vga.vga_state.mode_control);
    write_seq(io, VGA_SEQ_CLOCK_MODE, vga.vga_state.clocking_mode);
    io.out8(VGA_SEQ_PORT, vga.vga_state.seq_ctrl_index);
    io.out8(vga.port_reg, vga.vga_state.crt_ctrl_index);
}

/// `vga_pal_blank()` (vgacon.c:789-800): zero all 16 DAC
/// entries (palette blanking).
fn vga_pal_blank(io: &mut dyn VgaIo) {
    io.out8(VGA_PEL_MSK, 0xFF);
    for i in 0..16u16 {
        io.out8(VGA_PEL_IW, i as u8);
        io.out8(VGA_PEL_D, 0);
        io.out8(VGA_PEL_D, 0);
        io.out8(VGA_PEL_D, 0);
    }
}

/// `vgacon_blank()` (vgacon.c:802-830) — the `con_blank`
/// dispatch. Returns `true` when the caller must restore
/// the screen itself (`update_screen`).
pub fn vgacon_blank(
    vga: &mut VgaCon,
    io: &mut dyn VgaIo,
    vc: &mut VcData,
    blank: VesaBlankMode,
    mode_switch: bool,
) -> bool {
    match blank {
        VesaBlankMode::NoBlanking => {
            // Unblank.
            if vga.vesa_blanked {
                vga_vesa_unblank(vga, io);
                vga.vesa_blanked = false;
            }
            if vga.palette_blanked {
                // `vga_set_palette(c, color_table)` — the DAC
                // restore leg (visible console).
                vgacon_set_palette(vga, io, vc, true);
                vga.palette_blanked = false;
                return false;
            }
            vga.is_gfx = false;
            // Tell console.c that it has to restore the screen itself.
            true
        }
        VesaBlankMode::VSyncSuspend => {
            if !mode_switch && vga.video_type == VIDEO_TYPE_VGAC {
                vga_pal_blank(io);
                vga.palette_blanked = true;
                return false;
            }
            // `vgacon_set_origin(c)` — the shadow-origin fallback
            // (blanked consoles keep the shadow origin).
            if !vgacon_set_origin(vga, io, vc, true) {
                vc.vc_origin = VGA_VRAM_BASE;
            }
            // `scr_memsetw(vga_vram_base, BLANK, vc_screenbuf_size)`.
            let count = vc.vc_screenbuf_size as usize / 2;
            for w in 0..count {
                io.vram_wr16(w * 2, BLANK_WORD);
            }
            if mode_switch {
                vga.is_gfx = true;
            }
            true
        }
        VesaBlankMode::HSyncSuspend => {
            vga_vesa_blank(vga, io, VesaBlankMode::HSyncSuspend);
            vga.vesa_blanked = true;
            true
        }
        VesaBlankMode::BlankMax => {
            // Unreachable in the C switch (no arm); fail loud.
            debug_assert!(false, "vgacon_blank: VESA_BLANK_MAX has no arm");
            true
        }
    }
}
