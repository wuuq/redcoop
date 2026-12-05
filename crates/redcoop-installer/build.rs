use flate2::Compression;
use flate2::write::GzEncoder;
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
    let staging_dir = workspace_root.join("dist").join("staging");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "linux".into());

    // Use OS-appropriate built-in HIG style:
    // - Windows: Microsoft Fluent 2 (follows OS light/dark + accent color)
    // - Linux: COSMIC desktop HIG (follows OS light/dark theme)
    let slint_style = if target_os == "windows" {
        "fluent"
    } else {
        "cosmic"
    };
    let slint_cfg = slint_build::CompilerConfiguration::new()
        .with_style(slint_style.into());
    slint_build::compile_with_config(manifest_dir.join("ui/installer.slint"), slint_cfg)
        .expect("Failed to compile Slint UI");

    let asi_src = staging_dir.join("RedCoop.asi");
    let server_name = if target_os == "windows" {
        "redcoop-server.exe"
    } else {
        "redcoop-server"
    };
    let server_src = staging_dir.join(server_name);

    println!("cargo:rerun-if-changed={}", asi_src.display());
    println!("cargo:rerun-if-changed={}", server_src.display());
    println!("cargo:rerun-if-changed=ui/installer.slint");
    println!("cargo:rerun-if-changed=../../packaging/appimage/redcoop.svg");

    let (asi_bytes, asi_real) = match fs::read(&asi_src) {
        Ok(b) if !b.is_empty() => (b, true),
        _ => (b"REDCOOP_ASI_DEV_PLACEHOLDER".to_vec(), false),
    };

    let (server_bytes, server_real) = match fs::read(&server_src) {
        Ok(b) if !b.is_empty() => (b, true),
        _ => (b"REDCOOP_SERVER_DEV_PLACEHOLDER".to_vec(), false),
    };

    compress_to(&asi_bytes, &out_dir.join("redcoop_asi.gz"));
    compress_to(&server_bytes, &out_dir.join("redcoop_server.gz"));

    let meta = format!(
        "pub const EMBEDDED_ASI_REAL: bool = {};\n\
         pub const EMBEDDED_SERVER_REAL: bool = {};\n\
         pub const EMBEDDED_ASI_RAW_LEN: usize = {};\n\
         pub const EMBEDDED_SERVER_RAW_LEN: usize = {};\n\
         pub const EMBEDDED_SERVER_FILENAME: &str = {:?};\n",
        asi_real,
        server_real,
        asi_bytes.len(),
        server_bytes.len(),
        server_name
    );
    fs::write(out_dir.join("payload_meta.rs"), meta).unwrap();
}

fn compress_to(data: &[u8], dst: &PathBuf) {
    let mut enc = GzEncoder::new(Vec::new(), Compression::best());
    enc.write_all(data).unwrap();
    let compressed = enc.finish().unwrap();
    fs::write(dst, compressed).unwrap();
}
