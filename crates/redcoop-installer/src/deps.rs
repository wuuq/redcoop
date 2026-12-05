use flate2::read::DeflateDecoder;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const ULTIMATE_ASI_LOADER_URL: &str =
    "https://github.com/ThirteenAG/Ultimate-ASI-Loader/releases/latest/download/dinput8-x64.zip";
pub const SCRIPTHOOK_OFFICIAL_URL: &str = "https://www.dev-c.com/rdr2/scripthookrdr2/";
pub const SCRIPTHOOK_ZIP_URL: &str =
    "https://www.dev-c.com/files/ScriptHookRDR2_1.0.1491.17.zip";
pub const SCRIPTHOOK_ZIP_SHA256: &str =
    "a3be69dcd33e6cffe316d7c17ee5c4f7fcedf0c7b7fa8cf68177398e6594c39f";

/// Downloads Alexander Blade's ScriptHookRDR2 1.0.1491.17 directly from dev-c.com (with
/// Referer header), verifies its SHA-256 checksum, and extracts `ScriptHookRDR2.dll` and `dinput8.dll`.
pub fn download_and_install_scripthook(game_dir: &Path) -> io::Result<Vec<String>> {
    let zip_bytes = http_get_bytes_with_referer(SCRIPTHOOK_ZIP_URL, Some(SCRIPTHOOK_OFFICIAL_URL))?;
    let actual_sha = crate::payload::sha256_hex(&zip_bytes);
    if actual_sha != SCRIPTHOOK_ZIP_SHA256 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "ScriptHookRDR2 checksum mismatch (expected {}..., got {}...)",
                &SCRIPTHOOK_ZIP_SHA256[..12],
                &actual_sha[..12]
            ),
        ));
    }
    let extracted = extract_mod_dlls_from_zip(
        &zip_bytes,
        game_dir,
        &["scripthookrdr2.dll", "dinput8.dll"],
    )?;
    if extracted.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Downloaded ScriptHookRDR2 archive did not contain ScriptHookRDR2.dll",
        ));
    }
    Ok(extracted)
}

/// Downloads open-source Ultimate ASI Loader (`dinput8.dll`, x64) from GitHub Releases
/// and installs it directly into `game_dir`.
pub fn download_and_install_asi_loader(game_dir: &Path) -> io::Result<String> {
    let zip_bytes = http_get_bytes_with_referer(ULTIMATE_ASI_LOADER_URL, None)?;
    let extracted = extract_mod_dlls_from_zip(&zip_bytes, game_dir, &["dinput8.dll"])?;
    if extracted.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Downloaded ASI Loader archive did not contain dinput8.dll",
        ));
    }
    Ok("Downloaded and installed Ultimate ASI Loader (dinput8.dll)".into())
}

/// Imports `ScriptHookRDR2.dll` (and `dinput8.dll` if present & missing) from a user-downloaded
/// ScriptHookRDR2 ZIP archive (works for both Alexander Blade's ScriptHookRDR2 and ScriptHookRDR2 V2).
pub fn import_scripthook_from_zip(zip_path: &Path, game_dir: &Path) -> io::Result<Vec<String>> {
    let zip_bytes = fs::read(zip_path)?;
    let extracted =
        extract_mod_dlls_from_zip(&zip_bytes, game_dir, &["scripthookrdr2.dll", "dinput8.dll", "version.dll"])?;
    if extracted.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "No ScriptHookRDR2.dll or ASI loader DLL found inside the selected ZIP archive.",
        ));
    }
    Ok(extracted)
}

/// Pure-Rust ZIP reader supporting Stored (0) and Deflate (8) entries via `flate2`.
/// Extracts matching DLL filenames (case-insensitive, from root or any subfolder like `bin/`).
pub fn extract_mod_dlls_from_zip(
    zip: &[u8],
    dest_dir: &Path,
    wanted_lower: &[&str],
) -> io::Result<Vec<String>> {
    let eocd_pos = find_eocd(zip).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "Not a valid ZIP archive (missing EOCD)")
    })?;

    if eocd_pos + 22 > zip.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Truncated ZIP EOCD"));
    }

    let cd_entries = u16::from_le_bytes([zip[eocd_pos + 10], zip[eocd_pos + 11]]) as usize;
    let cd_offset = u32::from_le_bytes([
        zip[eocd_pos + 16],
        zip[eocd_pos + 17],
        zip[eocd_pos + 18],
        zip[eocd_pos + 19],
    ]) as usize;

    let mut pos = cd_offset;
    let mut installed = Vec::new();

    for _ in 0..cd_entries {
        if pos + 46 > zip.len() || &zip[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let method = u16::from_le_bytes([zip[pos + 10], zip[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            zip[pos + 20],
            zip[pos + 21],
            zip[pos + 22],
            zip[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip[pos + 28], zip[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([zip[pos + 30], zip[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([zip[pos + 32], zip[pos + 33]]) as usize;
        let local_offset = u32::from_le_bytes([
            zip[pos + 42],
            zip[pos + 43],
            zip[pos + 44],
            zip[pos + 45],
        ]) as usize;

        if pos + 46 + name_len > zip.len() {
            break;
        }
        let full_name = String::from_utf8_lossy(&zip[pos + 46..pos + 46 + name_len]).to_string();
        pos += 46 + name_len + extra_len + comment_len;

        let base_name = full_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&full_name);
        let base_lower = base_name.to_ascii_lowercase();
        if !wanted_lower.iter().any(|w| *w == base_lower) {
            continue;
        }

        // Read local file header to find compressed payload start
        if local_offset + 30 > zip.len() || &zip[local_offset..local_offset + 4] != b"PK\x03\x04" {
            continue;
        }
        let lh_name_len = u16::from_le_bytes([zip[local_offset + 26], zip[local_offset + 27]]) as usize;
        let lh_extra_len = u16::from_le_bytes([zip[local_offset + 28], zip[local_offset + 29]]) as usize;
        let data_start = local_offset + 30 + lh_name_len + lh_extra_len;
        let data_end = data_start.saturating_add(comp_size);
        if data_end > zip.len() {
            continue;
        }
        let comp_data = &zip[data_start..data_end];

        let raw_bytes = match method {
            0 => comp_data.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(comp_data);
                let mut out = Vec::new();
                dec.read_to_end(&mut out)?;
                out
            }
            _ => continue,
        };

        // Sanity-check PE header ("MZ")
        if raw_bytes.len() < 2 || &raw_bytes[0..2] != b"MZ" {
            continue;
        }

        // Preserve canonical DLL casing
        let target_name = match base_lower.as_str() {
            "scripthookrdr2.dll" => "ScriptHookRDR2.dll",
            "dinput8.dll" => "dinput8.dll",
            "version.dll" => "version.dll",
            _ => base_name,
        };
        let dst = dest_dir.join(target_name);
        fs::write(&dst, &raw_bytes)?;
        installed.push(format!("Installed {target_name} ({} bytes)", raw_bytes.len()));
    }

    Ok(installed)
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min_pos = data.len().saturating_sub(65557);
    let mut i = data.len() - 22;
    loop {
        if &data[i..i + 4] == b"PK\x05\x06" {
            return Some(i);
        }
        if i == min_pos {
            return None;
        }
        i -= 1;
    }
}

pub(crate) fn http_get_bytes_with_referer(url: &str, referer: Option<&str>) -> io::Result<Vec<u8>> {
    http_get_bytes_with_headers(url, referer, &[])
}

pub(crate) fn http_get_bytes_with_headers(
    url: &str,
    referer: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> io::Result<Vec<u8>> {
    #[cfg(target_os = "windows")]
    let curl_bin = "curl.exe";
    #[cfg(not(target_os = "windows"))]
    let curl_bin = "curl";

    let mut cmd = Command::new(curl_bin);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let user_agent = if referer.is_some() {
        "Mozilla/5.0 (X11; Linux x86_64)"
    } else {
        concat!("RedCoop-Installer/", env!("CARGO_PKG_VERSION"))
    };
    cmd.args([
        "-fsSL",
        "--connect-timeout",
        "10",
        "--max-time",
        "90",
        "-A",
        user_agent,
    ]);
    if let Some(r) = referer {
        cmd.args(["-e", r]);
    }
    for (k, v) in extra_headers {
        cmd.args(["-H", &format!("{k}: {v}")]);
    }
    cmd.arg(url);

    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(io::Error::other(format!(
            "Failed to download {url}: {}",
            stderr.trim()
        )));
    }
    Ok(out.stdout)
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
}

#[cfg(target_os = "linux")]
pub fn pick_zip_file_native(title: &str) -> Option<PathBuf> {
    if let Ok(out) = Command::new("kdialog")
        .args(["--getopenfilename", ".", "*.zip|ZIP Archives (*.zip)", "--title", title])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    if let Ok(out) = Command::new("zenity")
        .args([
            "--file-selection",
            "--file-filter=ZIP Archives (*.zip) | *.zip",
            &format!("--title={title}"),
        ])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
pub fn pick_zip_file_native(title: &str) -> Option<PathBuf> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    let filter: Vec<u16> = "ZIP Archives (*.zip)\0*.zip\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut file_buf = vec![0u16; 1024];

    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: null_mut(),
        h_instance: null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: null(),
        lpstr_title: title_w.as_ptr(),
        flags: 0x0008_1800, // OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: null(),
        l_cust_data: 0,
        lpfn_hook: null_mut(),
        lp_template_name: null(),
        pv_reserved: null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };

    unsafe {
        if GetOpenFileNameW(&mut ofn) != 0 {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            let s = String::from_utf16_lossy(&file_buf[..end]);
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn pick_zip_file_native(_title: &str) -> Option<PathBuf> {
    None
}
