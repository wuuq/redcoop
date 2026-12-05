//! Native RDR2 2D In-Game Menu, Startup Popup Banner, and Compact Sync HUD.
//! Rendered purely via `GRAPHICS::DRAW_RECT` and `UIDEBUG::_BG_DISPLAY_TEXT` so it works
//! reliably across Vulkan, DirectX 12, Windows, and Linux/Proton.

use crate::natives;
use crate::proton;
use crate::runtime::RedCoopRuntime;
use redcoop_protocol::{PeerRole, PlatformKind};

// Windows Virtual-Key codes delivered by ScriptHookRDR2's keyboard handler
pub const VK_BACK: u32 = 0x08;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_SHIFT: u32 = 0x10;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_F7: u32 = 0x76;
pub const VK_F8: u32 = 0x77;
pub const VK_F9: u32 = 0x78;
pub const VK_F10: u32 = 0x79;
pub const VK_OEM_1: u32 = 0xBA; // ; / :
pub const VK_OEM_MINUS: u32 = 0xBD; // - / _
pub const VK_OEM_PERIOD: u32 = 0xBE; // .

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPage {
    Main,
    Posse,
    StorySync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditField {
    ServerAddr,
    PlayerName,
    Password,
}

#[derive(Debug, Clone)]
pub struct InGameMenu {
    pub open: bool,
    pub page: MenuPage,
    pub selected: usize,
    pub editing: Option<(EditField, String)>,
    pub shift_down: bool,
    startup_popup_remaining_sec: f32,
    toast_text: Option<(String, f32)>,
}

impl Default for InGameMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl InGameMenu {
    pub fn new() -> Self {
        Self {
            open: false,
            page: MenuPage::Main,
            selected: 0,
            editing: None,
            shift_down: false,
            startup_popup_remaining_sec: 10.0,
            toast_text: None,
        }
    }

    pub fn show_toast(&mut self, msg: impl Into<String>, duration_sec: f32) {
        self.toast_text = Some((msg.into(), duration_sec));
    }

    pub fn is_startup_popup_visible(&self) -> bool {
        self.startup_popup_remaining_sec > 0.0
    }

    /// Process a key press (`is_up == false`) or release (`is_up == true`).
    pub fn on_key(&mut self, vk: u32, is_up: bool, rt: &mut RedCoopRuntime) {
        if vk == VK_SHIFT || vk == 0xA0 || vk == 0xA1 {
            self.shift_down = !is_up;
            return;
        }
        if is_up {
            return;
        }

        // Global hotkeys (active even when menu is closed, except during text edit)
        if self.editing.is_none() {
            match vk {
                VK_F7 => {
                    self.open = !self.open;
                    self.startup_popup_remaining_sec = 0.0;
                    return;
                }
                VK_F8 => {
                    rt.request_full_resync("Player pressed F8 manual resync");
                    self.show_toast("Requested full story & marker resync", 3.0);
                    return;
                }
                VK_F9 => {
                    if rt.is_connected() {
                        rt.disconnect("Player pressed F9");
                        self.show_toast("Disconnected from RedCoop session", 3.0);
                    } else {
                        match rt.connect() {
                            Ok(()) => self.show_toast(
                                format!("Connecting to {}...", rt.config().server_addr),
                                3.0,
                            ),
                            Err(e) => self.show_toast(format!("Connect error: {e}"), 4.0),
                        }
                    }
                    return;
                }
                VK_F10 => {
                    rt.request_regroup_to_host();
                    self.show_toast("Regrouping with Host...", 3.0);
                    return;
                }
                _ => {}
            }
        }

        if !self.open {
            return;
        }

        // Inline text editing mode for Server Address, Player Name, and Password
        if let Some((field, mut buf)) = self.editing.take() {
            match vk {
                VK_ESCAPE => {
                    self.show_toast("Edit cancelled", 2.0);
                }
                VK_RETURN => {
                    let trimmed = buf.trim().to_string();
                    match field {
                        EditField::ServerAddr => {
                            if !trimmed.is_empty() {
                                rt.config_mut().server_addr = trimmed.clone();
                                rt.save_config();
                                self.show_toast(format!("Server address saved: {trimmed}"), 3.0);
                            }
                        }
                        EditField::PlayerName => {
                            if !trimmed.is_empty() {
                                rt.config_mut().player_name = trimmed.clone();
                                rt.save_config();
                                self.show_toast(format!("Player name saved: {trimmed}"), 3.0);
                            }
                        }
                        EditField::Password => {
                            rt.config_mut().password = trimmed;
                            rt.save_config();
                            self.show_toast("Session password updated", 3.0);
                        }
                    }
                }
                VK_BACK => {
                    buf.pop();
                    self.editing = Some((field, buf));
                }
                _ => {
                    if let Some(ch) = vk_to_char(vk, self.shift_down) {
                        if buf.len() < 48 {
                            buf.push(ch);
                        }
                    }
                    self.editing = Some((field, buf));
                }
            }
            return;
        }

        let count = self.item_count(rt);
        match vk {
            VK_UP => {
                if count > 0 {
                    self.selected = if self.selected == 0 {
                        count - 1
                    } else {
                        self.selected - 1
                    };
                }
            }
            VK_DOWN => {
                if count > 0 {
                    self.selected = (self.selected + 1) % count;
                }
            }
            VK_BACK | VK_ESCAPE => {
                if self.page != MenuPage::Main {
                    self.page = MenuPage::Main;
                    self.selected = 0;
                } else {
                    self.open = false;
                }
            }
            VK_LEFT => self.adjust_selected(-1, rt),
            VK_RIGHT => self.adjust_selected(1, rt),
            VK_RETURN => self.activate_selected(rt),
            _ => {}
        }
    }

    fn item_count(&self, rt: &RedCoopRuntime) -> usize {
        match self.page {
            MenuPage::Main => 7,
            MenuPage::Posse => 2 + rt.peers().len().min(8),
            MenuPage::StorySync => 7,
        }
    }

    fn adjust_selected(&mut self, dir: i32, rt: &mut RedCoopRuntime) {
        if self.page != MenuPage::StorySync {
            return;
        }
        match self.selected {
            0 => {
                rt.config_mut().sync_markers = !rt.config().sync_markers;
                rt.save_config();
            }
            1 => {
                rt.config_mut().sync_voicelines = !rt.config().sync_voicelines;
                rt.save_config();
            }
            2 => {
                rt.config_mut().strict_dialogue_lockstep = !rt.config().strict_dialogue_lockstep;
                rt.apply_config_live();
                rt.save_config();
            }
            3 => {
                rt.config_mut().strict_cutscene_barriers = !rt.config().strict_cutscene_barriers;
                rt.apply_config_live();
                rt.save_config();
            }
            4 => {
                let cur = rt.config().proton_stutter_grace_ms as i32;
                let next = (cur + dir * 100).clamp(200, 3000) as u32;
                rt.config_mut().proton_stutter_grace_ms = next;
                rt.apply_config_live();
                rt.save_config();
            }
            5 => {
                rt.config_mut().auto_connect = !rt.config().auto_connect;
                rt.save_config();
            }
            6 => {
                rt.config_mut().hud_enabled = !rt.config().hud_enabled;
                rt.save_config();
            }
            _ => {}
        }
    }

    fn activate_selected(&mut self, rt: &mut RedCoopRuntime) {
        match self.page {
            MenuPage::Main => match self.selected {
                0 => {
                    if rt.is_hosting_local_server() {
                        rt.stop_local_server();
                        self.show_toast("Stopped local RedCoop host server", 3.0);
                    } else {
                        match rt.start_local_server_and_connect() {
                            Ok(addr) => self.show_toast(
                                format!("Hosting RedCoop on UDP {addr} — friends can join now!"),
                                4.5,
                            ),
                            Err(e) => self.show_toast(format!("Host failed: {e}"), 4.5),
                        }
                    }
                }
                1 => {
                    if rt.is_connected() {
                        rt.disconnect("Disconnected from menu");
                        self.show_toast("Disconnected", 2.5);
                    } else {
                        match rt.connect() {
                            Ok(()) => self.show_toast(
                                format!("Connecting to {}...", rt.config().server_addr),
                                3.0,
                            ),
                            Err(e) => self.show_toast(format!("Connect error: {e}"), 4.0),
                        }
                    }
                }
                2 => {
                    let cur = rt.config().server_addr.clone();
                    self.editing = Some((EditField::ServerAddr, cur));
                }
                3 => {
                    let cur = rt.config().player_name.clone();
                    self.editing = Some((EditField::PlayerName, cur));
                }
                4 => {
                    let cur = rt.config().password.clone();
                    self.editing = Some((EditField::Password, cur));
                }
                5 => {
                    self.page = MenuPage::Posse;
                    self.selected = 0;
                }
                6 => {
                    self.page = MenuPage::StorySync;
                    self.selected = 0;
                }
                _ => {}
            },
            MenuPage::Posse => match self.selected {
                0 => {
                    rt.request_regroup_to_host();
                    self.show_toast("Regrouping with Host...", 3.0);
                }
                1 => {
                    rt.request_full_resync("Manual menu resync");
                    self.show_toast("Full story & marker resync requested", 3.0);
                }
                _ => {}
            },
            MenuPage::StorySync => {
                self.adjust_selected(1, rt);
            }
        }
    }

    /// Tick timers and draw startup popup, compact HUD, and interactive menu via RDR2 2D natives.
    pub fn tick_and_render(&mut self, dt_sec: f32, rt: &RedCoopRuntime) {
        if self.startup_popup_remaining_sec > 0.0 {
            self.startup_popup_remaining_sec = (self.startup_popup_remaining_sec - dt_sec).max(0.0);
            self.draw_startup_popup();
        }

        if let Some((msg, rem)) = &mut self.toast_text {
            *rem -= dt_sec;
            let text = msg.clone();
            let alpha = if *rem < 0.5 {
                ((*rem / 0.5).clamp(0.0, 1.0) * 235.0) as i32
            } else {
                235
            };
            if *rem <= 0.0 {
                self.toast_text = None;
            } else {
                draw_toast_banner(&text, alpha);
            }
        }

        if self.open {
            // Suppress common gameplay keys while navigating the menu
            natives::disable_control_action(0, 0x05CA7C52); // DPAD_DOWN
            natives::disable_control_action(0, 0x6319DB71); // DPAD_UP
            self.draw_menu(rt);
        } else if rt.config().hud_enabled && rt.is_connected() {
            self.draw_compact_hud(rt);
        }
    }

    fn draw_startup_popup(&self) {
        let env = proton::detect_environment();
        let plat = match env.platform {
            PlatformKind::LinuxProton => "Linux / Proton",
            PlatformKind::Windows => "Windows",
            PlatformKind::LinuxNative => "Linux",
        };
        let fade = if self.startup_popup_remaining_sec < 1.0 {
            self.startup_popup_remaining_sec.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let bg_a = (218.0 * fade) as i32;
        let txt_a = (255.0 * fade) as i32;

        // Top-center clean dark banner with red accent stripe
        natives::draw_rect(0.50, 0.055, 0.38, 0.068, 16, 16, 18, bg_a);
        natives::draw_rect(0.50, 0.022, 0.38, 0.004, 198, 40, 40, txt_a);

        natives::draw_text(
            &format!("REDCOOP MULTIPLAYER LOADED  ({plat})"),
            0.50,
            0.030,
            0.34,
            255,
            255,
            255,
            txt_a,
            true,
        );
        natives::draw_text(
            "Press F7 to open the RedCoop menu   |   F8 Resync   |   F10 Regroup",
            0.50,
            0.057,
            0.29,
            215,
            215,
            218,
            txt_a,
            true,
        );
    }

    fn draw_compact_hud(&self, rt: &RedCoopRuntime) {
        let hud = rt.hud_stats();
        let role = match hud.role {
            Some(PeerRole::Host) => "HOST",
            Some(PeerRole::Client) => "CLIENT",
            None => "SYNC",
        };
        let lock = if hud.pll_status.is_empty() {
            "LOCKED"
        } else {
            &hud.pll_status
        };
        let line = format!(
            "REDCOOP  |  {role}  |  {}P  |  {}ms  |  {lock}  |  [F7] Menu",
            hud.peer_count.max(1),
            hud.rtt_ms
        );

        natives::draw_rect(0.825, 0.032, 0.32, 0.030, 14, 14, 16, 185);
        natives::draw_rect(0.666, 0.032, 0.003, 0.030, 198, 40, 40, 240);
        natives::draw_text(&line, 0.674, 0.021, 0.27, 240, 240, 242, 245, false);

        if let Some(barrier) = &hud.active_barrier {
            let bmsg = format!("SYNC BARRIER: Waiting for posse ({barrier})...");
            natives::draw_rect(0.50, 0.115, 0.36, 0.036, 20, 16, 16, 210);
            natives::draw_text(&bmsg, 0.50, 0.103, 0.30, 245, 210, 120, 255, true);
        }
    }

    fn draw_menu(&self, rt: &RedCoopRuntime) {
        let x_left = 0.028;
        let width = 0.275;
        let x_center = x_left + width * 0.5;
        let x_val = x_left + width - 0.095;
        let row_h = 0.036;

        let rows = self.build_rows(rt);
        let header_h = 0.068;
        let footer_h = 0.034;
        let y_top = 0.055;

        // Header
        natives::draw_rect(x_center, y_top + header_h * 0.5, width, header_h, 22, 22, 25, 238);
        natives::draw_rect(x_center, y_top + 0.002, width, 0.004, 198, 40, 40, 255);

        let page_title = match self.page {
            MenuPage::Main => "REDCOOP  —  MULTIPLAYER",
            MenuPage::Posse => "REDCOOP  —  POSSE",
            MenuPage::StorySync => "REDCOOP  —  STORY SYNC",
        };
        natives::draw_text(page_title, x_left + 0.012, y_top + 0.012, 0.36, 255, 255, 255, 255, false);

        let hud = rt.hud_stats();
        let sub = if hud.connected {
            let role = if hud.role == Some(PeerRole::Host) { "HOST" } else { "CLIENT" };
            format!("{role}  •  {} player(s)  •  {}ms RTT  •  drift {:+}ms", hud.peer_count.max(1), hud.rtt_ms, hud.sync_drift_ms)
        } else if rt.is_hosting_local_server() {
            "Local Host Server active — connecting...".into()
        } else {
            "Offline — Host a session or Connect to a friend".into()
        };
        natives::draw_text(&sub, x_left + 0.012, y_top + 0.041, 0.25, 190, 190, 195, 235, false);

        // Rows
        let mut cur_y = y_top + header_h;
        for (idx, (label, value)) in rows.iter().enumerate() {
            let is_sel = idx == self.selected;
            let (br, bg, bb, ba) = if is_sel {
                (198, 40, 40, 225)
            } else if idx % 2 == 0 {
                (16, 16, 18, 220)
            } else {
                (20, 20, 23, 220)
            };
            natives::draw_rect(x_center, cur_y + row_h * 0.5, width, row_h, br, bg, bb, ba);
            let (tr, tg, tb) = if is_sel { (255, 255, 255) } else { (225, 225, 228) };
            natives::draw_text(label, x_left + 0.012, cur_y + 0.008, 0.29, tr, tg, tb, 255, false);
            if !value.is_empty() {
                natives::draw_text(value, x_val, cur_y + 0.008, 0.28, tr, tg, tb, 240, false);
            }
            cur_y += row_h;
        }

        // Footer hint
        natives::draw_rect(x_center, cur_y + footer_h * 0.5, width, footer_h, 12, 12, 14, 238);
        let hint = if let Some((field, buf)) = &self.editing {
            let fname = match field {
                EditField::ServerAddr => "Address",
                EditField::PlayerName => "Name",
                EditField::Password => "Password",
            };
            format!("Edit {fname}: {buf}_  [Enter=Save, Esc=Cancel]")
        } else if self.page == MenuPage::Main {
            "Up/Down: Move  |  Enter: Select  |  F7: Close".into()
        } else {
            "Up/Down: Move  |  Left/Right/Enter: Change  |  Backspace: Back".into()
        };
        natives::draw_text(&hint, x_left + 0.010, cur_y + 0.008, 0.24, 185, 185, 190, 240, false);
    }

    fn build_rows(&self, rt: &RedCoopRuntime) -> Vec<(String, String)> {
        let cfg = rt.config();
        let edit_val = |target: EditField, fallback: String| -> String {
            if let Some((f, buf)) = &self.editing {
                if *f == target {
                    return format!("[{buf}_]");
                }
            }
            fallback
        };

        match self.page {
            MenuPage::Main => vec![
                (
                    "Host Local Session".into(),
                    if rt.is_hosting_local_server() { "HOSTING" } else { "START" }.into(),
                ),
                (
                    if rt.is_connected() { "Disconnect" } else { "Connect to Server" }.into(),
                    if rt.is_connected() { "ONLINE" } else { "OFFLINE" }.into(),
                ),
                (
                    "Server Address".into(),
                    edit_val(EditField::ServerAddr, cfg.server_addr.clone()),
                ),
                (
                    "Player Name".into(),
                    edit_val(EditField::PlayerName, cfg.player_name.clone()),
                ),
                (
                    "Session Password".into(),
                    edit_val(
                        EditField::Password,
                        if cfg.password.is_empty() {
                            "None".into()
                        } else {
                            "******".into()
                        },
                    ),
                ),
                (
                    "Posse & Actions".into(),
                    format!("{}P  >", rt.peers().len()),
                ),
                ("Story Sync Settings".into(), ">".into()),
            ],
            MenuPage::Posse => {
                let mut rows = vec![
                    ("Regroup / Teleport to Host".into(), "[F10]".into()),
                    ("Force Full Story & Marker Resync".into(), "[F8]".into()),
                ];
                for p in rt.peers().iter().take(8) {
                    let role = if p.role == PeerRole::Host { "HOST" } else { "PEER" };
                    rows.push((
                        format!("  {} ({role})", p.name),
                        format!("{}ms", p.rtt_ms),
                    ));
                }
                rows
            }
            MenuPage::StorySync => vec![
                ("Mission Markers & GPS".into(), on_off(cfg.sync_markers)),
                ("Voicelines & Subtitles".into(), on_off(cfg.sync_voicelines)),
                (
                    "Strict Ride-Along Lockstep".into(),
                    on_off(cfg.strict_dialogue_lockstep),
                ),
                (
                    "Strict Cutscene Barriers".into(),
                    on_off(cfg.strict_cutscene_barriers),
                ),
                (
                    "Shader Stutter Grace".into(),
                    format!("< {} ms >", cfg.proton_stutter_grace_ms),
                ),
                ("Auto-Connect on Launch".into(), on_off(cfg.auto_connect)),
                ("Show Compact Sync HUD".into(), on_off(cfg.hud_enabled)),
            ],
        }
    }
}

fn on_off(b: bool) -> String {
    if b { "ON".into() } else { "OFF".into() }
}

fn draw_toast_banner(msg: &str, alpha: i32) {
    natives::draw_rect(0.50, 0.115, 0.38, 0.036, 16, 16, 18, (alpha * 220) / 255);
    natives::draw_rect(0.50, 0.098, 0.38, 0.003, 198, 40, 40, alpha);
    natives::draw_text(msg, 0.50, 0.104, 0.29, 245, 245, 248, alpha, true);
}

fn vk_to_char(vk: u32, shift: bool) -> Option<char> {
    match vk {
        0x30..=0x39 => {
            if shift {
                None
            } else {
                Some((vk as u8) as char)
            }
        }
        0x60..=0x69 => Some(((vk - 0x60) as u8 + b'0') as char), // Numpad 0..9
        0x41..=0x5A => {
            let c = (vk as u8) as char;
            Some(if shift { c } else { c.to_ascii_lowercase() })
        }
        VK_OEM_PERIOD | 0x6E => Some('.'),
        VK_OEM_1 => Some(if shift { ':' } else { ';' }),
        VK_OEM_MINUS | 0x6D => Some(if shift { '_' } else { '-' }),
        VK_SPACE => Some(' '),
        _ => None,
    }
}
