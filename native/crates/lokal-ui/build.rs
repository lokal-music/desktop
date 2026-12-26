use std::env;
use std::fs;
use std::path::PathBuf;

// 1x1 transparent PNG fallback for dev hosts where tracked .png files are absent.
const FALLBACK_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let public_dir = manifest_dir.join("..").join("..").join("..").join("public");
    let candidates = [
        public_dir.join("lokal-icon.png"),
        public_dir.join("lokal-icon-sticker.png"),
    ];

    for p in &candidates {
        println!("cargo:rerun-if-changed={}", p.display());
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_bin = out_dir.join("embedded_logo.bin");
    let out_rs = out_dir.join("embedded_icon.rs");

    let mut found = None;
    for p in &candidates {
        if let Ok(bytes) = fs::read(p) {
            if !bytes.is_empty() {
                found = Some(bytes);
                break;
            }
        }
    }

    let (bytes, has_real) = match found {
        Some(b) => (b, true),
        None => (FALLBACK_PNG.to_vec(), false),
    };
    fs::write(&out_bin, bytes).expect("write embedded_logo.bin");
    fs::write(
        &out_rs,
        format!(
            "pub const EMBEDDED_LOGO_PNG: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/embedded_logo.bin\"));\npub const EMBEDDED_LOGO_IS_REAL: bool = {has_real};\n"
        ),
    )
    .expect("write embedded_icon.rs");
}
