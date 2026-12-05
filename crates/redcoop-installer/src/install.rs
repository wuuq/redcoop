use crate::detect::{DetectedInstall, inspect_install};
use crate::payload;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallRequest {
    pub game_dir: PathBuf,
    pub proton_prefix: Option<PathBuf>,
    pub player_name: String,
    pub server_addr: String,
    pub password: String,
    pub auto_connect: bool,
    pub sync_markers: bool,
    pub sync_voicelines: bool,
    pub strict_dialogue_lockstep: bool,
    pub strict_cutscene_barriers: bool,
    pub proton_stutter_grace_ms: u32,
    pub configure_proton_overrides: bool,
    pub install_host_server: bool,
    pub auto_download_scripthook: bool,
    pub auto_download_asi_loader: bool,
}

impl Default for InstallRequest {
    fn default() -> Self {
        Self {
            game_dir: PathBuf::new(),
            proton_prefix: None,
            player_name: "Arthur".to_string(),
            server_addr: "127.0.0.1:27777".to_string(),
            password: String::new(),
            auto_connect: true,
            sync_markers: true,
            sync_voicelines: true,
            strict_dialogue_lockstep: true,
            strict_cutscene_barriers: true,
            proton_stutter_grace_ms: 900,
            configure_proton_overrides: true,
            install_host_server: true,
            auto_download_scripthook: true,
            auto_download_asi_loader: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub success: bool,
    pub logs: Vec<String>,
    pub warnings: Vec<String>,
    pub post_status: DetectedInstall,
    pub steam_launch_options: String,
}

pub fn perform_install(req: &InstallRequest) -> io::Result<InstallReport> {
    let mut logs = Vec::new();
    let mut warnings = Vec::new();

    if !req.game_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Game directory does not exist: {}", req.game_dir.display()),
        ));
    }

    // 1. Extract and install RedCoop.asi
    let asi_bytes = payload::decompress_asi()?;
    let asi_dst = req.game_dir.join("RedCoop.asi");
    fs::write(&asi_dst, &asi_bytes)?;
    let asi_hash = payload::sha256_hex(&asi_bytes);
    logs.push(format!(
        "Installed RedCoop.asi ({} bytes, sha256={}...)",
        asi_bytes.len(),
        &asi_hash[..12]
    ));

    // 2. Write default RedCoop.toml only if not already present (preserves settings saved from in-game F7 menu)
    let cfg_dst = req.game_dir.join("RedCoop.toml");
    if cfg_dst.exists() {
        logs.push(format!(
            "Kept existing configuration at {} (edit anytime in-game with F7)",
            cfg_dst.display()
        ));
    } else {
        let toml_body = render_config_toml(req);
        fs::write(&cfg_dst, toml_body)?;
        logs.push(format!("Wrote default configuration to {}", cfg_dst.display()));
    }

    // 3. Install embedded host/relay server + convenience launch script
    if req.install_host_server {
        let server_dir = req.game_dir.join("RedCoop");
        fs::create_dir_all(&server_dir)?;
        let server_bytes = payload::decompress_server()?;
        let server_dst = server_dir.join(payload::EMBEDDED_SERVER_FILENAME);
        fs::write(&server_dst, &server_bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&server_dst)?.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&server_dst, perms)?;

            let launcher = server_dir.join("start-redcoop-server.sh");
            fs::write(
                &launcher,
                "#!/usr/bin/env bash\nDIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\nexec \"$DIR/redcoop-server\" --bind 0.0.0.0:27777 \"$@\"\n",
            )?;
            let mut lperms = fs::metadata(&launcher)?.permissions();
            lperms.set_mode(0o755);
            fs::set_permissions(&launcher, lperms)?;
        }
        #[cfg(windows)]
        {
            let launcher = server_dir.join("Start-RedCoop-Server.bat");
            fs::write(
                &launcher,
                "@echo off\r\ncd /d \"%~dp0\"\r\nredcoop-server.exe --bind 0.0.0.0:27777\r\npause\r\n",
            )?;
        }
        logs.push(format!(
            "Installed host server to {} ({} bytes)",
            server_dst.display(),
            server_bytes.len()
        ));
    }

    // 4. Auto-download SHA-256-verified ScriptHookRDR2 (+ dinput8.dll) if missing
    if !req.game_dir.join("ScriptHookRDR2.dll").exists() && req.auto_download_scripthook {
        match crate::deps::download_and_install_scripthook(&req.game_dir) {
            Ok(items) => {
                for item in items {
                    logs.push(format!("ScriptHookRDR2 (verified SHA-256): {item}"));
                }
            }
            Err(e) => warnings.push(format!(
                "Could not auto-download ScriptHookRDR2 ({e}). Use \"Install ZIP…\" to import ScriptHookRDR2 manually."
            )),
        }
    }

    // 5. Auto-download open-source Ultimate ASI Loader (dinput8.dll) if still missing
    let has_loader = req.game_dir.join("dinput8.dll").exists() || req.game_dir.join("version.dll").exists();
    if !has_loader && req.auto_download_asi_loader {
        match crate::deps::download_and_install_asi_loader(&req.game_dir) {
            Ok(msg) => logs.push(msg),
            Err(e) => warnings.push(format!(
                "Could not auto-download Ultimate ASI Loader ({e}). Install dinput8.dll manually or import from ScriptHookRDR2 ZIP."
            )),
        }
    }

    // 6. Linux / Proton DLL override auto-configuration
    let pfx = req
        .proton_prefix
        .clone()
        .or_else(|| crate::detect::infer_proton_prefix_from_game_dir(&req.game_dir));
    if req.configure_proton_overrides {
        if let Some(prefix_path) = &pfx {
            match patch_proton_user_reg(prefix_path) {
                Ok(msg) => logs.push(msg),
                Err(e) => warnings.push(format!(
                    "Could not auto-patch Proton user.reg ({e}); set Steam Launch Options manually."
                )),
            }
        } else if cfg!(target_os = "linux") {
            warnings.push(
                "No Proton prefix auto-detected. Add Steam Launch Options: WINEDLLOVERRIDES=\"dinput8,version,ScriptHookRDR2=n,b\" %command%".into(),
            );
        }
    }

    // 5. Post-install dependency verification
    let post_status = inspect_install(&req.game_dir, "Selected", pfx);
    if !post_status.has_rdr2_exe {
        warnings.push("RDR2.exe was not found in this folder — double-check you selected the main Red Dead Redemption 2 directory.".into());
    }
    if !post_status.has_scripthook {
        warnings.push("ScriptHookRDR2.dll not found in game folder. Install ScriptHookRDR2 (or ScriptHookRDR2 V2) so RDR2 loads RedCoop.asi.".into());
    }
    if !post_status.has_asi_loader {
        warnings.push("No ASI loader (dinput8.dll or version.dll) detected in game folder. Make sure ScriptHookRDR2's dinput8.dll is present.".into());
    }

    Ok(InstallReport {
        success: true,
        logs,
        warnings,
        post_status,
        steam_launch_options: "WINEDLLOVERRIDES=\"dinput8,version,ScriptHookRDR2=n,b\" %command%".into(),
    })
}

pub fn perform_uninstall(game_dir: &Path, proton_prefix: Option<&Path>) -> io::Result<Vec<String>> {
    let mut logs = Vec::new();
    for file in ["RedCoop.asi", "RedCoop.toml", "RedCoop.log"] {
        let p = game_dir.join(file);
        if p.exists() {
            fs::remove_file(&p)?;
            logs.push(format!("Removed {}", p.display()));
        }
    }
    let dir = game_dir.join("RedCoop");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
        logs.push(format!("Removed {}", dir.display()));
    }
    if let Some(pfx) = proton_prefix {
        let reg_dir = crate::detect::resolve_user_reg_dir(pfx).unwrap_or_else(|| pfx.to_path_buf());
        let bak = reg_dir.join("user.reg.redcoop.bak");
        let reg = reg_dir.join("user.reg");
        if bak.exists() {
            fs::copy(&bak, &reg)?;
            fs::remove_file(&bak)?;
            logs.push(format!("Restored Proton user.reg backup at {}", reg.display()));
        }
    }
    if logs.is_empty() {
        logs.push("No RedCoop files were present in the selected directory.".into());
    }
    Ok(logs)
}

/// Safely patches a Wine/Proton prefix `user.reg` to enable native DLL overrides for
/// `dinput8`, `version`, and `ScriptHookRDR2`, creating a backup first.
/// Supports both `<prefix>/user.reg` (Wine) and `<prefix>/pfx/user.reg` (Proton/UMU).
pub fn patch_proton_user_reg(prefix: &Path) -> io::Result<String> {
    let reg_dir = crate::detect::resolve_user_reg_dir(prefix).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("user.reg not found in {} (or its pfx/ subdirectory)", prefix.display()),
        )
    })?;
    let reg_path = reg_dir.join("user.reg");

    let backup_path = reg_dir.join("user.reg.redcoop.bak");
    if !backup_path.exists() {
        fs::copy(&reg_path, &backup_path)?;
    }

    let raw = fs::read_to_string(&reg_path)?;
    let updated = apply_dll_overrides_to_user_reg(&raw);
    fs::write(&reg_path, updated)?;

    Ok(format!(
        "Configured Proton/Wine DLL overrides (dinput8, version, ScriptHookRDR2) in {}",
        reg_path.display()
    ))
}

pub fn apply_dll_overrides_to_user_reg(raw: &str) -> String {
    let required = [
        ("\"dinput8\"=", "\"dinput8\"=\"native,builtin\""),
        ("\"version\"=", "\"version\"=\"native,builtin\""),
        ("\"ScriptHookRDR2\"=", "\"ScriptHookRDR2\"=\"native,builtin\""),
    ];

    let section_header = "[Software\\\\Wine\\\\DllOverrides]";
    let mut lines: Vec<String> = raw.lines().map(|l| l.to_string()).collect();

    if let Some(sec_idx) = lines.iter().position(|l| l.starts_with(section_header)) {
        // Find end of section (next [...] header or EOF)
        let mut end_idx = lines.len();
        for i in (sec_idx + 1)..lines.len() {
            if lines[i].starts_with('[') {
                end_idx = i;
                break;
            }
        }

        for (prefix_key, full_entry) in required {
            if let Some(pos) = (sec_idx + 1..end_idx).find(|&i| lines[i].starts_with(prefix_key)) {
                lines[pos] = full_entry.to_string();
            } else {
                lines.insert(end_idx, full_entry.to_string());
                end_idx += 1;
            }
        }
    } else {
        if !lines.is_empty() && !lines.last().unwrap().is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{section_header} 1700000000"));
        lines.push("#time=1da000000000000".into());
        for (_, full_entry) in required {
            lines.push(full_entry.to_string());
        }
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn render_config_toml(req: &InstallRequest) -> String {
    format!(
        r#"# RedCoop RDR2 Story Multiplayer Configuration
# Hotkeys in-game:
#   F7  - Toggle RedCoop Sync HUD
#   F8  - Force Full Story/Marker Resync
#   F9  - Connect / Disconnect
#   F10 - Regroup / Teleport to Host

[session]
player_name = "{}"
server_addr = "{}"
password = "{}"
auto_connect = {}

[story_sync]
sync_markers = {}
sync_voicelines = {}
strict_dialogue_lockstep = {}
strict_cutscene_barriers = {}

[linux_proton]
proton_stutter_grace_ms = {}

[overlay]
hud_enabled = true
log_file = "RedCoop.log"
"#,
        req.player_name.replace('"', ""),
        req.server_addr.replace('"', ""),
        req.password.replace('"', ""),
        req.auto_connect,
        req.sync_markers,
        req.sync_voicelines,
        req.strict_dialogue_lockstep,
        req.strict_cutscene_barriers,
        req.proton_stutter_grace_ms,
    )
}
