// SPDX-License-Identifier: GPL-2.0-only
// Ferrinux xtask — build orchestration and image verification tooling.
//
// This is BUILD TOOLING (AGENTS.md-permitted format), not kernel logic.
// It drives: setup block assembly (gcc -m16, baseline kbuild pattern),
// payload compilation (cargo/rustc, x86_64-unknown-none), image assembly
// (bzImage form: pad4k(setup) || payload + header field patching), and
// verification against the documented loader contract
// (docs/design/x86-boot-slice.md).
//
// Usage:
//   cargo xtask build [--record NAME] [--milestone LABEL] [--layout L]
//       Full build -> dist/ferrinux-mb1-x86_64.bin + JSON build record.
//       --layout:   compressed (DEFAULT since M-B.6, design
//                   x86-compressed-boot.md D12: image payload =
//                   decompressor stub + gz piggy) | uncompressed (the
//                   M-B.1..M-B.5 layout; regression differential).
//       --record:   record file name inside dist/ (default
//                   build-record.json; milestone captures pass e.g.
//                   build-record-mb2.json so earlier records stay frozen).
//       --milestone: milestone label stored in the JSON (default
//                   "unlabeled"; pass the milestone when curating evidence).
//   cargo xtask verify <img>   verify an existing image's header fields

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

struct Ctx {
    boot_dir: PathBuf,   // rust/arch/x86/boot (setup.S + setup.ld, upstream home)
    payload_dir: PathBuf, // rust/arch/x86/kernel/kernel-x86-64
    stub_dir: PathBuf,   // rust/arch/x86/boot/compressed (M-B.6b; STANDALONE crate)
    build_dir: PathBuf,   // <repo root>/build (intermediates)
    dist_dir: PathBuf,    // <repo root>/dist (outputs + records)
}

impl Ctx {
    fn new() -> Self {
        // CARGO_MANIFEST_DIR = tools/xtask -> repo (project) root is two
        // levels up; the KERNEL source tree lives under <root>/rust
        // (its own Cargo workspace; docs/design/source-tree-alignment.md).
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let root = manifest
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .to_path_buf();
        let kernel = root.join("rust");
        Ctx {
            boot_dir: kernel.join("arch/x86/boot"),
            payload_dir: kernel.join("arch/x86/kernel/kernel-x86-64"),
            stub_dir: kernel.join("arch/x86/boot/compressed"),
            build_dir: root.join("build"),
            dist_dir: root.join("dist"),
        }
    }
}

fn run(cmd: &mut Command, what: &str) -> String {
    eprintln!("[xtask] {what}: {cmd:?}");
    let out = cmd.output();
    match out {
        Ok(o) => {
            if !o.status.success() {
                eprintln!("[xtask] FAILED ({what}), status: {:?}", o.status);
                eprintln!("[xtask] stdout:\n{}", String::from_utf8_lossy(&o.stdout));
                eprintln!("[xtask] stderr:\n{}", String::from_utf8_lossy(&o.stderr));
                std::process::exit(1);
            }
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            let e = String::from_utf8_lossy(&o.stderr).to_string();
            if !e.is_empty() {
                eprint!("[xtask] stderr: {e}");
            }
            s
        }
        Err(err) => {
            eprintln!("[xtask] FAILED to run {what}: {err}");
            std::process::exit(1);
        }
    }
}

fn tool_version(tool: &str) -> String {
    match Command::new(tool).arg("--version").output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .next()
            .unwrap_or("?")
            .to_string(),
        _ => "(unavailable)".to_string(),
    }
}

fn sha256(path: &Path) -> String {
    let out = run(
        Command::new("sha256sum").arg(path),
        &format!("sha256 {}", path.display()),
    );
    out.split_whitespace().next().unwrap_or("?").to_string()
}

fn nm_symbol(elf: &Path, sym: &str) -> Option<u64> {
    let out = run(Command::new("nm").arg(elf), &format!("nm {}", elf.display()));
    for line in out.lines() {
        // standard format: "<addr> <type> <name>" (type may be absent)
        let parts: Vec<&str> = line.split_whitespace().collect();
        let name = match parts.len() {
            0 => continue,
            1 => parts[0],
            2 => parts[1],
            _ => parts[2],
        };
        if name == sym {
            if let Ok(v) = u64::from_str_radix(parts[0], 16) {
                return Some(v);
            }
        }
    }
    None
}

fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn read_u64_le(b: &[u8], off: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(a)
}

/// Build the setup block (assembly + linker script) -> setup.bin
fn build_setup(ctx: &Ctx) -> (PathBuf, u64, u64) {
    let obj = ctx.build_dir.join("setup.o");
    let elf = ctx.build_dir.join("setup.elf");
    let bin = ctx.build_dir.join("setup.bin");

    run(
        Command::new("gcc")
            .arg("-m16")
            .arg("-c")
            .arg(ctx.boot_dir.join("setup.S"))
            .arg("-o")
            .arg(&obj)
            .current_dir(&ctx.boot_dir),
        "assemble setup block (gcc -m16, baseline kbuild pattern)",
    );
    run(
        Command::new("ld")
            .arg("-m")
            .arg("elf_i386")
            .arg("-z")
            .arg("noexecstack")
            .arg("-T")
            .arg(ctx.boot_dir.join("setup.ld"))
            .arg("-o")
            .arg(&elf)
            .arg(&obj),
        "link setup block",
    );
    run(
        Command::new("objcopy")
            .arg("-O")
            .arg("binary")
            .arg(&elf)
            .arg(&bin),
        "objcopy setup block -> raw binary",
    );

    // layout invariants (baseline setup.ld asserts, re-checked here)
    let end = nm_symbol(&elf, "_end").expect("_end symbol missing");
    assert!(end <= 0x8000, "setup too big: _end = 0x{end:x} > 0x8000");
    let hdr_off = nm_symbol(&elf, "hdr").expect("hdr symbol missing");
    assert_eq!(hdr_off, 0x1f1, "hdr must be at 0x1f1, got 0x{hdr_off:x}");
    let setup_size = nm_symbol(&elf, "setup_size").expect("setup_size missing");
    let setup_sects = nm_symbol(&elf, "setup_sects").expect("setup_sects missing");
    assert!(
        (5..=64).contains(&setup_sects),
        "setup_sects {setup_sects} outside [5,64]"
    );
    assert_eq!(setup_size, setup_sects * 512, "setup_size != setup_sects*512");

    let bin_len = fs::metadata(&bin).unwrap().len();
    assert!(
        (bin_len as u64) <= setup_size,
        "setup.bin ({bin_len}) exceeds setup_size ({setup_size})"
    );
    (bin, setup_size, setup_sects)
}

/// True build metadata for the payload banner (M-B.3): compile by/host,
/// toolchain identification (kernel logic = rustc; setup block = gcc/ld,
/// exception E-001), build timestamp in the baseline UTS_VERSION style
/// (`LC_ALL=C date`, init/Makefile:57).
fn build_metadata() -> (String, String, String, String) {
    let compile_by = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());
    let compile_host = match std::env::var("HOSTNAME") {
        Ok(h) if !h.is_empty() => h,
        _ => fs::read_to_string("/etc/hostname")
            .map(|t| t.trim().to_string())
            .unwrap_or_else(|_| "unknown".to_string()),
    };
    let rustc_v = tool_version("rustc");
    let gcc_v = tool_version("gcc");
    let ld_v = tool_version("ld");
    let compiler = format!("{rustc_v}; setup-block: {gcc_v}, {ld_v}");
    let timestamp = match Command::new("date").env("LC_ALL", "C").output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => "unknown".to_string(),
    };
    (compile_by, compile_host, compiler, timestamp)
}

/// Write the generated build-metadata source consumed by main.rs via
/// include!(). rustc dep-info tracks include! targets, so content changes
/// trigger rebuilds; xtask rewrites it on every build.
fn write_build_info_gen(ctx: &Ctx) {
    let (by, host, compiler, ts) = build_metadata();
    let gen = ctx.payload_dir.join("src").join("build_info_gen.rs");
    fs::write(
        &gen,
        format!(
            "// Generated by xtask (write_build_info_gen) — true build metadata \
             for the M-B.3 banner. Do not edit; regenerated every build.\n\
             pub const COMPILE_BY: &str = {:?};\n\
             pub const COMPILE_HOST: &str = {:?};\n\
             pub const COMPILER: &str = {:?};\n\
             pub const BUILD_TIMESTAMP: &str = {:?};\n",
            by, host, compiler, ts
        ),
    )
    .unwrap_or_else(|e| {
        eprintln!("[xtask] cannot write {}: {e}", gen.display());
        std::process::exit(1);
    });
}

/// Build the payload crate -> payload.bin (raw).
/// `base` = PAYLOAD_BASE (link.ld consumes it via --defsym; design
/// x86-compressed-boot.md D3): uncompressed layout = 0x100000 (the
/// M-B.1 canonical address), compressed = 0x1000000 (the LOAD_PHYSICAL_ADDR
/// mirror — the stub decompresses the payload there).
fn build_payload(ctx: &Ctx, base: u64) -> PathBuf {
    write_build_info_gen(ctx);
    let link_ld = ctx.payload_dir.join("link.ld");
    let rustflags = format!(
        "-C relocation-model=static -C panic=abort -C link-arg=-n \
         -C link-arg=-T{} -C link-arg=-z -C link-arg=noexecstack \
         -C link-arg=--defsym -C link-arg=PAYLOAD_BASE={:#x}",
        link_ld.display(),
        base
    );
    let status: ExitStatus = Command::new("cargo")
        .args(["build", "--release", "--target", "x86_64-unknown-none"])
        .current_dir(&ctx.payload_dir)
        .env("RUSTFLAGS", rustflags)
        .status()
        .expect("failed to run cargo");
    if !status.success() {
        eprintln!("[xtask] payload build FAILED");
        std::process::exit(1);
    }
    // The KERNEL Cargo workspace (rust/) puts artifacts in ITS target
    // dir (rust/target/), not the member crate's directory. The payload
    // crate's .cargo/config.toml pins build.target =
    // x86_64-unknown-none; xtask also passes it explicitly (CLI wins).
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|r| r.join("rust"))
        .expect("kernel workspace root");
    let elf = workspace_root.join("target/x86_64-unknown-none/release/ferrinux-x86-64");
    assert!(elf.is_file(), "payload ELF missing: {}", elf.display());
    let bin = ctx.build_dir.join("payload.bin");
    run(
        Command::new("objcopy")
            .arg("-O")
            .arg("binary")
            .arg(&elf)
            .arg(&bin),
        "objcopy payload -> raw binary",
    );

    // ---- ABI layout checks (docs/design/x86-boot-slice.md) ----
    // payload offset 0 = 32-bit entry ("32bit entry is 0 and it is ABI so
    // immutable!" — baseline head_64.S:83-84); offset 0x200 = 64-bit entry
    // (boot.rst:1387-1389). entry32 must not overflow its 0x200 slot (the
    // linker script resets the counter to 0x100200 without complaining).
    let e32 = nm_symbol(&elf, "entry32").expect("entry32 symbol missing");
    let e64 = nm_symbol(&elf, "entry64").expect("entry64 symbol missing");
    assert_eq!(e32, base, "entry32 VMA {e32:#x} != PAYLOAD_BASE {base:#x}");
    assert_eq!(
        e64,
        base + 0x200,
        "entry64 VMA {e64:#x} != {:#x} (payload offset must be 0x200)",
        base + 0x200
    );
    let sects = run(
        Command::new("readelf")
            .arg("-S")
            .arg("--wide")
            .arg(&elf),
        "readelf -S payload",
    );
    let e32_size = sects
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 7 && p[2] == ".entry32" {
                u64::from_str_radix(p[6], 16).ok()
            } else {
                None
            }
        })
        .next()
        .expect(".entry32 section not found in readelf output");
    assert!(
        e32_size <= 0x200,
        ".entry32 size {e32_size:#x} overflows the 0x200 ABI slot"
    );
    eprintln!(
        "[xtask] ABI layout ok: entry32@{e32:#x} (size {e32_size:#x} <= 0x200), entry64@{e64:#x}"
    );
    bin
}

// ===========================================================================
// M-B.6b: compressed-layout image pipeline (design x86-compressed-boot.md)
// ===========================================================================

/// Page-align up (PAGE_ALIGN; x86 PAGE_SIZE = 4096).
fn pagealign_up(x: u64) -> u64 {
    (x + 4095) & !4095
}

/// INIT_SIZE formula — mirror of header.S:496-522 (design D7), inputs
/// stub-image-relative (ZO_ convention: the baseline decompressor links
/// at 0; ours at 0x100000 — differences make the base cancel):
///   extra       = (z_output_len >> 8) + 131072
///   extract     = z_output_len + extra - z_input_len  (when out > in,
///                 else extra)          [header.S:496-501]
///   min_extract = max(pagealign(z_ehead - z_startup32), pagealign(extract))
///                                          [header.S:509-513]
///   ZO_INIT     = z_end - z_startup32 + min_extract   [header.S:515]
///   VO_INIT     = payload.bin size (our flat payload: the VO span ≡ file
///                 size; baseline VO_INIT = VO__end - VO__text, header.S:517)
///   INIT_SIZE   = max(ZO_INIT, VO_INIT)               [header.S:518-522]
fn init_size_compressed(
    z_end: u64,
    z_startup32: u64,
    z_ehead: u64,
    z_input_len: u64,
    z_output_len: u64,
) -> u64 {
    let extra = (z_output_len >> 8) + 131072;
    let extract = if z_output_len > z_input_len {
        z_output_len + extra - z_input_len
    } else {
        extra
    };
    let head_span = z_ehead - z_startup32;
    let min_extract = std::cmp::max(pagealign_up(head_span), pagealign_up(extract));
    let zo_init = (z_end - z_startup32) + min_extract;
    let vo_init = z_output_len;
    std::cmp::max(zo_init, vo_init)
}

/// Compress payload.bin with the baseline's EXACT invocation:
/// `gzip -n -f -9` (scripts/Makefile.lib:339-340 KGZIP; -n = no name/
/// timestamp → reproducible bytes). The trailer is gzip's own CRC32+
/// ISIZE (Makefile.lib:345-347 "as gzip does"); mkpiggy-style olen =
/// the trailing u32 LE. Host build tooling (AGENTS-permitted class,
/// design D10) — the blob never enters the kernel as C.
fn gzip_payload(ctx: &Ctx, payload_bin: &Path) -> PathBuf {
    let gz = ctx.build_dir.join("payload.bin.gz");
    let out = Command::new("gzip")
        .args(["-n", "-f", "-9", "-c"])
        .arg(payload_bin)
        .output()
        .expect("failed to run gzip");
    if !out.status.success() {
        eprintln!(
            "[xtask] gzip FAILED: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::process::exit(1);
    }
    fs::write(&gz, &out.stdout).unwrap();
    gz
}

/// Generate the stub crate's piggy source (mkpiggy.c:52-67 mirror,
/// design D9): absolute length constants + the blob via .incbin in
/// .rodata..compressed with input_data/input_data_end symbols. The
/// incbin path is absolute (xtask knows it); gitignored, regenerated
/// every build (build_info_gen.rs pattern).
fn write_piggy_gen(ctx: &Ctx, gz: &Path, gz_len: usize, payload_len: usize) {
    let gen = ctx.stub_dir.join("src").join("piggy_gen.rs");
    let content = format!(
        "// Generated by xtask (write_piggy_gen) — mkpiggy mirror (mkpiggy.c:52-67).\n\
         // Do not edit; regenerated every build.\n\
         // PIGGY_INPUT_LEN = gz FILE size: mkpiggy's ilen is ftell AFTER the\n\
         // trailer fread (the read advances the position) — verified against the\n\
         // reference nm: z_input_len = 0xEAEC6E = 15,395,950 = file size.\n\
         // PIGGY_OUTPUT_LEN = the trailing u32 ISIZE = payload.bin size.\n\
         pub const PIGGY_INPUT_LEN: usize = {gz_len};\n\
         pub const PIGGY_OUTPUT_LEN: usize = {payload_len};\n\
         core::arch::global_asm!(r#\"\n\
         \x20   .att_syntax\n\
         \x20   .section .rodata..compressed, \"a\", @progbits\n\
         \x20   .globl input_data\n\
         input_data:\n\
         \x20   .incbin \"{gz}\"\n\
         input_data_end:\n\
         \"#);\n",
        gz_len = gz_len,
        payload_len = payload_len,
        gz = gz.display(),
    );
    fs::write(&gen, content).unwrap_or_else(|e| {
        eprintln!("[xtask] cannot write {}: {e}", gen.display());
        std::process::exit(1);
    });
}

/// Stub build results: the raw image + the symbols xtask consumes
/// (blob offset, INIT_SIZE formula inputs). The ABI anchors
/// (entry32/entry64) are asserted inside build_stub and reported on
/// stderr; they need no struct fields.
struct StubInfo {
    stub_bin: PathBuf,
    input_data: u64,
    decomp_ehead: u64,
    decomp_image_end: u64,
    decomp_startup_32: u64,
}

/// Build the decompressor-boot stub crate -> build/stub.bin (raw) and
/// collect its symbols. The stub is a STANDALONE crate (workspace
/// exclude): artifacts land in ITS OWN target dir, not target/.
fn build_stub(ctx: &Ctx) -> StubInfo {
    let link_ld = ctx.stub_dir.join("link.ld");
    let rustflags = format!(
        "-C relocation-model=static -C panic=abort -C link-arg=-n \
         -C link-arg=-T{} -C link-arg=-z -C link-arg=noexecstack",
        link_ld.display()
    );
    let status = Command::new("cargo")
        .args(["build", "--release", "--target", "x86_64-unknown-none"])
        .current_dir(&ctx.stub_dir)
        .env("RUSTFLAGS", rustflags)
        .status()
        .expect("failed to run cargo");
    if !status.success() {
        eprintln!("[xtask] stub build FAILED");
        std::process::exit(1);
    }
    let elf = ctx
        .stub_dir
        .join("target/x86_64-unknown-none/release/decompress-boot");
    assert!(elf.is_file(), "stub ELF missing: {}", elf.display());
    let bin = ctx.build_dir.join("stub.bin");
    run(
        Command::new("objcopy")
            .arg("-O")
            .arg("binary")
            .arg(&elf)
            .arg(&bin),
        "objcopy stub -> raw binary",
    );

    // ABI layout checks (mirror build_payload's: stub offset 0 = 32-bit
    // entry, offset 0x200 = 64-bit entry — the baseline DECOMPRESSOR has
    // the same ABI, head_64.S:83-84/:283-284).
    let e32 = nm_symbol(&elf, "entry32").expect("stub entry32 symbol missing");
    let e64 = nm_symbol(&elf, "entry64").expect("stub entry64 symbol missing");
    assert_eq!(e32, 0x100000, "stub entry32 VMA {e32:#x} != 0x100000");
    assert_eq!(
        e64, 0x100200,
        "stub entry64 VMA {e64:#x} != 0x100200 (stub offset must be 0x200)"
    );
    let input_data =
        nm_symbol(&elf, "input_data").expect("stub input_data symbol missing");
    let decomp_ehead =
        nm_symbol(&elf, "decomp_ehead").expect("stub decomp_ehead symbol missing");
    let decomp_image_end = nm_symbol(&elf, "decomp_image_end")
        .expect("stub decomp_image_end symbol missing");
    let decomp_startup_32 = nm_symbol(&elf, "decomp_startup_32")
        .expect("stub decomp_startup_32 symbol missing");
    // .entry32 must fit its 0x200 ABI slot (same check as the payload;
    // parse duplicated from build_payload intentionally — that code is
    // M-B.1-proven and stays untouched).
    let sects = run(
        Command::new("readelf").arg("-S").arg("--wide").arg(&elf),
        "readelf -S stub",
    );
    let e32_size = sects
        .lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 7 && p[2] == ".entry32" {
                u64::from_str_radix(p[6], 16).ok()
            } else {
                None
            }
        })
        .next()
        .expect(".entry32 section not found in stub readelf output");
    assert!(
        e32_size <= 0x200,
        "stub .entry32 size {e32_size:#x} overflows the 0x200 ABI slot"
    );
    eprintln!(
        "[xtask] stub ABI ok: entry32@{e32:#x} (size {e32_size:#x} <= 0x200), \
         entry64@{e64:#x}, input_data@{input_data:#x}"
    );
    StubInfo {
        stub_bin: bin,
        input_data,
        decomp_ehead,
        decomp_image_end,
        decomp_startup_32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_size_reference_arithmetic() {
        // The REFERENCE build's exact values (design §1.3, arithmetic
        // verified against the built bzImage header): ZO__end=0xf02000,
        // ZO_startup_32=0, ZO__ehead=0x2c4, z_input_len=15,395,950 (the
        // FULL gz file size — mkpiggy ftell-after-fread), z_output_len=
        // 45,580,128 (bin 44,740,128 + relocs 840,000). Expected INIT_SIZE
        // = 46,231,552 = the built header field @0x260.
        assert_eq!(
            init_size_compressed(0xf02000, 0, 0x2c4, 15_395_950, 45_580_128),
            46_231_552
        );
    }

    #[test]
    fn init_size_vo_wins_when_blob_incompressible() {
        // Synthetic: output == input (incompressible) -> extract = extra
        // (small) -> ZO_INIT tiny -> VO_INIT (= payload size) wins.
        // extra = (50_000_000 >> 8) + 131072 = 195312 + 131072 = 326384;
        // min_extract = pagealign(max(0x100, 326384)) = 327680;
        // ZO = 0x10000 + 327680 = 65536 + 327680 = 393216 < 50_000_000.
        assert_eq!(
            init_size_compressed(0x10000, 0, 0x100, 50_000_000, 50_000_000),
            50_000_000
        );
    }

    #[test]
    fn init_size_small_case_hand_computed() {
        // Hand-computed: z_end=0x1000, startup32=0, ehead=0x200, in=1000,
        // out=500. extra = (500>>8)+131072 = 1+131072 = 131073; out < in
        // -> extract = extra = 131073; head_span = 512 -> pagealign 4096;
        // pagealign(131073) = 33*4096 = 135168; min_extract = 135168;
        // ZO = 4096 + 135168 = 139264; VO = 500 -> max = 139264.
        assert_eq!(init_size_compressed(0x1000, 0, 0x200, 1000, 500), 139_264);
    }

    #[test]
    fn pagealign_matches_kernel_semantics() {
        assert_eq!(pagealign_up(0), 0);
        assert_eq!(pagealign_up(1), 4096);
        assert_eq!(pagealign_up(4096), 4096);
        assert_eq!(pagealign_up(4097), 8192);
    }
}

fn pad4k(v: &[u8]) -> Vec<u8> {
    let mut out = v.to_vec();
    let rem = out.len() % 4096;
    if rem != 0 {
        out.resize(out.len() + (4096 - rem), 0);
    }
    out
}

/// Verify image header fields against the documented contract. Returns the
/// field dump (for records). Exits on violation.
fn verify_image(img: &[u8], expect_payload_len: usize) -> String {
    let fail = |msg: String| -> ! {
        eprintln!("[xtask] VERIFY FAILED: {msg}");
        std::process::exit(1);
    };
    if img.len() < 0x1000 {
        fail(format!("image too small: {}", img.len()));
    }
    if img[0x1fe] != 0x55 || img[0x1ff] != 0xaa {
        fail("boot_flag 0xAA55 missing at 0x1fe".into());
    }
    if &img[0x202..0x206] != b"HdrS" {
        fail("HdrS magic missing at 0x202".into());
    }
    let protocol = read_u16_le(img, 0x206);
    if protocol != 0x020f {
        fail(format!("protocol 0x{protocol:04x} != 0x020f"));
    }
    if img[0x1ef] != 0xff || img[0x1f0] != 0xff {
        fail("sentinel 0xffff missing at 0x1ef".into());
    }
    let setup_sects_field = img[0x1f1] as u64;
    let total_sects = if setup_sects_field == 0 { 4 } else { setup_sects_field + 1 };
    let payload_off = (total_sects * 512) as usize;
    if payload_off > img.len() {
        fail(format!("payload offset {payload_off} beyond image {}", img.len()));
    }
    if !(5..=64).contains(&total_sects) {
        fail(format!("total setup sectors {total_sects} outside [5,64]"));
    }
    let payload_len = img.len() - payload_off;
    if payload_len != expect_payload_len {
        fail(format!(
            "payload length {payload_len} != expected {expect_payload_len}"
        ));
    }
    let syssize = read_u32_le(img, 0x1f4) as u64;
    if syssize * 16 < payload_len as u64 {
        fail(format!(
            "syssize ({syssize} paras = {} bytes) < payload ({payload_len})",
            syssize * 16
        ));
    }
    let init_size = read_u32_le(img, 0x260) as u64;
    if init_size < payload_len as u64 {
        fail(format!("init_size ({init_size}) < payload ({payload_len})"));
    }

    let mut dump = String::new();
    dump.push_str(&format!("protocol:            0x{protocol:04x}\n"));
    dump.push_str(&format!(
        "setup_sects field:   {setup_sects_field} (total {total_sects} sectors)\n"
    ));
    dump.push_str(&format!("payload offset:      0x{payload_off:x}\n"));
    dump.push_str(&format!("payload length:      {payload_len}\n"));
    dump.push_str(&format!("syssize:             {syssize} paras ({} bytes)\n", syssize * 16));
    dump.push_str(&format!("init_size:           {init_size}\n"));
    dump.push_str(&format!(
        "code32_start:        0x{:x}\n",
        read_u32_le(img, 0x214)
    ));
    dump.push_str(&format!(
        "kernel_alignment:    0x{:x}\n",
        read_u32_le(img, 0x230)
    ));
    dump.push_str(&format!(
        "relocatable_kernel:  {}\n",
        img[0x234]
    ));
    dump.push_str(&format!("min_alignment:       {}\n", img[0x235]));
    dump.push_str(&format!(
        "xloadflags:          0x{:04x}\n",
        read_u16_le(img, 0x236)
    ));
    dump.push_str(&format!("cmdline_size:        {}\n", read_u32_le(img, 0x238)));
    dump.push_str(&format!(
        "pref_address:        0x{:x}\n",
        read_u64_le(img, 0x258)
    ));
    dump.push_str(&format!(
        "vid_mode:            0x{:04x}\n",
        read_u16_le(img, 0x1fa)
    ));
    dump.push_str(&format!(
        "loadflags:           0x{:02x}\n",
        img[0x211]
    ));
    dump.push_str(&format!(
        "type_of_loader:      0x{:02x}\n",
        img[0x210]
    ));
    dump
}

fn cmd_build(ctx: &Ctx, record_name: &str, milestone: &str, layout: &str) {
    fs::create_dir_all(&ctx.build_dir).unwrap();
    fs::create_dir_all(&ctx.dist_dir).unwrap();

    let (setup_bin, setup_size, setup_sects) = build_setup(ctx);
    let setup_raw = fs::read(&setup_bin).unwrap();
    let setup_padded = pad4k(&setup_raw);
    assert_eq!(
        setup_padded.len() as u64,
        setup_size,
        "padded setup length != linker setup_size"
    );
    let setup_padded_len = setup_padded.len();

    // Per-layout payload image + header facts (design x86-compressed-boot.md;
    // uncompressed = the M-B.1..M-B.5 flow verbatim).
    let payload_image: Vec<u8>;
    let payload_region_len: usize;
    let syssize: u64;
    let init_size: u64;
    let extra_patches: Vec<(usize, Vec<u8>)>;
    let layout_record: String;
    let payload_bin_sha: String;
    let payload_len: usize;
    // Round-trip facts (compressed only): (payload.bin, blob offset in the
    // assembled image, gz length).
    let mut rt: Option<(Vec<u8>, usize, usize)> = None;

    match layout {
        "uncompressed" => {
            let payload_bin = build_payload(ctx, 0x100000);
            let payload = fs::read(&payload_bin).unwrap();
            syssize = ((payload.len() as u64) + 15) / 16; // paras, conservative
            init_size = payload.len() as u64 + 0x1000; // payload + 4K margin
            payload_image = payload;
            payload_region_len = payload_image.len();
            extra_patches = Vec::new();
            layout_record = String::new();
            payload_bin_sha = sha256(&payload_bin);
            payload_len = payload_image.len();
        }
        "compressed" => {
            // D2/D3: the payload links at PAYLOAD_BASE = 0x1000000 (the
            // LOAD_PHYSICAL_ADDR mirror); the stub decompresses there.
            let payload_bin = build_payload(ctx, 0x1000000);
            let payload = fs::read(&payload_bin).unwrap();
            // D10: gzip -n -f -9 (the baseline KGZIP invocation).
            let gz = gzip_payload(ctx, &payload_bin);
            let gz_len = fs::metadata(&gz).unwrap().len() as usize;
            // D9: piggy source generation (mkpiggy mirror).
            write_piggy_gen(ctx, &gz, gz_len, payload.len());
            // Stub build + symbol collection.
            let stub = build_stub(ctx);
            let stub_raw = fs::read(&stub.stub_bin).unwrap();
            // D7: INIT_SIZE formula (header.S:496-522 mirror).
            let base = 0x100000u64; // stub link base (stub link.ld)
            init_size = init_size_compressed(
                stub.decomp_image_end - base,
                stub.decomp_startup_32 - base,
                stub.decomp_ehead - base,
                gz_len as u64,
                payload.len() as u64,
            );
            syssize = ((stub_raw.len() as u64) + 15) / 16;
            // D8: payload_offset/length = the blob's offset from the
            // beginning of the protected-mode code (boot.rst:773-789;
            // baseline semantics: ZO_input_data / gz file size) +
            // pref_address = PAYLOAD_BASE (the baseline's LOAD_PHYSICAL_ADDR
            // shape; resolves the setup.S:58-60 tracked deviation for this
            // layout).
            let payload_offset = stub.input_data - base;
            extra_patches = vec![
                (0x248, (payload_offset as u32).to_le_bytes().to_vec()),
                (0x24c, (gz_len as u32).to_le_bytes().to_vec()),
                (0x258, (0x1000000u64).to_le_bytes().to_vec()),
            ];
            payload_image = stub_raw;
            payload_region_len = payload_image.len();
            payload_bin_sha = sha256(&payload_bin);
            payload_len = payload.len();
            rt = Some((payload, setup_padded_len + payload_offset as usize, gz_len));
            layout_record = format!(
                concat!(
                    "  \"stub_size\": {},\n",
                    "  \"stub_sha256\": \"{}\",\n",
                    "  \"gz_size\": {},\n",
                    "  \"gz_sha256\": \"{}\",\n",
                    "  \"payload_offset_field\": {},\n",
                    "  \"payload_length_field\": {},\n",
                    "  \"init_size\": {},\n",
                    "  \"init_size_formula\": {{ \"z_end\": {}, \"z_startup32\": {}, \
                     \"z_ehead\": {}, \"z_input_len\": {}, \"z_output_len\": {} }},\n",
                ),
                payload_image.len(),
                sha256(&stub.stub_bin),
                gz_len,
                sha256(&gz),
                payload_offset,
                gz_len,
                init_size,
                stub.decomp_image_end - base,
                stub.decomp_startup_32 - base,
                stub.decomp_ehead - base,
                gz_len,
                payload_len,
            );
        }
        other => {
            eprintln!("unknown --layout: {other} (compressed|uncompressed)");
            std::process::exit(1);
        }
    }

    // header field patching (two-pass: sizes known only after payload build)
    let mut image = setup_padded;
    image[0x1f4..0x1f8].copy_from_slice(&(syssize as u32).to_le_bytes());
    image[0x260..0x264].copy_from_slice(&(init_size as u32).to_le_bytes());
    for (off, bytes) in &extra_patches {
        image[*off..*off + bytes.len()].copy_from_slice(bytes);
    }
    image.extend_from_slice(&payload_image);

    // Compressed-layout field checks (all facts known here; verify_image
    // stays layout-generic).
    if layout == "compressed" {
        let po = read_u32_le(&image, 0x248) as usize;
        let pl = read_u32_le(&image, 0x24c) as usize;
        assert!(
            po + pl <= payload_region_len,
            "payload_offset+length ({po}+{pl}) beyond stub image ({payload_region_len})"
        );
        assert_eq!(
            &image[setup_padded_len + po..setup_padded_len + po + 2],
            &[0x1f, 0x8b],
            "blob gzip magic missing at the payload_offset field"
        );
        assert_eq!(
            read_u32_le(&image, 0x260) as u64,
            init_size,
            "init_size field != formula result"
        );
        assert_eq!(
            read_u64_le(&image, 0x258),
            0x1000000,
            "pref_address != PAYLOAD_BASE"
        );
    }

    let out = ctx.dist_dir.join("ferrinux-mb1-x86_64.bin");
    fs::write(&out, &image).unwrap();

    // Image-level round-trip (design §3 M-B.6b test 1): extract the blob
    // from the ASSEMBLED image at the header's payload_offset, gunzip,
    // compare byte-exact vs payload.bin — catches incbin/offset/length
    // bugs at build time (the stub's runtime guards are unreachable
    // superset checks).
    if let Some((payload, blob_off, gz_len)) = &rt {
        let blob = &image[*blob_off..*blob_off + *gz_len];
        let mut rt_out = vec![0u8; payload.len()];
        let n = decompress_gz::gunzip_to(blob, &mut rt_out)
            .expect("image round-trip: gunzip failed");
        assert_eq!(n, payload.len(), "image round-trip: length mismatch");
        assert!(
            rt_out == *payload,
            "image round-trip: payload bytes differ"
        );
        eprintln!(
            "[xtask] image round-trip: blob@image+{blob_off:#x} ({gz_len} B) \
             -> {} B byte-exact vs payload.bin",
            payload.len()
        );
    }

    let dump = verify_image(&image, payload_region_len);

    // build record
    let gcc_v = tool_version("gcc");
    let rustc_v = tool_version("rustc");
    let cargo_v = tool_version("cargo");
    let record = format!(
        concat!(
            "{{\n",
            "  \"milestone\": \"{}\",\n",
            "  \"layout\": \"{}\",\n",
            "  \"image\": \"{}\",\n",
            "  \"image_sha256\": \"{}\",\n",
            "  \"setup_bin_sha256\": \"{}\",\n",
            "  \"payload_bin_sha256\": \"{}\",\n",
            "  \"sizes\": {{ \"setup_raw\": {}, \"setup_padded\": {}, \"payload\": {}, \"image\": {} }},\n",
            "  \"setup_size_linker\": {},\n",
            "  \"setup_sects\": {},\n",
            "{}",
            "  \"tools\": {{ \"gcc\": \"{}\", \"rustc\": \"{}\", \"cargo\": \"{}\" }},\n",
            "  \"header_fields\": [\n{}",
            "  ],\n",
            "  \"baseline\": \"linux-stable-v7.3.9@d88db0afbbce\",\n",
            "  \"design\": \"docs/design/x86-boot-slice.md + docs/design/x86-compressed-boot.md\"\n",
            "}}\n"
        ),
        milestone,
        layout,
        out.display(),
        sha256(&out),
        sha256(&setup_bin),
        payload_bin_sha,
        setup_raw.len(),
        setup_padded_len,
        payload_len,
        image.len(),
        setup_size,
        setup_sects,
        layout_record,
        gcc_v,
        rustc_v,
        cargo_v,
        dump.lines()
            .map(|l| format!("    \"{}\"", l.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",\n"),
    );
    let rec_path = ctx.dist_dir.join(record_name);
    fs::write(&rec_path, record).unwrap();

    eprintln!("[xtask] image: {}", out.display());
    eprintln!("[xtask] record: {}", rec_path.display());
    println!("{dump}");
    println!("image sha256: {}", sha256(&out));
}

fn cmd_verify(ctx: &Ctx, img_path: &str) {
    let img = fs::read(img_path).unwrap_or_else(|e| {
        eprintln!("[xtask] cannot read {img_path}: {e}");
        std::process::exit(1);
    });
    // standalone verification cannot know the expected payload length;
    // pass the on-image value (payload region = image end - payload_off).
    let setup_sects_field = img.get(0x1f1).copied().unwrap_or(0) as u64;
    let total_sects = if setup_sects_field == 0 { 4 } else { setup_sects_field + 1 };
    let payload_off = (total_sects * 512) as usize;
    let payload_len = img.len().saturating_sub(payload_off);
    let dump = verify_image(&img, payload_len);
    println!("{dump}");
    let _ = ctx;
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ctx = Ctx::new();
    match args.first().map(|s| s.as_str()) {
        Some("build") => {
            let mut record_name = String::from("build-record.json");
            let mut milestone = String::from("unlabeled");
            // M-B.6 design D12: the milestone default layout is compressed
            // (the stub+piggy image); uncompressed stays buildable for the
            // regression differential.
            let mut layout = String::from("compressed");
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--record" => match it.next() {
                        Some(v) => record_name = v.clone(),
                        None => {
                            eprintln!("usage: --record needs a file name");
                            std::process::exit(1);
                        }
                    },
                    "--milestone" => match it.next() {
                        Some(v) => milestone = v.clone(),
                        None => {
                            eprintln!("usage: --milestone needs a label");
                            std::process::exit(1);
                        }
                    },
                    "--layout" => match it.next() {
                        Some(v) if v == "compressed" || v == "uncompressed" => {
                            layout = v.clone();
                        }
                        Some(v) => {
                            eprintln!("unknown layout: {v} (compressed|uncompressed)");
                            std::process::exit(1);
                        }
                        None => {
                            eprintln!("usage: --layout needs compressed|uncompressed");
                            std::process::exit(1);
                        }
                    },
                    other => {
                        eprintln!("unknown build arg: {other}");
                        std::process::exit(1);
                    }
                }
            }
            cmd_build(&ctx, &record_name, &milestone, &layout);
        }
        Some("verify") => {
            if args.len() < 2 {
                eprintln!("usage: cargo xtask verify <image>");
                std::process::exit(1);
            }
            cmd_verify(&ctx, &args[1]);
        }
        _ => {
            eprintln!("usage: cargo xtask build [--record NAME] [--milestone LABEL] [--layout compressed|uncompressed] | verify <image>");
            std::process::exit(1);
        }
    }
}