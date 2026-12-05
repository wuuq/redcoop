use crate::deps;
use crate::detect::{DetectedInstall, detect_installations, inspect_install};
use crate::install::{InstallRequest, perform_install, perform_uninstall};
use crate::updater::{self, ReleaseInfo, UpdateCheckResult};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

slint::include_modules!();

pub fn run_slint_gui() -> Result<(), Box<dyn std::error::Error>> {
    let ui = InstallerWindow::new()?;

    ui.set_app_version(SharedString::from(env!("CARGO_PKG_VERSION")));
    ui.set_show_proton_fields(cfg!(target_os = "linux"));
    ui.set_configure_proton(cfg!(target_os = "linux"));

    let detected_state: Rc<RefCell<Vec<DetectedInstall>>> = Rc::new(RefCell::new(Vec::new()));
    let pending_release: Arc<Mutex<Option<ReleaseInfo>>> = Arc::new(Mutex::new(None));

    let apply_status = |w: &InstallerWindow, st: &DetectedInstall| {
        w.set_has_rdr2_exe(st.has_rdr2_exe);
        w.set_has_scripthook(st.has_scripthook);
        w.set_has_asi_loader(st.has_asi_loader);
        w.set_has_redcoop(st.has_redcoop_installed);
        w.set_has_proton_overrides(st.proton_overrides_configured);
    };

    let populate_detected = {
        let state = Rc::clone(&detected_state);
        move |w: &InstallerWindow| {
            let found = detect_installations();
            let labels: Vec<SharedString> = if found.is_empty() {
                vec![SharedString::from("None detected")]
            } else {
                found
                    .iter()
                    .map(|it| SharedString::from(format!("{} — {}", it.source, it.game_dir.display())))
                    .collect()
            };
            w.set_detected_installs(ModelRc::new(VecModel::from(labels)));
            w.set_selected_install_idx(0);

            if let Some(first) = found.first() {
                w.set_game_dir(SharedString::from(first.game_dir.display().to_string()));
                let pfx = first
                    .proton_prefix
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                w.set_proton_prefix(SharedString::from(pfx));
                apply_status(w, first);
                w.set_status_summary(SharedString::from(format!(
                    "Detected {} installation.",
                    first.source
                )));
            } else {
                w.set_status_summary(SharedString::from(
                    "Select your Red Dead Redemption 2 folder to begin.",
                ));
            }
            *state.borrow_mut() = found;
        }
    };

    populate_detected(&ui);

    // Rescan callback
    {
        let weak = ui.as_weak();
        let state = Rc::clone(&detected_state);
        ui.on_rescan_clicked(move || {
            let Some(w) = weak.upgrade() else { return };
            let found = detect_installations();
            let count = found.len();
            let labels: Vec<SharedString> = if found.is_empty() {
                vec![SharedString::from("None detected")]
            } else {
                found
                    .iter()
                    .map(|it| SharedString::from(format!("{} — {}", it.source, it.game_dir.display())))
                    .collect()
            };
            w.set_detected_installs(ModelRc::new(VecModel::from(labels)));
            w.set_selected_install_idx(0);
            if let Some(first) = found.first() {
                w.set_game_dir(SharedString::from(first.game_dir.display().to_string()));
                let pfx = first
                    .proton_prefix
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                w.set_proton_prefix(SharedString::from(pfx));
                apply_status(&w, first);
            }
            *state.borrow_mut() = found;
            w.set_status_summary(SharedString::from(format!(
                "Found {count} installation(s)."
            )));
        });
    }

    // ComboBox selection
    {
        let weak = ui.as_weak();
        let state = Rc::clone(&detected_state);
        ui.on_install_selected(move |idx| {
            let Some(w) = weak.upgrade() else { return };
            let list = state.borrow();
            if let Some(it) = list.get(idx as usize) {
                w.set_game_dir(SharedString::from(it.game_dir.display().to_string()));
                let pfx = it
                    .proton_prefix
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                w.set_proton_prefix(SharedString::from(pfx));
                apply_status(&w, it);
            }
        });
    }

    // Browse Game Folder
    {
        let weak = ui.as_weak();
        ui.on_browse_game_dir(move || {
            let Some(w) = weak.upgrade() else { return };
            if let Some(chosen) = pick_folder_native("Select Red Dead Redemption 2 Folder") {
                w.set_game_dir(SharedString::from(&chosen));
                let pfx_str = w.get_proton_prefix().to_string();
                let pfx = if pfx_str.trim().is_empty() {
                    None
                } else {
                    Some(PathBuf::from(pfx_str.trim()))
                };
                let st = inspect_install(&PathBuf::from(&chosen), "Selected", pfx);
                if let Some(auto_pfx) = &st.proton_prefix {
                    if w.get_proton_prefix().trim().is_empty() {
                        w.set_proton_prefix(SharedString::from(auto_pfx.display().to_string()));
                    }
                }
                apply_status(&w, &st);
                w.set_status_summary(SharedString::from("Folder inspected."));
            }
        });
    }

    // Browse Proton Prefix
    {
        let weak = ui.as_weak();
        ui.on_browse_proton_prefix(move || {
            let Some(w) = weak.upgrade() else { return };
            if let Some(chosen) = pick_folder_native("Select Proton / Wine Prefix (pfx) Folder") {
                w.set_proton_prefix(SharedString::from(&chosen));
                let gdir = w.get_game_dir().to_string();
                if !gdir.trim().is_empty() {
                    let st = inspect_install(
                        &PathBuf::from(gdir.trim()),
                        "Selected",
                        Some(PathBuf::from(&chosen)),
                    );
                    apply_status(&w, &st);
                }
            }
        });
    }

    // Verify Folder
    {
        let weak = ui.as_weak();
        ui.on_verify_clicked(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let pfx_str = w.get_proton_prefix().to_string();
            let pfx = if pfx_str.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(pfx_str.trim()))
            };
            let st = inspect_install(&PathBuf::from(gdir.trim()), "Selected", pfx);
            if let Some(auto_pfx) = &st.proton_prefix {
                if w.get_proton_prefix().trim().is_empty() {
                    w.set_proton_prefix(SharedString::from(auto_pfx.display().to_string()));
                }
            }
            apply_status(&w, &st);
            let missing_deps = (!st.has_rdr2_exe as u8)
                + (!st.has_scripthook as u8)
                + (!st.has_asi_loader as u8);
            if missing_deps == 0 {
                w.set_status_summary(SharedString::from("All prerequisites verified."));
            } else {
                w.set_status_summary(SharedString::from(format!(
                    "{missing_deps} prerequisite(s) missing — see Folder Status."
                )));
            }
        });
    }

    // Install RedCoop
    {
        let weak = ui.as_weak();
        ui.on_install_clicked(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let pfx_str = w.get_proton_prefix().to_string();
            let pfx = if pfx_str.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(pfx_str.trim()))
            };

            let req = InstallRequest {
                game_dir: PathBuf::from(gdir.trim()),
                proton_prefix: pfx,
                configure_proton_overrides: w.get_configure_proton(),
                auto_download_asi_loader: true,
                ..InstallRequest::default()
            };

            match perform_install(&req) {
                Ok(rep) => {
                    let mut lines = Vec::new();
                    for l in &rep.logs {
                        lines.push(l.clone());
                    }
                    for warn in &rep.warnings {
                        lines.push(format!("Warning: {warn}"));
                    }
                    if cfg!(target_os = "linux") {
                        lines.push(String::new());
                        lines.push(format!("Steam Launch Options: {}", rep.steam_launch_options));
                    }
                    lines.push(
                        "In-Game Menu: Press F7 (F8 Resync | F9 Connect | F10 Regroup)".into(),
                    );
                    apply_status(&w, &rep.post_status);
                    w.set_log_text(SharedString::from(lines.join("\n")));
                    if rep.warnings.is_empty() {
                        w.set_status_summary(SharedString::from(
                            "Installed! Press F7 in-game to open the RedCoop menu.",
                        ));
                    } else {
                        w.set_status_summary(SharedString::from(format!(
                            "Installed with {} warning(s) — click Details.",
                            rep.warnings.len()
                        )));
                        w.set_show_details(true);
                    }
                }
                Err(e) => {
                    w.set_status_summary(SharedString::from(format!("Installation failed: {e}")));
                    w.set_log_text(SharedString::from(format!("Error: {e}")));
                    w.set_show_details(true);
                }
            }
        });
    }

    // Uninstall RedCoop
    {
        let weak = ui.as_weak();
        ui.on_uninstall_clicked(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let pfx_str = w.get_proton_prefix().to_string();
            let pfx = if pfx_str.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(pfx_str.trim()))
            };
            match perform_uninstall(&PathBuf::from(gdir.trim()), pfx.as_deref()) {
                Ok(logs) => {
                    let st = inspect_install(&PathBuf::from(gdir.trim()), "Selected", pfx);
                    apply_status(&w, &st);
                    w.set_log_text(SharedString::from(logs.join("\n")));
                    w.set_status_summary(SharedString::from("RedCoop uninstalled."));
                }
                Err(e) => {
                    w.set_status_summary(SharedString::from(format!("Uninstall failed: {e}")));
                    w.set_log_text(SharedString::from(format!("Error: {e}")));
                    w.set_show_details(true);
                }
            }
        });
    }

    // Download & SHA-256 verify ScriptHookRDR2 directly (falls back to opening browser if blocked)
    {
        let weak = ui.as_weak();
        ui.on_open_scripthook_download(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                deps::open_url_in_browser(deps::SCRIPTHOOK_OFFICIAL_URL);
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let game_path = PathBuf::from(gdir.trim());
            match deps::download_and_install_scripthook(&game_path) {
                Ok(logs) => {
                    let pfx_str = w.get_proton_prefix().to_string();
                    let pfx = if pfx_str.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(pfx_str.trim()))
                    };
                    let st = inspect_install(&game_path, "Selected", pfx);
                    apply_status(&w, &st);
                    w.set_log_text(SharedString::from(logs.join("\n")));
                    w.set_status_summary(SharedString::from(
                        "Downloaded & verified ScriptHookRDR2 successfully.",
                    ));
                }
                Err(e) => {
                    deps::open_url_in_browser(deps::SCRIPTHOOK_OFFICIAL_URL);
                    w.set_status_summary(SharedString::from(
                        "Auto-download failed — opened page; click \"Install ZIP…\" after downloading.",
                    ));
                    w.set_log_text(SharedString::from(format!("Error: {e}")));
                    w.set_show_details(true);
                }
            }
        });
    }

    // Import ScriptHookRDR2.dll (+ dinput8.dll) from downloaded ZIP
    {
        let weak = ui.as_weak();
        ui.on_import_scripthook_zip(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let Some(zip_path) = deps::pick_zip_file_native("Select Downloaded ScriptHookRDR2 ZIP") else {
                return;
            };
            let game_path = PathBuf::from(gdir.trim());
            match deps::import_scripthook_from_zip(&zip_path, &game_path) {
                Ok(logs) => {
                    let pfx_str = w.get_proton_prefix().to_string();
                    let pfx = if pfx_str.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(pfx_str.trim()))
                    };
                    let st = inspect_install(&game_path, "Selected", pfx);
                    apply_status(&w, &st);
                    w.set_log_text(SharedString::from(logs.join("\n")));
                    w.set_status_summary(SharedString::from("Imported ScriptHookRDR2 successfully."));
                }
                Err(e) => {
                    w.set_status_summary(SharedString::from(format!("ZIP import failed: {e}")));
                    w.set_log_text(SharedString::from(format!("Error: {e}")));
                    w.set_show_details(true);
                }
            }
        });
    }

    // Download Ultimate ASI Loader (dinput8.dll) directly
    {
        let weak = ui.as_weak();
        ui.on_download_asi_loader(move || {
            let Some(w) = weak.upgrade() else { return };
            let gdir = w.get_game_dir().to_string();
            if gdir.trim().is_empty() {
                w.set_status_summary(SharedString::from("Select an RDR2 folder first."));
                return;
            }
            let game_path = PathBuf::from(gdir.trim());
            match deps::download_and_install_asi_loader(&game_path) {
                Ok(msg) => {
                    let pfx_str = w.get_proton_prefix().to_string();
                    let pfx = if pfx_str.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(pfx_str.trim()))
                    };
                    let st = inspect_install(&game_path, "Selected", pfx);
                    apply_status(&w, &st);
                    w.set_log_text(SharedString::from(&msg));
                    w.set_status_summary(SharedString::from(msg));
                }
                Err(e) => {
                    w.set_status_summary(SharedString::from(format!("ASI Loader download failed: {e}")));
                    w.set_log_text(SharedString::from(format!("Error: {e}")));
                    w.set_show_details(true);
                }
            }
        });
    }

    // Spawn helper for checking GitHub Releases in a background thread (never blocks UI)
    let spawn_update_check = {
        let weak = ui.as_weak();
        let rel_store = Arc::clone(&pending_release);
        move |silent_if_current: bool| {
            if let Some(w) = weak.upgrade() {
                w.set_update_checking(true);
                if !silent_if_current {
                    w.set_status_summary(SharedString::from("Checking GitHub for updates…"));
                }
            }
            let weak_bg = weak.clone();
            let rel_bg = Arc::clone(&rel_store);
            std::thread::spawn(move || {
                let res = updater::check_for_updates();
                let _ = slint::invoke_from_event_loop(move || {
                    let Some(w) = weak_bg.upgrade() else { return };
                    w.set_update_checking(false);
                    match res {
                        Ok(UpdateCheckResult::UpdateAvailable { release, .. }) => {
                            let ver = release.version.clone();
                            if let Ok(mut guard) = rel_bg.lock() {
                                *guard = Some(release);
                            }
                            w.set_update_latest_version(SharedString::from(&ver));
                            w.set_update_available(true);
                            w.set_status_summary(SharedString::from(format!(
                                "RedCoop v{ver} is available — click Update Now."
                            )));
                        }
                        Ok(UpdateCheckResult::UpToDate { current, .. }) => {
                            w.set_update_available(false);
                            if !silent_if_current {
                                w.set_status_summary(SharedString::from(format!(
                                    "RedCoop v{current} is up to date."
                                )));
                            }
                        }
                        Ok(UpdateCheckResult::NoReleasesPublished) => {
                            w.set_update_available(false);
                            if !silent_if_current {
                                w.set_status_summary(SharedString::from(
                                    "No GitHub releases published yet.",
                                ));
                            }
                        }
                        Err(e) => {
                            if !silent_if_current {
                                w.set_status_summary(SharedString::from(format!(
                                    "Update check failed: {e}"
                                )));
                                w.set_log_text(SharedString::from(format!("Update check error: {e}")));
                                w.set_show_details(true);
                            }
                        }
                    }
                });
            });
        }
    };

    // Automatic silent check on launch
    spawn_update_check(true);

    // Manual "Check Updates" button
    {
        let trigger = spawn_update_check.clone();
        ui.on_check_updates_clicked(move || {
            trigger(false);
        });
    }

    // "Update Now" button — downloads, verifies SHA-256, updates RedCoop.asi + self-updates installer
    {
        let weak = ui.as_weak();
        let rel_store = Arc::clone(&pending_release);
        ui.on_apply_update_clicked(move || {
            let Some(w) = weak.upgrade() else { return };
            let release = rel_store.lock().ok().and_then(|g| g.clone());
            let Some(release) = release else {
                w.set_status_summary(SharedString::from("No update metadata loaded — click Check Updates."));
                return;
            };
            let gdir_str = w.get_game_dir().to_string();
            let game_dir = if gdir_str.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(gdir_str.trim()))
            };

            w.set_update_applying(true);
            w.set_status_summary(SharedString::from(format!(
                "Updating to v{}…",
                release.version
            )));

            let weak_bg = weak.clone();
            std::thread::spawn(move || {
                let weak_prog = weak_bg.clone();
                let res = updater::apply_update(&release, game_dir.as_deref(), |msg| {
                    let msg_owned = msg.to_string();
                    let wp = weak_prog.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(w) = wp.upgrade() {
                            w.set_status_summary(SharedString::from(msg_owned));
                        }
                    });
                });

                let _ = slint::invoke_from_event_loop(move || {
                    let Some(w) = weak_bg.upgrade() else { return };
                    w.set_update_applying(false);
                    match res {
                        Ok(rep) => {
                            w.set_log_text(SharedString::from(rep.logs.join("\n")));
                            if rep.updated_asi {
                                if let Some(gdir) = &game_dir {
                                    let pfx_str = w.get_proton_prefix().to_string();
                                    let pfx = if pfx_str.trim().is_empty() {
                                        None
                                    } else {
                                        Some(PathBuf::from(pfx_str.trim()))
                                    };
                                    let st = inspect_install(gdir, "Selected", pfx);
                                    apply_status(&w, &st);
                                }
                            }
                            if let Some(relaunch) = rep.relaunch_path {
                                w.set_status_summary(SharedString::from(format!(
                                    "Updated to v{} — relaunching…",
                                    release.version
                                )));
                                if updater::relaunch_updated_binary(&relaunch).is_ok() {
                                    let _ = slint::quit_event_loop();
                                    return;
                                }
                            }
                            w.set_update_available(false);
                            w.set_status_summary(SharedString::from(format!(
                                "Updated RedCoop to v{}!",
                                release.version
                            )));
                        }
                        Err(e) => {
                            w.set_status_summary(SharedString::from(format!("Update failed: {e}")));
                            w.set_log_text(SharedString::from(format!("Update error: {e}")));
                            w.set_show_details(true);
                        }
                    }
                });
            });
        });
    }

    ui.run()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn pick_folder_native(title: &str) -> Option<String> {
    use std::process::Command;

    if let Ok(out) = Command::new("kdialog")
        .args(["--getexistingdirectory", ".", "--title", title])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    if let Ok(out) = Command::new("zenity")
        .args(["--file-selection", "--directory", &format!("--title={title}")])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn pick_folder_native(title: &str) -> Option<String> {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct BrowseInfoW {
        hwnd_owner: *mut c_void,
        pidl_root: *mut c_void,
        psz_display_name: *mut u16,
        lpsz_title: *const u16,
        ul_flags: u32,
        lpfn: *mut c_void,
        l_param: isize,
        i_image: i32,
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHBrowseForFolderW(bi: *mut BrowseInfoW) -> *mut c_void;
        fn SHGetPathFromIDListW(pidl: *mut c_void, path: *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut display = vec![0u16; 512];
    let mut bi = BrowseInfoW {
        hwnd_owner: null_mut(),
        pidl_root: null_mut(),
        psz_display_name: display.as_mut_ptr(),
        lpsz_title: wide_title.as_ptr(),
        ul_flags: 0x0041,
        lpfn: null_mut(),
        l_param: 0,
        i_image: 0,
    };

    unsafe {
        let pidl = SHBrowseForFolderW(&mut bi);
        if pidl.is_null() {
            return None;
        }
        let mut path_buf = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) != 0;
        CoTaskMemFree(pidl);
        if !ok {
            return None;
        }
        let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        let s = String::from_utf16_lossy(&path_buf[..end]);
        if s.is_empty() { None } else { Some(s) }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn pick_folder_native(_title: &str) -> Option<String> {
    None
}
