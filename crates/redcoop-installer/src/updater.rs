use crate::deps;
use crate::detect::extract_json_string_field;
use crate::payload::sha256_hex;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/wuuq/redcoop/releases/latest";
pub const GITHUB_RELEASES_PAGE: &str = "https://github.com/wuuq/redcoop/releases";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub installer_asset_name: Option<String>,
    pub installer_download_url: Option<String>,
    pub asi_download_url: Option<String>,
    pub checksums_download_url: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    UpToDate {
        current: String,
        latest: String,
    },
    UpdateAvailable {
        current: String,
        release: ReleaseInfo,
    },
    NoReleasesPublished,
}

#[derive(Debug, Clone)]
pub struct UpdateApplyReport {
    pub logs: Vec<String>,
    pub updated_asi: bool,
    pub relaunch_path: Option<PathBuf>,
}

/// Removes any leftover `.old` / `.update.tmp` binary left behind after a Windows or Linux self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = append_suffix(&exe, ".old");
        let _ = fs::remove_file(old);
        let tmp = append_suffix(&exe, ".update.tmp");
        let _ = fs::remove_file(tmp);
    }
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(appimage);
        let _ = fs::remove_file(append_suffix(&p, ".update.tmp"));
    }
}

/// Checks GitHub Releases for a newer RedCoop release than `CURRENT_VERSION`.
pub fn check_for_updates() -> io::Result<UpdateCheckResult> {
    let bytes = match deps::http_get_bytes_with_headers(
        GITHUB_LATEST_RELEASE_API,
        None,
        &[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ],
    ) {
        Ok(b) => b,
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("404") {
                return Ok(UpdateCheckResult::NoReleasesPublished);
            }
            return Err(e);
        }
    };

    let raw = String::from_utf8_lossy(&bytes);
    let target_os = if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    let release = parse_github_release_json(&raw, target_os)?;

    if is_newer_version(CURRENT_VERSION, &release.version) {
        Ok(UpdateCheckResult::UpdateAvailable {
            current: CURRENT_VERSION.to_string(),
            release,
        })
    } else {
        Ok(UpdateCheckResult::UpToDate {
            current: CURRENT_VERSION.to_string(),
            latest: release.version,
        })
    }
}

/// Downloads and applies an available release:
/// - Verifies SHA-256 digests against `SHA256SUMS.txt` when included in the release.
/// - Updates `RedCoop.asi` directly in `game_dir` if `game_dir` contains RDR2 / RedCoop.
/// - Atomically self-updates the running installer binary (AppImage on Linux, `.exe` on Windows).
pub fn apply_update<F>(
    release: &ReleaseInfo,
    game_dir: Option<&Path>,
    on_progress: F,
) -> io::Result<UpdateApplyReport>
where
    F: Fn(&str),
{
    let mut logs = Vec::new();
    let mut updated_asi = false;
    let mut relaunch_path = None;

    // 1. Fetch optional SHA256SUMS.txt if present in the release
    let mut checksums: HashMap<String, String> = HashMap::new();
    if let Some(sum_url) = &release.checksums_download_url {
        on_progress(&format!("Fetching checksums for {}…", release.tag_name));
        if let Ok(sum_bytes) = deps::http_get_bytes_with_referer(sum_url, None) {
            let raw_sums = String::from_utf8_lossy(&sum_bytes);
            checksums = parse_sha256sums(&raw_sums);
            if !checksums.is_empty() {
                logs.push(format!(
                    "Loaded {} SHA-256 checksum(s) from SHA256SUMS.txt",
                    checksums.len()
                ));
            }
        }
    }

    // 2. Update installed RedCoop.asi directly if a valid RDR2 folder is selected
    if let (Some(gdir), Some(asi_url)) = (game_dir, &release.asi_download_url) {
        if gdir.exists() && (gdir.join("RedCoop.asi").exists() || gdir.join("RDR2.exe").exists()) {
            on_progress(&format!("Downloading RedCoop.asi ({})…", release.tag_name));
            let asi_bytes = deps::http_get_bytes_with_referer(asi_url, None)?;
            if asi_bytes.len() < 2 || &asi_bytes[..2] != b"MZ" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Downloaded RedCoop.asi is not a valid Windows PE DLL",
                ));
            }
            verify_optional_checksum("RedCoop.asi", &asi_bytes, &checksums)?;
            let tmp = gdir.join("RedCoop.asi.update.tmp");
            let dst = gdir.join("RedCoop.asi");
            fs::write(&tmp, &asi_bytes)?;
            fs::rename(&tmp, &dst)?;
            updated_asi = true;
            logs.push(format!(
                "Updated {} ({} bytes, sha256={}…)",
                dst.display(),
                asi_bytes.len(),
                &sha256_hex(&asi_bytes)[..12]
            ));
        }
    }

    // 3. Self-update the running installer binary (AppImage on Linux, .exe on Windows)
    if let (Some(asset_name), Some(inst_url)) = (
        &release.installer_asset_name,
        &release.installer_download_url,
    ) {
        if let Some(target_bin) = current_updatable_binary_path() {
            on_progress(&format!("Downloading {asset_name} ({})…", release.tag_name));
            let bin_bytes = deps::http_get_bytes_with_referer(inst_url, None)?;

            #[cfg(target_os = "windows")]
            if bin_bytes.len() < 2 || &bin_bytes[..2] != b"MZ" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Downloaded {asset_name} is not a valid Windows executable"),
                ));
            }
            #[cfg(target_os = "linux")]
            if bin_bytes.len() < 4 || &bin_bytes[..4] != b"\x7fELF" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Downloaded {asset_name} is not a valid Linux AppImage/ELF binary"),
                ));
            }

            on_progress("Verifying downloaded installer…");
            verify_optional_checksum(asset_name, &bin_bytes, &checksums)?;

            on_progress("Replacing installer binary…");
            replace_running_binary(&target_bin, &bin_bytes)?;
            relaunch_path = Some(target_bin.clone());
            logs.push(format!(
                "Updated installer at {} ({} bytes, sha256={}…)",
                target_bin.display(),
                bin_bytes.len(),
                &sha256_hex(&bin_bytes)[..12]
            ));
        }
    }

    if !updated_asi && relaunch_path.is_none() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "Release {} did not contain a downloadable asset for this platform. Open {} to download manually.",
                release.tag_name, release.html_url
            ),
        ));
    }

    Ok(UpdateApplyReport {
        logs,
        updated_asi,
        relaunch_path,
    })
}

/// Launches the updated installer binary cleanly so the caller can exit immediately.
pub fn relaunch_updated_binary(path: &Path) -> io::Result<()> {
    let mut cmd = Command::new(path);
    #[cfg(target_os = "linux")]
    {
        // Clear AppImage mount env vars so the new AppImage mounts itself fresh
        cmd.env_remove("APPIMAGE")
            .env_remove("APPDIR")
            .env_remove("OWD")
            .env_remove("ARGV0");
    }
    cmd.spawn()?;
    Ok(())
}

/// Returns the on-disk path of the installer binary to replace.
/// For Linux AppImages, returns `$APPIMAGE` rather than the read-only `/tmp/.mount_*` path.
pub fn current_updatable_binary_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(appimage);
        if p.exists() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    if exe.exists() {
        Some(exe)
    } else {
        None
    }
}

fn replace_running_binary(target: &Path, new_bytes: &[u8]) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let tmp = append_suffix(target, ".update.tmp");
        fs::write(&tmp, new_bytes)?;
        let mut perms = fs::metadata(&tmp)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&tmp, perms)?;
        fs::rename(&tmp, target)?;
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        let new_tmp = append_suffix(target, ".update.new");
        let old_bak = append_suffix(target, ".old");
        fs::write(&new_tmp, new_bytes)?;
        let _ = fs::remove_file(&old_bak);
        // Windows allows renaming a currently running .exe even though overwriting it fails
        fs::rename(target, &old_bak)?;
        if let Err(e) = fs::rename(&new_tmp, target) {
            // Roll back so the user is never left without an executable
            let _ = fs::rename(&old_bak, target);
            let _ = fs::remove_file(&new_tmp);
            return Err(e);
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (target, new_bytes);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Self-update is only supported on Linux and Windows",
        ))
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn verify_optional_checksum(
    asset_name: &str,
    bytes: &[u8],
    checksums: &HashMap<String, String>,
) -> io::Result<()> {
    if let Some(expected) = checksums.get(&asset_name.to_ascii_lowercase()) {
        let actual = sha256_hex(bytes);
        if actual != *expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "SHA-256 mismatch for {asset_name} (expected {}…, got {}…)",
                    &expected[..expected.len().min(12)],
                    &actual[..12]
                ),
            ));
        }
    }
    Ok(())
}

/// Parses a GitHub `/releases/latest` JSON response without requiring `serde_json`.
pub fn parse_github_release_json(raw: &str, target_os: &str) -> io::Result<ReleaseInfo> {
    let tag_name = extract_json_string_field(raw, "tag_name").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "GitHub release response missing tag_name",
        )
    })?;
    let html_url = extract_json_string_field(raw, "html_url")
        .unwrap_or_else(|| GITHUB_RELEASES_PAGE.to_string());
    let version = normalize_version(&tag_name);

    let wanted_installer = if target_os == "windows" {
        "redcoop-installer-x86_64.exe"
    } else {
        "redcoop-installer-x86_64.appimage"
    };

    let mut installer_asset_name = None;
    let mut installer_download_url = None;
    let mut asi_download_url = None;
    let mut checksums_download_url = None;

    for (name, url) in extract_github_assets(raw) {
        let lower = name.to_ascii_lowercase();
        if lower == wanted_installer {
            installer_asset_name = Some(name);
            installer_download_url = Some(url);
        } else if lower == "redcoop.asi" {
            asi_download_url = Some(url);
        } else if lower == "sha256sums.txt" || lower == "checksums.txt" {
            checksums_download_url = Some(url);
        }
    }

    Ok(ReleaseInfo {
        version,
        tag_name,
        html_url,
        installer_asset_name,
        installer_download_url,
        asi_download_url,
        checksums_download_url,
    })
}

/// Extracts `(asset_name, browser_download_url)` pairs from the `"assets"` array in GitHub release JSON.
fn extract_github_assets(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(assets_idx) = raw.find("\"assets\"") else {
        return out;
    };
    let mut slice = &raw[assets_idx..];

    while let Some(url_key_idx) = slice.find("\"browser_download_url\"") {
        // Look backward from this browser_download_url to the nearest preceding "name" field in the same asset object
        let before = &slice[..url_key_idx];
        let after = &slice[url_key_idx..];
        let Some(url) = extract_json_string_field(after, "browser_download_url") else {
            break;
        };

        let name = before
            .rfind("\"name\"")
            .and_then(|n_idx| extract_json_string_field(&before[n_idx..], "name"))
            .unwrap_or_else(|| url.rsplit('/').next().unwrap_or("").to_string());

        if !name.is_empty() && !url.is_empty() {
            out.push((name, url));
        }

        // Advance past this browser_download_url key
        let advance = url_key_idx + "\"browser_download_url\"".len();
        if advance >= slice.len() {
            break;
        }
        slice = &slice[advance..];
    }
    out
}

/// Parses `SHA256SUMS.txt` (`<64-hex>  <path/filename>`) into a map keyed by lowercase basename.
pub fn parse_sha256sums(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(file) = parts.next() else { continue };
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            let clean_file = file.trim_start_matches('*');
            let base = clean_file
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(clean_file)
                .to_ascii_lowercase();
            map.insert(base, hash.to_ascii_lowercase());
        }
    }
    map
}

pub fn normalize_version(v: &str) -> String {
    v.trim().trim_start_matches(['v', 'V', '.']).to_string()
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let clean = normalize_version(v);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => normalize_version(latest) != normalize_version(current),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_multidigit() {
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(!is_newer_version("0.2.0", "v0.2.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn parses_github_release_json_for_linux_and_windows() {
        let sample = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/wuuq/redcoop/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "RedCoop.asi",
                    "browser_download_url": "https://github.com/wuuq/redcoop/releases/download/v0.2.0/RedCoop.asi"
                },
                {
                    "name": "RedCoop-Installer-x86_64.AppImage",
                    "browser_download_url": "https://github.com/wuuq/redcoop/releases/download/v0.2.0/RedCoop-Installer-x86_64.AppImage"
                },
                {
                    "name": "RedCoop-Installer-x86_64.exe",
                    "browser_download_url": "https://github.com/wuuq/redcoop/releases/download/v0.2.0/RedCoop-Installer-x86_64.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/wuuq/redcoop/releases/download/v0.2.0/SHA256SUMS.txt"
                }
            ]
        }"#;

        let lin = parse_github_release_json(sample, "linux").unwrap();
        assert_eq!(lin.version, "0.2.0");
        assert_eq!(
            lin.installer_asset_name.as_deref(),
            Some("RedCoop-Installer-x86_64.AppImage")
        );
        assert!(lin.asi_download_url.is_some());
        assert!(lin.checksums_download_url.is_some());

        let win = parse_github_release_json(sample, "windows").unwrap();
        assert_eq!(
            win.installer_asset_name.as_deref(),
            Some("RedCoop-Installer-x86_64.exe")
        );
    }

    #[test]
    fn parses_sha256sums_lines() {
        let sums = format!(
            "{}  dist/RedCoop.asi\n{} *RedCoop-Installer-x86_64.exe\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        let parsed = parse_sha256sums(&sums);
        assert_eq!(parsed.get("redcoop.asi").map(|s| s.as_str()), Some("a".repeat(64).as_str()));
        assert_eq!(
            parsed.get("redcoop-installer-x86_64.exe").map(|s| s.as_str()),
            Some("b".repeat(64).as_str())
        );
    }
}
