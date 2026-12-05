#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const RDR2_STEAM_APP_ID: &str = "1174180";
/// Epic Games Store codename for Red Dead Redemption 2 used by Heroic / Legendary.
pub const RDR2_EPIC_APP_NAME: &str = "Heather";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedInstall {
    pub game_dir: PathBuf,
    pub source: String,
    pub proton_prefix: Option<PathBuf>,
    pub has_rdr2_exe: bool,
    pub has_scripthook: bool,
    pub has_asi_loader: bool,
    pub has_redcoop_installed: bool,
    pub proton_overrides_configured: bool,
}

/// Resolves a prefix path to the concrete directory containing `user.reg`.
/// Handles both Proton-style (`<prefix>/pfx/user.reg`) and plain Wine-style (`<prefix>/user.reg`).
pub fn resolve_user_reg_dir(prefix: &Path) -> Option<PathBuf> {
    if prefix.join("user.reg").exists() {
        return Some(prefix.to_path_buf());
    }
    let pfx = prefix.join("pfx");
    if pfx.join("user.reg").exists() {
        return Some(pfx);
    }
    None
}

/// Automatically detects Red Dead Redemption 2 installations and Linux Proton/Wine prefixes
/// across Steam (native, legacy, Flatpak, secondary libraries), Heroic Games Launcher
/// (native & Flatpak, including GamesConfig & Prefixes), Lutris, Rockstar, and Epic.
pub fn detect_installations() -> Vec<DetectedInstall> {
    let mut candidates: Vec<(PathBuf, String, Option<PathBuf>)> = Vec::new();

    #[cfg(target_os = "linux")]
    {
        if let Some(home) = home_dir() {
            // 1. Steam (Native, Legacy, Flatpak) + all libraryfolders.vdf mounts
            let steam_roots = [
                (home.join(".local/share/Steam"), "Steam (Native)"),
                (home.join(".steam/steam"), "Steam (Legacy)"),
                (home.join(".steam/root"), "Steam"),
                (
                    home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
                    "Steam (Flatpak)",
                ),
            ];

            let mut all_steam_libs = Vec::new();
            let mut steam_game_hits: Vec<(PathBuf, String, PathBuf)> = Vec::new();
            for (root, label) in &steam_roots {
                for lib in collect_steam_libraries(root) {
                    if !all_steam_libs.contains(&lib) {
                        all_steam_libs.push(lib.clone());
                    }
                    let game_dir = lib.join("steamapps/common/Red Dead Redemption 2");
                    if game_dir.exists() {
                        steam_game_hits.push((game_dir, (*label).to_string(), lib));
                    }
                }
            }

            // Also check Steam Deck SD card standard mount
            let sd_lib = PathBuf::from("/run/media/mmcblk0p1");
            let sd_game = sd_lib.join("steamapps/common/Red Dead Redemption 2");
            if sd_game.exists() {
                if !all_steam_libs.contains(&sd_lib) {
                    all_steam_libs.push(sd_lib.clone());
                }
                steam_game_hits.push((sd_game, "Steam Deck SD Card".to_string(), sd_lib));
            }

            // Locate Steam compatdata/1174180/pfx across same library first, then any Steam library
            let global_steam_pfx = find_steam_compatdata_in_libraries(&all_steam_libs);
            for (game_dir, label, lib) in steam_game_hits {
                let same_lib_pfx = resolve_user_reg_dir(
                    &lib.join(format!("steamapps/compatdata/{RDR2_STEAM_APP_ID}")),
                );
                let pfx = same_lib_pfx.or_else(|| global_steam_pfx.clone());
                candidates.push((game_dir, label, pfx));
            }

            // 2. Heroic Games Launcher (Native & Flatpak)
            let heroic_installs = detect_heroic_installations(&home);
            for (game_dir, label, pfx) in heroic_installs {
                candidates.push((game_dir, label, pfx));
            }

            // 3. Lutris
            let lutris_dir = home.join("Games/red-dead-redemption-2");
            if lutris_dir.exists() {
                let pfx = resolve_user_reg_dir(&lutris_dir);
                candidates.push((lutris_dir, "Lutris".to_string(), pfx));
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        // 1. Steam: Windows Registry first (finds custom Steam installs & all VDF libraries on any drive),
        //    plus common fallback roots.
        let mut steam_roots = Vec::new();
        for reg_path in [
            read_windows_reg_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
            read_windows_reg_string(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            ),
            read_windows_reg_string(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Valve\Steam",
                "InstallPath",
            ),
        ]
        .into_iter()
        .flatten()
        {
            let pb = PathBuf::from(reg_path.replace('/', "\\"));
            if pb.exists() && !steam_roots.contains(&pb) {
                steam_roots.push(pb);
            }
        }
        for default_root in [
            PathBuf::from(r"C:\Program Files (x86)\Steam"),
            PathBuf::from(r"C:\Program Files\Steam"),
        ] {
            if !steam_roots.contains(&default_root) {
                steam_roots.push(default_root);
            }
        }
        for drive in ['D', 'E', 'F', 'G'] {
            for candidate in [
                PathBuf::from(format!(r"{drive}:\SteamLibrary")),
                PathBuf::from(format!(r"{drive}:\Steam")),
            ] {
                if !steam_roots.contains(&candidate) {
                    steam_roots.push(candidate);
                }
            }
        }

        for root in steam_roots {
            for lib in collect_steam_libraries(&root) {
                let game_dir = lib.join(r"steamapps\common\Red Dead Redemption 2");
                if game_dir.exists() {
                    candidates.push((game_dir, "Steam".to_string(), None));
                }
            }
        }

        // 2. Rockstar Games Launcher: Windows Registry InstallFolder
        for reg_dir in [
            read_windows_reg_string(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\WOW6432Node\Rockstar Games\Red Dead Redemption 2",
                "InstallFolder",
            ),
            read_windows_reg_string(
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Rockstar Games\Red Dead Redemption 2",
                "InstallFolder",
            ),
        ]
        .into_iter()
        .flatten()
        {
            let pb = PathBuf::from(reg_dir);
            if pb.exists() {
                candidates.push((pb, "Rockstar Games Launcher".to_string(), None));
            }
        }

        // 3. Epic Games Store: official Launcher *.item manifests (finds RDR2 on any drive/folder)
        let program_data = std::env::var_os("PROGRAMDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        let epic_manifests = program_data
            .join("Epic")
            .join("EpicGamesLauncher")
            .join("Data")
            .join("Manifests");
        for pb in scan_epic_manifests_dir(&epic_manifests) {
            if pb.exists() {
                candidates.push((pb, "Epic Games Store".to_string(), None));
            }
        }

        // 4. Common default launcher & drive fallback folders
        let launchers = [
            (
                r"C:\Program Files\Rockstar Games\Red Dead Redemption 2",
                "Rockstar Games Launcher",
            ),
            (
                r"C:\Program Files\Epic Games\RedDeadRedemption2",
                "Epic Games Store",
            ),
            (r"D:\Games\Red Dead Redemption 2", "Custom Folder"),
            (r"E:\Games\Red Dead Redemption 2", "Custom Folder"),
        ];
        for (p, label) in launchers {
            let pb = PathBuf::from(p);
            if pb.exists() {
                candidates.push((pb, label.to_string(), None));
            }
        }
    }

    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for (dir, source, pfx) in candidates {
        let canon = fs::canonicalize(&dir).unwrap_or(dir);
        if seen.insert(canon.clone()) {
            results.push(inspect_install(&canon, &source, pfx));
        }
    }
    results
}

pub fn inspect_install(
    game_dir: &Path,
    source: &str,
    proton_prefix: Option<PathBuf>,
) -> DetectedInstall {
    let pfx = proton_prefix
        .and_then(|p| resolve_user_reg_dir(&p).or(Some(p)))
        .or_else(|| infer_proton_prefix_from_game_dir(game_dir));

    let has_rdr2_exe = game_dir.join("RDR2.exe").exists();
    let has_scripthook = game_dir.join("ScriptHookRDR2.dll").exists();
    let has_asi_loader = game_dir.join("dinput8.dll").exists() || game_dir.join("version.dll").exists();
    let has_redcoop_installed = game_dir.join("RedCoop.asi").exists();
    let proton_overrides_configured = pfx
        .as_deref()
        .map(check_proton_user_reg_overrides)
        .unwrap_or(false);

    DetectedInstall {
        game_dir: game_dir.to_path_buf(),
        source: source.to_string(),
        proton_prefix: pfx,
        has_rdr2_exe,
        has_scripthook,
        has_asi_loader,
        has_redcoop_installed,
        proton_overrides_configured,
    }
}

/// Infers a matching Steam, Heroic, or Lutris Wine/Proton prefix from a game folder path.
pub fn infer_proton_prefix_from_game_dir(game_dir: &Path) -> Option<PathBuf> {
    // 1. Check sibling Steam compatdata: <lib>/steamapps/common/<game> -> <lib>/steamapps/compatdata/1174180/pfx
    if let Some(common) = game_dir.parent() {
        if let Some(steamapps) = common.parent() {
            if let Some(pfx) = resolve_user_reg_dir(&steamapps.join("compatdata").join(RDR2_STEAM_APP_ID)) {
                return Some(pfx);
            }
            // Even if user.reg hasn't been created yet, recognize existing pfx directory
            let pfx_dir = steamapps.join("compatdata").join(RDR2_STEAM_APP_ID).join("pfx");
            if pfx_dir.exists() {
                return Some(pfx_dir);
            }
        }
    }

    // 2. Check inside the game dir itself (Lutris-style)
    if let Some(pfx) = resolve_user_reg_dir(game_dir) {
        return Some(pfx);
    }

    #[cfg(target_os = "linux")]
    if let Some(home) = home_dir() {
        let lower_path = game_dir.to_string_lossy().to_ascii_lowercase();

        // 3. If it looks like a Heroic install, check Heroic configs & Prefixes first
        if lower_path.contains("heroic") {
            if let Some(pfx) = find_heroic_rdr2_prefix(&home) {
                return Some(pfx);
            }
        }

        // 4. If it looks like a Steam install, check all Steam roots for compatdata/1174180
        if lower_path.contains("steam") {
            let roots = [
                home.join(".local/share/Steam"),
                home.join(".steam/steam"),
                home.join(".steam/root"),
                home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
            ];
            let mut libs = Vec::new();
            for r in &roots {
                for l in collect_steam_libraries(r) {
                    if !libs.contains(&l) {
                        libs.push(l);
                    }
                }
            }
            if let Some(pfx) = find_steam_compatdata_in_libraries(&libs) {
                return Some(pfx);
            }
        }

        // 5. Fallback: check Heroic prefix if present
        if let Some(pfx) = find_heroic_rdr2_prefix(&home) {
            return Some(pfx);
        }
    }

    None
}

pub fn check_proton_user_reg_overrides(prefix: &Path) -> bool {
    let reg_dir = resolve_user_reg_dir(prefix).unwrap_or_else(|| prefix.to_path_buf());
    let reg_path = reg_dir.join("user.reg");
    let Ok(raw) = fs::read_to_string(reg_path) else {
        return false;
    };
    raw.contains("\"dinput8\"=\"native,builtin\"")
        && raw.contains("\"ScriptHookRDR2\"=\"native,builtin\"")
}

/// Finds Steam's RDR2 compatdata prefix across all known Steam library roots.
pub fn find_steam_compatdata_in_libraries(libraries: &[PathBuf]) -> Option<PathBuf> {
    for lib in libraries {
        let base = lib.join("steamapps").join("compatdata").join(RDR2_STEAM_APP_ID);
        if let Some(resolved) = resolve_user_reg_dir(&base) {
            return Some(resolved);
        }
        let pfx = base.join("pfx");
        if pfx.exists() {
            return Some(pfx);
        }
    }
    None
}

/// Discovers Heroic Games Launcher RDR2 installations and their Wine/Proton prefixes.
pub fn detect_heroic_installations(home: &Path) -> Vec<(PathBuf, String, Option<PathBuf>)> {
    let mut out = Vec::new();
    let heroic_roots = [
        (home.join(".config/heroic"), "Heroic Games Launcher"),
        (
            home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
            "Heroic (Flatpak)",
        ),
    ];

    let fallback_prefix = find_heroic_rdr2_prefix(home);

    // 1. Parse Heroic Legendary installed.json (Epic Games) & GamesConfig/<app>.json
    for (cfg_root, label) in &heroic_roots {
        if let Some((install_path, app_name)) = find_heroic_legendary_rdr2(cfg_root) {
            let pfx = read_heroic_game_config_prefix(cfg_root, &app_name)
                .or_else(|| read_heroic_game_config_prefix(cfg_root, RDR2_EPIC_APP_NAME))
                .or_else(|| fallback_prefix.clone());
            if install_path.exists() {
                out.push((install_path, (*label).to_string(), pfx));
            }
        }
    }

    // 2. Standard Heroic game folder paths
    let default_dirs = [
        home.join("Games/Heroic/Red Dead Redemption 2"),
        home.join("Games/Heroic/RedDeadRedemption2"),
    ];
    for dir in default_dirs {
        if dir.exists() {
            out.push((dir, "Heroic Games Launcher".to_string(), fallback_prefix.clone()));
        }
    }

    out
}

/// Locates RDR2's Wine/Proton prefix managed by Heroic (via GamesConfig JSON or ~/Games/Heroic/Prefixes).
pub fn find_heroic_rdr2_prefix(home: &Path) -> Option<PathBuf> {
    let heroic_roots = [
        home.join(".config/heroic"),
        home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"),
    ];

    // 1. Check Heroic GamesConfig/<app>.json (Heather.json or any config referencing RDR2)
    for cfg_root in &heroic_roots {
        if let Some(pfx) = read_heroic_game_config_prefix(cfg_root, RDR2_EPIC_APP_NAME) {
            return Some(pfx);
        }
        if let Some(pfx) = scan_heroic_games_config_for_rdr2(cfg_root) {
            return Some(pfx);
        }
    }

    // 2. Check standard Heroic Prefixes directories
    let prefix_candidates = [
        home.join("Games/Heroic/Prefixes/default/Red Dead Redemption 2"),
        home.join("Games/Heroic/Prefixes/default/RedDeadRedemption2"),
        home.join("Games/Heroic/Prefixes/Red Dead Redemption 2"),
        home.join("Games/Heroic/Prefixes/RedDeadRedemption2"),
        home.join("Games/Heroic/Prefixes/default/Heather"),
    ];
    for cand in &prefix_candidates {
        if let Some(resolved) = resolve_user_reg_dir(cand) {
            return Some(resolved);
        }
        if cand.join("pfx").exists() {
            return Some(cand.join("pfx"));
        }
    }

    // 3. Scan ~/Games/Heroic/Prefixes (up to depth 2) for any RDR2-named prefix
    let prefixes_root = home.join("Games/Heroic/Prefixes");
    if let Some(found) = scan_prefix_tree(&prefixes_root, 2) {
        return Some(found);
    }

    None
}

fn scan_prefix_tree(dir: &Path, depth: u8) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.contains("red dead") || name.contains("reddead") || name.contains("rdr2") || name == "heather" {
            if let Some(resolved) = resolve_user_reg_dir(&path) {
                return Some(resolved);
            }
            if path.join("pfx").exists() {
                return Some(path.join("pfx"));
            }
        }
        if depth > 1 {
            if let Some(found) = scan_prefix_tree(&path, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

/// Reads Heroic's `GamesConfig/<app_name>.json` and extracts the `"winePrefix"` path.
pub fn read_heroic_game_config_prefix(heroic_cfg_root: &Path, app_name: &str) -> Option<PathBuf> {
    let path = heroic_cfg_root.join("GamesConfig").join(format!("{app_name}.json"));
    let raw = fs::read_to_string(path).ok()?;
    let pfx_str = extract_json_string_field(&raw, "winePrefix")?;
    let pfx = PathBuf::from(pfx_str);
    resolve_user_reg_dir(&pfx).or_else(|| if pfx.exists() { Some(pfx) } else { None })
}

fn scan_heroic_games_config_for_rdr2(heroic_cfg_root: &Path) -> Option<PathBuf> {
    let dir = heroic_cfg_root.join("GamesConfig");
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let lower = raw.to_ascii_lowercase();
        if lower.contains("red dead redemption 2")
            || lower.contains("reddeadredemption2")
            || lower.contains("rdr2")
        {
            if let Some(pfx_str) = extract_json_string_field(&raw, "winePrefix") {
                let pfx = PathBuf::from(pfx_str);
                if let Some(resolved) = resolve_user_reg_dir(&pfx) {
                    return Some(resolved);
                }
                if pfx.exists() {
                    return Some(pfx);
                }
            }
        }
    }
    None
}

/// Reads Heroic's `legendaryConfig/legendary/installed.json` to find RDR2's install path and app name.
pub fn find_heroic_legendary_rdr2(heroic_cfg_root: &Path) -> Option<(PathBuf, String)> {
    let installed_path = heroic_cfg_root
        .join("legendaryConfig")
        .join("legendary")
        .join("installed.json");
    let raw = fs::read_to_string(installed_path).ok()?;

    // Look for "Heather" or "Red Dead Redemption 2" block and grab its "install_path"
    let marker_idx = raw
        .find("\"Heather\"")
        .or_else(|| raw.find("Red Dead Redemption 2"))
        .or_else(|| raw.find("RedDeadRedemption2"))?;
    let slice = &raw[marker_idx..];
    let install_path = extract_json_string_field(slice, "install_path")?;
    let app_name = extract_json_string_field(slice, "app_name")
        .unwrap_or_else(|| RDR2_EPIC_APP_NAME.to_string());
    Some((PathBuf::from(install_path), app_name))
}

/// Lightweight JSON string field extractor (avoids pulling serde_json back into installer).
pub fn extract_json_string_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after_colon = rest[colon + 1..].trim_start();
    if !after_colon.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after_colon[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(esc) = chars.next() {
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        other => out.push(other),
                    }
                }
            }
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

/// Parses Steam `libraryfolders.vdf` to discover all game libraries across drives.
pub fn collect_steam_libraries(steam_root: &Path) -> Vec<PathBuf> {
    let mut libs = Vec::new();
    if steam_root.exists() {
        libs.push(steam_root.to_path_buf());
    }
    let vdf_path = steam_root.join("steamapps").join("libraryfolders.vdf");
    let Ok(raw) = fs::read_to_string(vdf_path) else {
        return libs;
    };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("\"path\"") {
            let parts: Vec<&str> = trimmed.split('"').collect();
            if parts.len() >= 4 {
                let p = parts[3].replace("\\\\", "\\");
                let pb = PathBuf::from(p);
                if pb.exists() && !libs.contains(&pb) {
                    libs.push(pb);
                }
            }
        }
    }
    libs
}

/// Parses a single Epic Games Launcher `.item` manifest JSON and returns the
/// `InstallLocation` if it belongs to Red Dead Redemption 2 (`Heather`).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn parse_epic_manifest_rdr2(raw: &str) -> Option<PathBuf> {
    let is_rdr2 = extract_json_string_field(raw, "AppName")
        .map(|v| v.eq_ignore_ascii_case(RDR2_EPIC_APP_NAME))
        .unwrap_or(false)
        || extract_json_string_field(raw, "MainGameAppName")
            .map(|v| v.eq_ignore_ascii_case(RDR2_EPIC_APP_NAME))
            .unwrap_or(false)
        || extract_json_string_field(raw, "DisplayName")
            .map(|v| {
                let lower = v.to_ascii_lowercase();
                lower.contains("red dead redemption 2") || lower.contains("reddeadredemption2")
            })
            .unwrap_or(false);

    if !is_rdr2 {
        return None;
    }

    let install_loc = extract_json_string_field(raw, "InstallLocation")?;
    if install_loc.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(install_loc))
}

/// Scans an Epic Games Launcher `Manifests` directory (`*.item`) for RDR2 install paths.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn scan_epic_manifests_dir(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(loc) = parse_epic_manifest_rdr2(&raw) {
            if !found.contains(&loc) {
                found.push(loc);
            }
        }
    }
    found
}

#[cfg(target_os = "windows")]
const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
#[cfg(target_os = "windows")]
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;

#[cfg(target_os = "windows")]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        h_key: isize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut isize,
    ) -> i32;
    fn RegQueryValueExW(
        h_key: isize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> i32;
    fn RegCloseKey(h_key: isize) -> i32;
}

/// Reads a `REG_SZ` / `REG_EXPAND_SZ` string value directly from the Windows Registry
/// via `advapi32` (no subprocess or console window).
#[cfg(target_os = "windows")]
fn read_windows_reg_string(root: isize, subkey: &str, value_name: &str) -> Option<String> {
    const KEY_READ: u32 = 0x20019;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_w: Vec<u16> = value_name.encode_utf16().chain(std::iter::once(0)).collect();

    let mut hkey: isize = 0;
    let status = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 || hkey == 0 {
        return None;
    }

    let mut value_type: u32 = 0;
    let mut byte_len: u32 = 0;
    let query_size = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if query_size != 0 || byte_len == 0 || (value_type != REG_SZ && value_type != REG_EXPAND_SZ) {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }

    let mut buf = vec![0u8; byte_len as usize];
    let query_val = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            buf.as_mut_ptr(),
            &mut byte_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if query_val != 0 {
        return None;
    }

    let wide: Vec<u16> = buf[..(byte_len as usize)]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    let s = String::from_utf16_lossy(&wide).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(target_os = "linux")]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_epic_windows_item_manifest_for_rdr2() {
        let sample = r#"{
            "FormatVersion": 0,
            "bIsIncompleteInstall": false,
            "InstallLocation": "D:\\EpicGames\\RedDeadRedemption2",
            "DisplayName": "Red Dead Redemption 2",
            "AppName": "Heather",
            "MainGameAppName": "Heather"
        }"#;
        let parsed = parse_epic_manifest_rdr2(sample).expect("should match RDR2 manifest");
        assert_eq!(parsed, PathBuf::from(r"D:\EpicGames\RedDeadRedemption2"));

        let other = r#"{
            "InstallLocation": "C:\\Program Files\\Epic Games\\Fortnite",
            "DisplayName": "Fortnite",
            "AppName": "Fortnite"
        }"#;
        assert!(parse_epic_manifest_rdr2(other).is_none());
    }

    #[test]
    fn scans_epic_manifests_directory() {
        let dir = std::env::temp_dir().join(format!(
            "redcoop_epic_manifests_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("AAA111.item"),
            r#"{"DisplayName":"Other Game","AppName":"Other","InstallLocation":"C:\\Other"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("BBB222.item"),
            r#"{"DisplayName":"Red Dead Redemption 2","AppName":"Heather","InstallLocation":"E:\\Games\\RDR2"}"#,
        )
        .unwrap();

        let found = scan_epic_manifests_dir(&dir);
        assert_eq!(found, vec![PathBuf::from(r"E:\Games\RDR2")]);
        let _ = fs::remove_dir_all(&dir);
    }
}
