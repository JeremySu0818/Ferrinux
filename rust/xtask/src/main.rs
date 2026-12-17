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
//   cargo xtask build [--record NAME] [--milestone LABEL]
//       Full build -> rust/dist/ferrinux-mb1-x86_64.bin + JSON build record.
//       --record:   record file name inside rust/dist/ (default
//                   build-record.json; milestone captures pass e.g.
//                   build-record-mb2.json so earlier records stay frozen).
//       --milestone: milestone label stored in the JSON (default
//                   "unlabeled"; pass the milestone when curating evidence).
//   cargo xtask verify <img>   verify an existing image's header fields

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

struct Ctx {
    boot_dir: PathBuf,  // rust/boot-x86_64
    payload_dir: PathBuf, // rust/kernel-x86-64
    build_dir: PathBuf,   // rust/build (intermediates)
    dist_dir: PathBuf,    // rust/dist (outputs + records)
}

impl Ctx {
    fn new() -> Self {
        // CARGO_MANIFEST_DIR = rust/xtask
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let workspace = manifest.parent().unwrap().to_path_buf();
        Ctx {
            boot_dir: workspace.join("boot-x86_64"),
            payload_dir: workspace.join("kernel-x86-64"),
            build_dir: workspace.join("build"),
            dist_dir: workspace.join("dist"),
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

/// Build the payload crate -> payload.bin (raw)
fn build_payload(ctx: &Ctx) -> PathBuf {
    write_build_info_gen(ctx);
    let link_ld = ctx.payload_dir.join("link.ld");
    let rustflags = format!(
        "-C relocation-model=static -C panic=abort -C link-arg=-n \
         -C link-arg=-T{} -C link-arg=-z -C link-arg=noexecstack",
        link_ld.display()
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
    // Cargo workspace: artifacts land in the WORKSPACE root target dir
    // (rust/target/), not the member crate's directory. The payload crate's
    // .cargo/config.toml pins build.target = x86_64-unknown-none; xtask also
    // passes it explicitly (CLI wins; consistent value either way).
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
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
    assert_eq!(e32, 0x100000, "entry32 VMA {e32:#x} != 0x100000");
    assert_eq!(
        e64, 0x100200,
        "entry64 VMA {e64:#x} != 0x100200 (payload offset must be 0x200)"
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
    eprintln!("[xtask] ABI layout ok: entry32@0x100000 (size {e32_size:#x} <= 0x200), entry64@0x100200");
    bin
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

fn cmd_build(ctx: &Ctx, record_name: &str, milestone: &str) {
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

    let payload_bin = build_payload(ctx);
    let payload = fs::read(&payload_bin).unwrap();

    // header field patching (two-pass: sizes known only after payload build)
    let setup_padded_len = setup_padded.len();
    let mut image = setup_padded;
    let syssize = ((payload.len() as u64) + 15) / 16; // paras, conservative
    let init_size = payload.len() as u64 + 0x1000; // payload + 4K margin
    image[0x1f4..0x1f8].copy_from_slice(&(syssize as u32).to_le_bytes());
    image[0x260..0x264].copy_from_slice(&(init_size as u32).to_le_bytes());
    image.extend_from_slice(&payload);

    let out = ctx.dist_dir.join("ferrinux-mb1-x86_64.bin");
    fs::write(&out, &image).unwrap();

    let dump = verify_image(&image, payload.len());

    // build record
    let gcc_v = tool_version("gcc");
    let rustc_v = tool_version("rustc");
    let cargo_v = tool_version("cargo");
    let record = format!(
        concat!(
            "{{\n",
            "  \"milestone\": \"{}\",\n",
            "  \"image\": \"{}\",\n",
            "  \"image_sha256\": \"{}\",\n",
            "  \"setup_bin_sha256\": \"{}\",\n",
            "  \"payload_bin_sha256\": \"{}\",\n",
            "  \"sizes\": {{ \"setup_raw\": {}, \"setup_padded\": {}, \"payload\": {}, \"image\": {} }},\n",
            "  \"setup_size_linker\": {},\n",
            "  \"setup_sects\": {},\n",
            "  \"tools\": {{ \"gcc\": \"{}\", \"rustc\": \"{}\", \"cargo\": \"{}\" }},\n",
            "  \"header_fields\": {{\n{}",
            "  }},\n",
            "  \"baseline\": \"linux-stable-v7.3.9@d88db0afbbce\",\n",
            "  \"design\": \"docs/design/x86-boot-slice.md\"\n",
            "}}\n"
        ),
        milestone,
        out.display(),
        sha256(&out),
        sha256(&setup_bin),
        sha256(&payload_bin),
        setup_raw.len(),
        setup_padded_len,
        payload.len(),
        image.len(),
        setup_size,
        setup_sects,
        gcc_v,
        rustc_v,
        cargo_v,
        dump.lines()
            .map(|l| format!("    \"{}\",\n", l.replace('"', "\\\"")))
            .collect::<String>(),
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
                    other => {
                        eprintln!("unknown build arg: {other}");
                        std::process::exit(1);
                    }
                }
            }
            cmd_build(&ctx, &record_name, &milestone);
        }
        Some("verify") => {
            if args.len() < 2 {
                eprintln!("usage: cargo xtask verify <image>");
                std::process::exit(1);
            }
            cmd_verify(&ctx, &args[1]);
        }
        _ => {
            eprintln!("usage: cargo xtask build [--record NAME] [--milestone LABEL] | verify <image>");
            std::process::exit(1);
        }
    }
}