use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ModConfig {
    pub player_name: String,
    pub server_addr: String,
    pub password: String,
    pub auto_connect: bool,
    pub sync_markers: bool,
    pub sync_voicelines: bool,
    pub strict_dialogue_lockstep: bool,
    pub strict_cutscene_barriers: bool,
    pub proton_stutter_grace_ms: u32,
    pub hud_enabled: bool,
    pub log_file: String,
}

impl Default for ModConfig {
    fn default() -> Self {
        Self {
            player_name: "Arthur".to_string(),
            server_addr: "127.0.0.1:27777".to_string(),
            password: String::new(),
            auto_connect: true,
            sync_markers: true,
            sync_voicelines: true,
            strict_dialogue_lockstep: true,
            strict_cutscene_barriers: true,
            proton_stutter_grace_ms: 900,
            hud_enabled: true,
            log_file: "RedCoop.log".to_string(),
        }
    }
}

impl ModConfig {
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&raw)
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        fs::write(path, self.render_toml())
    }

    pub fn parse(raw: &str) -> Self {
        let mut cfg = Self::default();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            match key {
                "player_name" => cfg.player_name = val.to_string(),
                "server_addr" => cfg.server_addr = val.to_string(),
                "password" => cfg.password = val.to_string(),
                "auto_connect" => cfg.auto_connect = parse_bool(val, cfg.auto_connect),
                "sync_markers" => cfg.sync_markers = parse_bool(val, cfg.sync_markers),
                "sync_voicelines" => cfg.sync_voicelines = parse_bool(val, cfg.sync_voicelines),
                "strict_dialogue_lockstep" => {
                    cfg.strict_dialogue_lockstep = parse_bool(val, cfg.strict_dialogue_lockstep)
                }
                "strict_cutscene_barriers" => {
                    cfg.strict_cutscene_barriers = parse_bool(val, cfg.strict_cutscene_barriers)
                }
                "proton_stutter_grace_ms" => {
                    if let Ok(n) = val.parse::<u32>() {
                        cfg.proton_stutter_grace_ms = n;
                    }
                }
                "hud_enabled" => cfg.hud_enabled = parse_bool(val, cfg.hud_enabled),
                "log_file" => cfg.log_file = val.to_string(),
                _ => {}
            }
        }
        cfg
    }

    pub fn render_toml(&self) -> String {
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
# Extra barrier & PLL grace window for DXVK/VKD3D shader compilation stutters
proton_stutter_grace_ms = {}

[overlay]
hud_enabled = {}
log_file = "{}"
"#,
            self.player_name,
            self.server_addr,
            self.password,
            self.auto_connect,
            self.sync_markers,
            self.sync_voicelines,
            self.strict_dialogue_lockstep,
            self.strict_cutscene_barriers,
            self.proton_stutter_grace_ms,
            self.hud_enabled,
            self.log_file,
        )
    }
}

fn parse_bool(s: &str, default: bool) -> bool {
    match s.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}
