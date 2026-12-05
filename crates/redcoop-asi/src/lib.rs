pub mod config;
pub mod dialogue_sync;
pub mod menu;
pub mod natives;
pub mod proton;
pub mod runtime;
pub mod scripthook;
pub mod story_catalog;
pub mod win_io;
pub mod world_sync;

#[cfg(target_os = "windows")]
use crate::config::ModConfig;
#[cfg(target_os = "windows")]
use crate::menu::InGameMenu;
#[cfg(target_os = "windows")]
use crate::runtime::RedCoopRuntime;
#[cfg(target_os = "windows")]
use std::collections::VecDeque;
#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(target_os = "windows")]
use std::time::Instant;

#[cfg(target_os = "windows")]
static RUNNING: AtomicBool = AtomicBool::new(false);
#[cfg(target_os = "windows")]
static MODULE_HANDLE: AtomicUsize = AtomicUsize::new(0);
#[cfg(target_os = "windows")]
static KEY_QUEUE: Mutex<VecDeque<(u32, u8, bool)>> = Mutex::new(VecDeque::new());

#[cfg(target_os = "windows")]
extern "C" fn on_keyboard(
    key: u32,
    _repeats: u16,
    scan_code: u8,
    _is_extended: i32,
    _is_with_alt: i32,
    was_down_before: i32,
    is_up_now: i32,
) {
    let is_up = is_up_now != 0;
    // Ignore auto-repeat press events unless scrolling Up/Down or holding Backspace
    if !is_up && was_down_before != 0 && key != menu::VK_BACK && key != menu::VK_UP && key != menu::VK_DOWN {
        return;
    }
    if let Ok(mut q) = KEY_QUEUE.lock() {
        if q.len() < 64 {
            q.push_back((key, scan_code, is_up));
        }
    }
}

#[cfg(target_os = "windows")]
extern "C" fn script_main() {
    let cfg = ModConfig::load_or_default(&PathBuf::from("RedCoop.toml"));
    let mut rt = RedCoopRuntime::new(cfg);
    let mut ui = InGameMenu::new();
    let mut last_frame = Instant::now();

    while RUNNING.load(Ordering::Relaxed) {
        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.001, 0.2);
        last_frame = now;

        let pending_keys: Vec<(u32, u8, bool)> = if let Ok(mut q) = KEY_QUEUE.lock() {
            q.drain(..).collect()
        } else {
            Vec::new()
        };
        for (vk, scan_code, is_up) in pending_keys {
            ui.on_key_event(vk, scan_code, is_up, &mut rt);
        }

        rt.tick_frame(dt);
        ui.tick_and_render(dt, &rt);
        scripthook::script_wait(0);
    }

    rt.disconnect("Game unloading RedCoop.asi");
    rt.stop_local_server();
}

#[cfg(target_os = "windows")]
const DLL_PROCESS_ATTACH: u32 = 1;
#[cfg(target_os = "windows")]
const DLL_PROCESS_DETACH: u32 = 0;

#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            MODULE_HANDLE.store(module as usize, Ordering::SeqCst);
            RUNNING.store(true, Ordering::SeqCst);
            if let Some(sh) = scripthook::api() {
                (sh.script_register)(module, script_main);
                if let Some(kb) = sh.keyboard_register {
                    kb(on_keyboard);
                }
            }
        }
        DLL_PROCESS_DETACH => {
            RUNNING.store(false, Ordering::SeqCst);
            if let Some(sh) = scripthook::api() {
                if let Some(kb) = sh.keyboard_unregister {
                    kb(on_keyboard);
                }
                (sh.script_unregister)(module);
            }
        }
        _ => {}
    }
    1
}

/// Exported metadata symbol so the RedCoop Installer can verify authentic RedCoop.asi binaries.
#[unsafe(no_mangle)]
pub extern "C" fn redcoop_abi_version() -> u32 {
    redcoop_protocol::PROTOCOL_VERSION as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModConfig;
    use crate::menu::{InGameMenu, MenuMode, MenuPage, VK_DOWN, VK_F7, VK_RETURN, VK_RIGHT};
    use crate::runtime::RedCoopRuntime;

    #[test]
    fn config_roundtrip_preserves_settings() {
        let mut cfg = ModConfig::default();
        cfg.player_name = "Sadie".into();
        cfg.server_addr = "100.64.0.5:27777".into();
        cfg.proton_stutter_grace_ms = 1200;
        let rendered = cfg.render_toml();
        let parsed = ModConfig::parse(&rendered);
        assert_eq!(parsed.player_name, "Sadie");
        assert_eq!(parsed.server_addr, "100.64.0.5:27777");
        assert_eq!(parsed.proton_stutter_grace_ms, 1200);
        assert!(parsed.strict_dialogue_lockstep);
        assert!(parsed.strict_cutscene_barriers);
    }

    #[test]
    fn story_catalog_hashes_unique_and_non_zero() {
        let mut set = std::collections::HashSet::new();
        for m in story_catalog::STORY_MISSIONS {
            assert_ne!(m.hash, 0);
            assert!(set.insert(m.hash), "duplicate hash for {}", m.script_name);
        }
    }

    #[test]
    fn ingame_menu_shows_startup_popup_and_navigates_settings() {
        let mut cfg = ModConfig::default();
        cfg.auto_connect = false;
        let mut rt = RedCoopRuntime::new(cfg);
        let mut ui = InGameMenu::new();

        // Startup popup is visible immediately on game load
        assert!(ui.is_startup_popup_visible());
        assert!(!ui.open);

        // Press F7 -> opens menu & dismisses startup popup (starts in Host mode)
        ui.on_key(VK_F7, false, &mut rt);
        assert!(ui.open);
        assert!(!ui.is_startup_popup_visible());
        assert_eq!(ui.mode, MenuMode::Host);

        // Press Right on row 0 ("Mode") -> switches to Join mode
        ui.on_key(VK_RIGHT, false, &mut rt);
        assert_eq!(ui.mode, MenuMode::Join);

        // Navigate down 7 times in Join mode to "Story Sync Settings" and press Enter
        for _ in 0..7 {
            ui.on_key(VK_DOWN, false, &mut rt);
        }
        ui.on_key(VK_RETURN, false, &mut rt);
        assert_eq!(ui.page, MenuPage::StorySync);

        // Toggle Mission Markers OFF with Right arrow
        assert!(rt.config().sync_markers);
        ui.on_key(VK_RIGHT, false, &mut rt);
        assert!(!rt.config().sync_markers);
    }
}
