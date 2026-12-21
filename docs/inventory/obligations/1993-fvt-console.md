- **F.VT — VT layer** (drivers/tty/vt): **con_init slice LANDED
  2026-12-20** (F.VTb crate `543c8fc`: rust/drivers/tty
  {vt.rs,vgacon.rs} upstream-aligned bodies + 7 host cells with the
  exact 8240-op con_init device ledger; F.VTc payload: the REAL
  `con_init` as the FIRST `.con_initcall` cell (f7), the efi-gated
  LIVE-zeropage `vgacon_register_screen` install leg, the REAL
  `register_console(&vt_console_driver)` silent NoMatch no-op, the
  "vga+" request_resource claim on the LIVE ioport tree (static
  resource flags=IO — request_resource, NOT request_region; the
  F.9 roots instantiation moved to the console era as the first
  live claim), the L116 re-earned from the REAL vt.c:3904 pr_info
  site, the modeled no_vga/desc/record chains RETIRED, and the
  functional endstate gates (LIVE CR 0C/0D/0E/0F + 0A/0B-vs-captured
  residue, VRAM==shadow, vt/vga objects, ioport census; codes
  0x1201-0x1247). Evidence docs/evidence/
  fvt-vt-console-payload/ + fvt-vt-console-crate (F.VTb); matrix
  fvt1. STAYS OPEN (vt runtime layer): vc_allocate/con_open/
  con_install, the console_timer blank/restore legs, selection/SAK
  workqueues, runtime con_switch/con_scroll/vc_scrollback,
  vt_ioctl/ioctl keyboard legs, font ops + vgacon_doresize, the
  dummy_con fallback arms, con_close/release_mem.
