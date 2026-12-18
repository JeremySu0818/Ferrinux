// SPDX-License-Identifier: GPL-2.0-only
// decompress-gz test suite (host harness; the lib itself is no_std —
// bare-target compile checked separately via
// `cargo build -p decompress-gz --target x86_64-unknown-none`).
//
// Fixtures: tests/common/mod.rs — generated 2026-12-17 by host tooling
// (recipe recorded in that file; every embedded stream was cross-verified
// against zlib at generation time).
//
// The baseline differential test (`baseline_payload_differential`) is
// environment-gated: it locates the pinned reference build (env
// FERRINUX_REF_BUILD, else auto-detect under /home/jeremy/ferrinux-ref/
// builds/defconfig-*/), decompresses the BASELINE'S OWN gzip payload with
// THIS crate, and compares byte-for-byte against the reference
// vmlinux.bin. When the reference tree is absent the test reports SKIP
// explicitly — never a silent pass.

#[path = "common/mod.rs"]
mod fixtures;

use decompress_gz::{crc32, gunzip_to, inflate_to, GzError, InflateError};
use std::path::{Path, PathBuf};
use std::time::Instant;

// ---------------------------------------------------------------------------
// crc32 utility (known vectors)
// ---------------------------------------------------------------------------

#[test]
fn crc32_known_vectors() {
    assert_eq!(crc32(b""), 0x0000_0000);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    // the trailer cross-check in baseline_payload_differential relies on
    // this utility: sanity on fixture content
    assert_ne!(crc32(fixtures::DYNAMIC_CONTENT), 0);
}

// ---------------------------------------------------------------------------
// gzip container happy paths
// ---------------------------------------------------------------------------

fn gunzip_fixture(src: &[u8]) -> Vec<u8> {
    // generous output bound: fixtures decompress to <= 64 KiB
    let mut dst = vec![0u8; 65536];
    let n = gunzip_to(src, &mut dst).expect("gunzip failed");
    dst.truncate(n);
    dst
}

#[test]
fn gunzip_stored_blocks() {
    assert_eq!(gunzip_fixture(fixtures::GZ_STORED), fixtures::STORED_CONTENT);
}

#[test]
fn gunzip_dynamic_huffman() {
    assert_eq!(gunzip_fixture(fixtures::GZ_DYNAMIC), fixtures::DYNAMIC_CONTENT);
}

#[test]
fn gunzip_header_variants() {
    // FNAME (FLG bit 3) — the field the baseline boot path also skips
    assert_eq!(gunzip_fixture(fixtures::GZ_FNAME), b"fname-field-fixture");
    // FEXTRA / FCOMMENT / HCRC — RFC 1952 fields the baseline boot path
    // does NOT skip (recorded superset divergence); this crate parses them
    assert_eq!(gunzip_fixture(fixtures::GZ_FEXTRA), b"header-variant-body");
    assert_eq!(gunzip_fixture(fixtures::GZ_FCOMMENT), b"header-variant-body");
    assert_eq!(gunzip_fixture(fixtures::GZ_HCRC), b"header-variant-body");
}

#[test]
fn gunzip_tolerates_trailing_data() {
    // API contract: src may hold trailing data after the DEFLATE stream
    // (the baseline's *pos = stream_end + 8 semantics exist for the same
    // reason — payload areas carry more than one stream's worth of bytes)
    let mut src = fixtures::GZ_DYNAMIC.to_vec();
    src.extend_from_slice(b"TRAILING-JUNK-NOT-CONSUMED");
    assert_eq!(gunzip_fixture(&src), fixtures::DYNAMIC_CONTENT);
}

// ---------------------------------------------------------------------------
// raw DEFLATE (inflate_to directly)
// ---------------------------------------------------------------------------

#[test]
fn inflate_stored() {
    let mut dst = vec![0u8; 65536];
    let n = inflate_to(fixtures::RAW_STORED, &mut dst).expect("inflate failed");
    assert_eq!(&dst[..n], &fixtures::STORED_CONTENT[..]);
}

#[test]
fn inflate_dynamic() {
    let mut dst = vec![0u8; 65536];
    let n = inflate_to(fixtures::RAW_DYNAMIC, &mut dst).expect("inflate failed");
    assert_eq!(&dst[..n], &fixtures::DYNAMIC_CONTENT[..]);
}

#[test]
fn inflate_fixed_huffman() {
    let mut dst = vec![0u8; 16];
    let n = inflate_to(fixtures::RAW_FIXED, &mut dst).expect("inflate failed");
    assert_eq!(&dst[..n], b"Hi!");
}

// ---------------------------------------------------------------------------
// error classes (baseline-mirrored: see GzError::baseline_string)
// ---------------------------------------------------------------------------

#[test]
fn error_not_a_gzip_file() {
    // empty / short input
    assert_eq!(gunzip_to(&[], &mut [0u8; 16]), Err(GzError::NotAGzipFile));
    assert_eq!(gunzip_to(&[0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0], &mut [0u8; 16]),
               Err(GzError::NotAGzipFile)); // 8 bytes < 10
    // wrong magic / CM
    assert_eq!(gunzip_to(&[0x00; 32], &mut [0u8; 16]), Err(GzError::NotAGzipFile));
    let mut wrong_cm = fixtures::GZ_DYNAMIC.to_vec();
    wrong_cm[2] = 9; // CM != 8
    assert_eq!(gunzip_to(&wrong_cm, &mut [0u8; 16]), Err(GzError::NotAGzipFile));
}

#[test]
fn error_header_truncated() {
    // FNAME without terminating NUL: cut GZ_FNAME inside the filename
    // (layout: 10-byte header + "ferrinux-test\0" = 14 bytes; cut at
    // offset 14 leaves 4 name bytes and no terminator)
    let cut = &fixtures::GZ_FNAME[..14];
    assert_eq!(cut[3] & 0x08, 0x08, "fixture sanity: FNAME set");
    assert_eq!(gunzip_to(cut, &mut [0u8; 16]), Err(GzError::HeaderError));
    // FEXTRA with truncated subfield data
    let cut2 = &fixtures::GZ_FEXTRA[..fixtures::GZ_FEXTRA.len() - 30];
    if cut2.len() > 12 && (cut2[3] & 0x04) != 0 {
        // XLEN says 4 but fewer bytes remain -> HeaderError (or inflate
        // error if the cut lands past the field; accept the documented
        // header-class failure)
        let r = gunzip_to(cut2, &mut [0u8; 16]);
        assert!(r.is_err(), "truncated FEXTRA must error");
    }
}

#[test]
fn error_truncated_stream() {
    let r = gunzip_to(fixtures::GZ_TRUNCATED, &mut [0u8; 65536]);
    assert!(matches!(r, Err(GzError::Inflate(_))), "truncated stream: got {:?}", r);
    // baseline class mapping: input exhaustion surfaces as a read-class error
    if let Err(GzError::Inflate(InflateError::InputExhausted)) = r {
        // expected for half-truncation
    }
}

#[test]
fn error_corrupt_stream_never_panics() {
    // a flipped byte anywhere must produce an error or different output —
    // never a panic, never silent success with the original content
    let mut dst = vec![0u8; 65536];
    let r = gunzip_to(fixtures::GZ_CORRUPT, &mut dst);
    match r {
        Err(_) => {}
        Ok(n) => assert_ne!(&dst[..n], &fixtures::DYNAMIC_CONTENT[..],
            "corrupt stream decompressed to the original content?!"),
    }
}

#[test]
fn error_dst_exhausted() {
    let mut small = [0u8; 100];
    let r = gunzip_to(fixtures::GZ_DYNAMIC, &mut small);
    assert!(matches!(r, Err(GzError::Inflate(InflateError::DstExhausted))),
        "small dst must exhaust: got {:?}", r);
}

#[test]
fn baseline_error_strings() {
    // the mapping used for future boot-integration error reporting
    assert_eq!(GzError::NotAGzipFile.baseline_string(), "Not a gzip file");
    assert_eq!(GzError::HeaderError.baseline_string(), "header error");
    assert_eq!(InflateError::DstExhausted.baseline_string(), "uncompression error");
    assert_eq!(InflateError::InputExhausted.baseline_string(), "read error");
}

// ---------------------------------------------------------------------------
// baseline payload differential (environment-gated; the M-B.4 verification)
// ---------------------------------------------------------------------------

fn ref_build_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FERRINUX_REF_BUILD") {
        let pb = PathBuf::from(p);
        if pb.join("arch/x86/boot/bzImage").is_file()
            && pb.join("arch/x86/boot/compressed/vmlinux.bin").is_file()
        {
            return Some(pb);
        }
    }
    let base = Path::new("/home/jeremy/ferrinux-ref/builds");
    let entries = std::fs::read_dir(base).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_dir()
                && p.join("arch/x86/boot/bzImage").is_file()
                && p.join("arch/x86/boot/compressed/vmlinux.bin").is_file()
        })
        .collect();
    dirs.sort(); // deterministic pick when several builds exist
    dirs.into_iter().next()
}

#[test]
fn baseline_payload_differential() {
    let dir = match ref_build_dir() {
        Some(d) => d,
        None => {
            eprintln!("SKIP: reference build not found (set FERRINUX_REF_BUILD or \
                       provide /home/jeremy/ferrinux-ref/builds/defconfig-*/ with \
                       arch/x86/boot/bzImage + arch/x86/boot/compressed/vmlinux.bin)");
            return;
        }
    };
    let bz = std::fs::read(dir.join("arch/x86/boot/bzImage")).expect("read bzImage");
    let vmlinux = std::fs::read(dir.join("arch/x86/boot/compressed/vmlinux.bin"))
        .expect("read vmlinux.bin");
    // The baseline compresses vmlinux.bin.ALL, not vmlinux.bin alone:
    // arch/x86/boot/compressed/Makefile:132-136 —
    //   vmlinux.bin.all-y := vmlinux.bin
    //   vmlinux.bin.all-$(CONFIG_X86_NEED_RELOCS) += vmlinux.relocs
    //   vmlinux.bin.gz: $(vmlinux.bin.all-y)
    // (defconfig: CONFIG_X86_NEED_RELOCS=y). The decompressed stream is
    // therefore vmlinux.bin ++ vmlinux.relocs; boot integration must also
    // apply the relocs (that milestone's analysis, recorded in the design
    // doc). Without the relocs file (CONFIG_X86_NEED_RELOCS=n builds) the
    // expectation is vmlinux.bin alone.
    let relocs = std::fs::read(dir.join("arch/x86/boot/compressed/vmlinux.relocs"))
        .unwrap_or_default();
    let expected_len = vmlinux.len() + relocs.len();

    // locate the gzip stream (exactly one magic occurrence in the reference
    // image — verified 2026-12-17; assert to keep the test honest)
    let magic: &[u8] = &[0x1f, 0x8b, 0x08];
    let mut hits = Vec::new();
    let mut i = 0;
    while let Some(p) = bz[i..].windows(3).position(|w| w == magic) {
        hits.push(i + p);
        i += p + 1;
        if hits.len() > 4 {
            break;
        }
    }
    assert_eq!(hits.len(), 1, "expected exactly one gzip stream in the reference bzImage, got {}", hits.len());
    let stream = &bz[hits[0]..];

    let mut dst = vec![0u8; expected_len];
    let t = Instant::now();
    let n = gunzip_to(stream, &mut dst).expect("baseline payload decompression failed");
    let elapsed = t.elapsed();

    assert_eq!(n, expected_len, "decompressed length != vmlinux.bin.len() + vmlinux.relocs.len()");
    assert_eq!(&dst[..vmlinux.len()], &vmlinux[..], "head != reference vmlinux.bin");
    if !relocs.is_empty() {
        assert_eq!(&dst[vmlinux.len()..], &relocs[..], "tail != reference vmlinux.relocs");
    }

    // Trailer cross-check (gunzip_to does NOT enforce the trailer —
    // baseline semantics — but the test verifies it as evidence): the
    // gzip trailer's 8 bytes (CRC32 LE + ISIZE LE) must appear exactly
    // once in the payload region and must describe OUR output:
    // CRC32(output) and output length. Locating the trailer by its
    // defining property avoids needing stream-end reporting from the API.
    let mut trailer = [0u8; 8];
    trailer[..4].copy_from_slice(&crc32(&dst).to_le_bytes());
    trailer[4..].copy_from_slice(&((expected_len as u32).to_le_bytes()));
    let region = &bz[hits[0]..];
    let mut found = 0;
    for w in region.windows(8) {
        if w == trailer {
            found += 1;
        }
    }
    assert_eq!(found, 1,
        "gzip trailer (CRC32+ISIZE of the reference output) not found exactly once in the payload region");

    eprintln!("baseline differential: {} gzip bytes -> {} bytes out (vmlinux.bin {} + relocs {}) in {:.2?}; byte-exact; trailer CRC32+ISIZE verified",
        stream.len(), expected_len, vmlinux.len(), relocs.len(), elapsed);
}