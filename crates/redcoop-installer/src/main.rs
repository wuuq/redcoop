#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod deps;
mod detect;
mod install;
mod payload;
mod ui_slint;
mod updater;

use clap::Parser;
use detect::detect_installations;
use install::{InstallRequest, perform_install, perform_uninstall};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "redcoop-installer",
    version,
    about = "RedCoop Easy Installer for Red Dead Redemption 2 (Native Slint UI — Linux AppImage & Windows EXE)"
)]
struct Cli {
    /// Run non-interactive CLI installation directly
    #[arg(long)]
    install: bool,

    /// Uninstall RedCoop from the target game folder
    #[arg(long)]
    uninstall: bool,

    /// Detect and print RDR2 installations and Proton prefixes
    #[arg(long)]
    detect: bool,

    /// Target RDR2 installation directory (auto-detected if omitted)
    #[arg(long)]
    path: Option<PathBuf>,

    /// Linux Proton / Wine prefix directory (auto-detected for Steam AppID 1174180 if omitted)
    #[arg(long)]
    proton_prefix: Option<PathBuf>,

    /// Player name written to RedCoop.toml
    #[arg(long, default_value = "Arthur")]
    name: String,

    /// Host server address (IP:Port)
    #[arg(long, default_value = "127.0.0.1:27777")]
    addr: String,

    /// Optional session password
    #[arg(long, default_value = "")]
    password: String,

    /// Extra Proton shader-stutter grace window (ms)
    #[arg(long, default_value_t = 900)]
    proton_grace_ms: u32,

    /// Verify embedded payload integrity and exit
    #[arg(long)]
    verify_payload: bool,

    /// Check GitHub Releases for a newer RedCoop version
    #[arg(long)]
    check_update: bool,

    /// Download and apply the latest RedCoop update (mod + installer)
    #[arg(long)]
    update: bool,
}

fn main() {
    updater::cleanup_old_binary();
    let cli = Cli::parse();

    if cli.check_update {
        match updater::check_for_updates() {
            Ok(updater::UpdateCheckResult::UpToDate { current, latest }) => {
                println!("RedCoop v{current} is up to date (latest: v{latest}).");
            }
            Ok(updater::UpdateCheckResult::UpdateAvailable { current, release }) => {
                println!(
                    "Update available: v{current} -> v{} ({})",
                    release.version, release.html_url
                );
            }
            Ok(updater::UpdateCheckResult::NoReleasesPublished) => {
                println!("No GitHub releases published yet (current: v{}).", updater::CURRENT_VERSION);
            }
            Err(e) => {
                eprintln!("[ERROR] Update check failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.update {
        match updater::check_for_updates() {
            Ok(updater::UpdateCheckResult::UpToDate { current, .. }) => {
                println!("RedCoop v{current} is already up to date.");
            }
            Ok(updater::UpdateCheckResult::NoReleasesPublished) => {
                println!("No GitHub releases published yet.");
            }
            Ok(updater::UpdateCheckResult::UpdateAvailable { release, .. }) => {
                let gdir = cli
                    .path
                    .or_else(|| detect_installations().into_iter().next().map(|d| d.game_dir));
                match updater::apply_update(&release, gdir.as_deref(), |msg| println!("{msg}")) {
                    Ok(rep) => {
                        for l in &rep.logs {
                            println!("[OK] {l}");
                        }
                        println!("Updated RedCoop to v{}.", release.version);
                    }
                    Err(e) => {
                        eprintln!("[ERROR] Update failed: {e}");
                        std::process::exit(1);
                    }
                }
            }
            Err(e) => {
                eprintln!("[ERROR] Update check failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.verify_payload {
        let asi = payload::decompress_asi().expect("decompress embedded RedCoop.asi");
        let srv = payload::decompress_server().expect("decompress embedded server");
        println!("RedCoop Installer v{} (Slint UI)", env!("CARGO_PKG_VERSION"));
        println!(
            "  Embedded RedCoop.asi: {} bytes (real={}, sha256={})",
            asi.len(),
            payload::EMBEDDED_ASI_REAL,
            &payload::sha256_hex(&asi)[..16]
        );
        println!(
            "  Embedded {}: {} bytes (real={}, sha256={})",
            payload::EMBEDDED_SERVER_FILENAME,
            srv.len(),
            payload::EMBEDDED_SERVER_REAL,
            &payload::sha256_hex(&srv)[..16]
        );
        return;
    }

    if cli.detect {
        let found = detect_installations();
        if found.is_empty() {
            println!("No Red Dead Redemption 2 installations auto-detected.");
        } else {
            for item in found {
                println!("[{}] {}", item.source, item.game_dir.display());
                println!(
                    "    RDR2.exe={} ScriptHook={} ASILoader={} RedCoop={} ProtonOverrides={}",
                    item.has_rdr2_exe,
                    item.has_scripthook,
                    item.has_asi_loader,
                    item.has_redcoop_installed,
                    item.proton_overrides_configured
                );
                if let Some(pfx) = item.proton_prefix {
                    println!("    Proton Prefix: {}", pfx.display());
                }
            }
        }
        return;
    }

    if cli.install {
        let game_dir = cli.path.unwrap_or_else(|| {
            detect_installations()
                .into_iter()
                .next()
                .map(|d| d.game_dir)
                .unwrap_or_else(|| {
                    eprintln!("Error: No RDR2 install auto-detected. Pass --path <RDR2_DIR>.");
                    std::process::exit(1);
                })
        });
        let req = InstallRequest {
            game_dir,
            proton_prefix: cli.proton_prefix,
            player_name: cli.name,
            server_addr: cli.addr,
            password: cli.password,
            proton_stutter_grace_ms: cli.proton_grace_ms,
            ..InstallRequest::default()
        };
        match perform_install(&req) {
            Ok(rep) => {
                for l in &rep.logs {
                    println!("[OK] {l}");
                }
                for w in &rep.warnings {
                    println!("[WARN] {w}");
                }
                println!("Steam Linux Launch Options: {}", rep.steam_launch_options);
            }
            Err(e) => {
                eprintln!("[ERROR] Install failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.uninstall {
        let game_dir = cli.path.unwrap_or_else(|| {
            eprintln!("Error: Specify --path <RDR2_DIR> for --uninstall.");
            std::process::exit(1);
        });
        match perform_uninstall(&game_dir, cli.proton_prefix.as_deref()) {
            Ok(logs) => {
                for l in logs {
                    println!("[OK] {l}");
                }
            }
            Err(e) => {
                eprintln!("[ERROR] Uninstall failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    // Native Slint Desktop GUI on both Linux and Windows!
    if let Err(e) = ui_slint::run_slint_gui() {
        eprintln!("[ERROR] Failed to launch RedCoop Slint UI: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn proton_user_reg_patch_inserts_and_preserves_overrides() {
        let sample = r#"WINE REGISTRY Version 2
;; All keys relative to \\User\\S-1-5-21

[Software\\Wine\\DllOverrides] 1700000000
"nvapi64"="disabled"

[Software\\Wine\\Direct3D] 1700000001
"MaxVersionGL"=dword:00040006
"#;
        let patched = install::apply_dll_overrides_to_user_reg(sample);
        assert!(patched.contains("\"nvapi64\"=\"disabled\""));
        assert!(patched.contains("\"dinput8\"=\"native,builtin\""));
        assert!(patched.contains("\"version\"=\"native,builtin\""));
        assert!(patched.contains("\"ScriptHookRDR2\"=\"native,builtin\""));
        assert!(patched.contains("[Software\\\\Wine\\\\Direct3D]"));
    }

    #[test]
    fn install_and_uninstall_roundtrip_with_proton_prefix() {
        let tmp = std::env::temp_dir().join(format!("redcoop-inst-test-{}", std::process::id()));
        let game = tmp.join("Red Dead Redemption 2");
        let pfx = tmp.join("pfx");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(&pfx).unwrap();
        fs::write(game.join("RDR2.exe"), b"MZ").unwrap();
        fs::write(game.join("ScriptHookRDR2.dll"), b"MZ").unwrap();
        fs::write(game.join("dinput8.dll"), b"MZ").unwrap();
        fs::write(pfx.join("user.reg"), "WINE REGISTRY Version 2\n").unwrap();

        let req = InstallRequest {
            game_dir: game.clone(),
            proton_prefix: Some(pfx.clone()),
            player_name: "Lenny".into(),
            server_addr: "192.168.1.50:27777".into(),
            ..InstallRequest::default()
        };
        let rep = perform_install(&req).expect("install");
        assert!(rep.success);
        assert!(rep.warnings.is_empty(), "warnings: {:?}", rep.warnings);
        assert!(game.join("RedCoop.asi").exists());
        assert!(game.join("RedCoop.toml").exists());
        assert!(pfx.join("user.reg.redcoop.bak").exists());
        assert!(detect::check_proton_user_reg_overrides(&pfx));

        let uninst = perform_uninstall(&game, Some(&pfx)).expect("uninstall");
        assert!(!uninst.is_empty());
        assert!(!game.join("RedCoop.asi").exists());
        assert!(!detect::check_proton_user_reg_overrides(&pfx));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detects_heroic_games_config_and_prefixes_for_wine_and_proton() {
        let tmp = std::env::temp_dir().join(format!("redcoop-heroic-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        // Simulate Heroic GamesConfig/Heather.json pointing to a Proton-style prefix (pfx/user.reg)
        let cfg_root = tmp.join(".config/heroic");
        let pfx_base = tmp.join("Games/Heroic/Prefixes/default/Red Dead Redemption 2");
        fs::create_dir_all(cfg_root.join("GamesConfig")).unwrap();
        fs::create_dir_all(pfx_base.join("pfx")).unwrap();
        fs::write(pfx_base.join("pfx/user.reg"), "WINE REGISTRY Version 2\n").unwrap();

        let json = format!(
            "{{\n  \"Heather\": {{\n    \"winePrefix\": \"{}\"\n  }}\n}}\n",
            pfx_base.display()
        );
        fs::write(cfg_root.join("GamesConfig/Heather.json"), json).unwrap();

        let found = detect::find_heroic_rdr2_prefix(&tmp).expect("heroic prefix detected");
        assert_eq!(found, pfx_base.join("pfx"));

        // Passing the parent dir without /pfx should still patch pfx/user.reg cleanly
        let msg = install::patch_proton_user_reg(&pfx_base).expect("patch via parent dir");
        assert!(msg.contains("user.reg"));
        assert!(detect::check_proton_user_reg_overrides(&pfx_base));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detects_steam_compatdata_across_secondary_libraries() {
        let tmp = std::env::temp_dir().join(format!("redcoop-steam-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let lib_a = tmp.join("SteamMain");
        let lib_b = tmp.join("SecondSSD");
        fs::create_dir_all(lib_a.join("steamapps/compatdata/1174180/pfx")).unwrap();
        fs::write(
            lib_a.join("steamapps/compatdata/1174180/pfx/user.reg"),
            "WINE REGISTRY Version 2\n",
        )
        .unwrap();
        fs::create_dir_all(lib_b.join("steamapps/common/Red Dead Redemption 2")).unwrap();

        let found = detect::find_steam_compatdata_in_libraries(&[lib_b, lib_a.clone()])
            .expect("steam compatdata detected across libraries");
        assert_eq!(found, lib_a.join("steamapps/compatdata/1174180/pfx"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extracts_scripthook_and_dinput8_from_nested_zip_archive() {
        // Build a minimal valid stored ZIP containing bin/ScriptHookRDR2.dll and bin/dinput8.dll
        let mut zip = Vec::new();
        let entries: &[(&str, &[u8])] = &[
            ("bin/ScriptHookRDR2.dll", b"MZ\x90\x00SCRIPTHOOK_TEST"),
            ("bin/dinput8.dll", b"MZ\x90\x00DINPUT8_TEST"),
        ];
        let mut cd = Vec::new();
        for (name, data) in entries {
            let local_off = zip.len() as u32;
            let nbytes = name.as_bytes();
            // Local file header
            zip.extend_from_slice(b"PK\x03\x04");
            zip.extend_from_slice(&20u16.to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes()); // stored
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(&0u32.to_le_bytes());
            zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(data.len() as u32).to_le_bytes());
            zip.extend_from_slice(&(nbytes.len() as u16).to_le_bytes());
            zip.extend_from_slice(&0u16.to_le_bytes());
            zip.extend_from_slice(nbytes);
            zip.extend_from_slice(data);

            // Central directory record
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(nbytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(nbytes);
        }
        let cd_off = zip.len() as u32;
        let cd_size = cd.len() as u32;
        zip.extend_from_slice(&cd);
        // End of central directory
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_off.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());

        let tmp = std::env::temp_dir().join(format!("redcoop-zip-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let extracted = deps::extract_mod_dlls_from_zip(
            &zip,
            &tmp,
            &["scripthookrdr2.dll", "dinput8.dll"],
        )
        .expect("extract zip");
        assert_eq!(extracted.len(), 2);
        assert!(tmp.join("ScriptHookRDR2.dll").exists());
        assert!(tmp.join("dinput8.dll").exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
