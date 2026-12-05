//! Cross-layout Win32 keyboard translation (`ToUnicode`), Win32 clipboard copy/paste,
//! LAN IP detection, and non-blocking public IP lookup for the in-game F7 menu.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicIpStatus {
    Idle,
    Fetching,
    Ready(String),
    Failed,
}

/// Non-blocking public IPv4 lookup shared with the in-game Host menu.
#[derive(Debug, Clone)]
pub struct PublicIpLookup {
    state: Arc<Mutex<PublicIpStatus>>,
}

impl Default for PublicIpLookup {
    fn default() -> Self {
        Self::new()
    }
}

impl PublicIpLookup {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PublicIpStatus::Idle)),
        }
    }

    pub fn status(&self) -> PublicIpStatus {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(PublicIpStatus::Failed)
    }

    /// Triggers an asynchronous background fetch if not already fetched or in progress.
    pub fn ensure_started(&self) {
        if let Ok(mut g) = self.state.lock() {
            if matches!(*g, PublicIpStatus::Fetching | PublicIpStatus::Ready(_)) {
                return;
            }
            *g = PublicIpStatus::Fetching;
        }
        let shared = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let fetched = fetch_public_ipv4_sync();
            if let Ok(mut g) = shared.lock() {
                *g = match fetched {
                    Some(ip) => PublicIpStatus::Ready(ip),
                    None => PublicIpStatus::Failed,
                };
            }
        });
    }

    /// Forces a fresh lookup (e.g., if user pressed Enter on "Retry").
    pub fn refresh(&self) {
        if let Ok(mut g) = self.state.lock() {
            *g = PublicIpStatus::Idle;
        }
        self.ensure_started();
    }
}

/// Detects the machine's primary LAN IPv4 address instantly without sending packets.
pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip();
                if !ip.is_unspecified() && !ip.is_loopback() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

/// Normalizes a pasted or typed server address:
/// - Trims whitespace, quotes, and accidental `http://` / `https://` prefixes.
/// - Appends `:<default_port>` if no port was provided (so pasting a bare IPv4 works immediately).
pub fn normalize_host_addr(raw: &str, default_port: u16) -> String {
    let mut s = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .trim()
        .to_string();

    if s.is_empty() {
        return s;
    }

    // Strip any newlines/tabs if user copied multiline text
    if let Some(first_line) = s.lines().next() {
        s = first_line.trim().to_string();
    }

    // If it already parses as a full SocketAddr (IPv4:port or [IPv6]:port), keep as-is
    if s.parse::<SocketAddr>().is_ok() {
        return s;
    }

    // If it's a bare IPv4 or IPv6 address without a port, append default_port
    if let Ok(ip) = s.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => format!("{v4}:{default_port}"),
            IpAddr::V6(v6) => format!("[{v6}]:{default_port}"),
        };
    }

    // Hostname without port (no colon) -> append default_port
    if !s.contains(':') {
        return format!("{s}:{default_port}");
    }

    s
}

/// Filters pasted clipboard text down to clean printable single-line characters.
pub fn sanitize_clipboard_text(raw: &str, max_len: usize) -> String {
    let first_line = raw.lines().next().unwrap_or("").trim();
    first_line
        .chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect()
}

fn fetch_public_ipv4_sync() -> Option<String> {
    for (host, path) in [("api.ipify.org", "/"), ("v4.ident.me", "/"), ("ifconfig.me", "/ip")] {
        if let Some(ip) = http_get_plain_ipv4(host, path) {
            return Some(ip);
        }
    }
    None
}

fn http_get_plain_ipv4(host: &str, path: &str) -> Option<String> {
    let addr = (host, 80u16)
        .to_socket_addrs()
        .ok()?
        .find(|a| a.is_ipv4())?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: RedCoop/0.1\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    let body = resp.split("\r\n\r\n").nth(1)?.trim();
    // Handle chunked encoding if present by taking the first line that parses as an IPv4 address
    for line in body.lines() {
        let candidate = line.trim();
        if let Ok(IpAddr::V4(v4)) = candidate.parse::<IpAddr>() {
            return Some(v4.to_string());
        }
    }
    None
}

// ============================================================================
// Windows / Proton Win32 Clipboard & Keyboard Layout Translation (ToUnicode)
// ============================================================================

#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;
    use std::ptr::{copy_nonoverlapping, null_mut};

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    const VK_SHIFT: usize = 0x10;
    const VK_LSHIFT: usize = 0xA0;
    const VK_CONTROL: usize = 0x11;
    const VK_MENU: usize = 0x12;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn GetClipboardData(u_format: u32) -> *mut c_void;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn GetKeyboardState(lp_key_state: *mut u8) -> i32;
        fn GetKeyboardLayout(id_thread: u32) -> *mut c_void;
        fn MapVirtualKeyExW(u_code: u32, u_map_type: u32, dwhkl: *mut c_void) -> u32;
        fn ToUnicodeEx(
            w_virt_key: u32,
            w_scan_code: u32,
            lp_key_state: *const u8,
            pwsz_buff: *mut u16,
            cch_buff: i32,
            w_flags: u32,
            dwhkl: *mut c_void,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    pub fn clipboard_get_text() -> Option<String> {
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let result = if !handle.is_null() {
                let ptr = GlobalLock(handle) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while len < 4096 && *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let text = String::from_utf16_lossy(slice);
                    GlobalUnlock(handle);
                    Some(text)
                } else {
                    None
                }
            } else {
                None
            };
            CloseClipboard();
            result
        }
    }

    pub fn clipboard_set_text(text: &str) -> bool {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = wide.len() * std::mem::size_of::<u16>();
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return false;
            }
            EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len);
            if hmem.is_null() {
                CloseClipboard();
                return false;
            }
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                GlobalFree(hmem);
                CloseClipboard();
                return false;
            }
            copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(hmem);
            let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
            if !ok {
                GlobalFree(hmem);
            }
            CloseClipboard();
            ok
        }
    }

    /// Translates any Windows Virtual-Key using the active Windows keyboard layout
    /// (supports German QWERTZ `Shift+.` -> `:`, French AZERTY, UK, US, etc.).
    pub fn vk_to_unicode(vk: u32, scan_code: u8, shift_down: bool) -> Option<char> {
        // Ignore modifier keys themselves
        if matches!(vk, 0x10..=0x14 | 0xA0..=0xA5 | 0x5B | 0x5C) {
            return None;
        }
        unsafe {
            let mut key_state = [0u8; 256];
            let _ = GetKeyboardState(key_state.as_mut_ptr());

            // Ensure Shift reflects the tracked state at keydown time (important when queued across frames)
            if shift_down {
                key_state[VK_SHIFT] |= 0x80;
                key_state[VK_LSHIFT] |= 0x80;
            } else {
                key_state[VK_SHIFT] &= !0x80;
                key_state[VK_LSHIFT] &= !0x80;
                key_state[0xA1] &= !0x80;
            }
            // Clear plain Ctrl (unless AltGr = Ctrl+Alt is held) so Ctrl shortcuts don't emit control chars
            let alt_down = (key_state[VK_MENU] & 0x80) != 0;
            if !alt_down {
                key_state[VK_CONTROL] &= !0x80;
                key_state[0xA2] &= !0x80;
                key_state[0xA3] &= !0x80;
            }

            let hkl = GetKeyboardLayout(0);
            let sc = if scan_code != 0 {
                scan_code as u32
            } else {
                MapVirtualKeyExW(vk, 0, hkl)
            };
            let mut buf = [0u16; 8];
            // Flag 0x04 = do not disturb dead-key keyboard state (Windows 10 1607+ / Wine)
            let count = ToUnicodeEx(vk, sc, key_state.as_ptr(), buf.as_mut_ptr(), 8, 0x04, hkl);
            if count > 0 {
                let s = String::from_utf16_lossy(&buf[..(count as usize)]);
                return s.chars().find(|c| !c.is_control());
            }
        }
        None
    }
}

pub fn clipboard_get_text() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        win32::clipboard_get_text()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn clipboard_set_text(text: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        win32::clipboard_set_text(text)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = text;
        true
    }
}

/// Translates a keydown event to a printable character using the OS keyboard layout on Windows,
/// falling back cleanly on non-Windows test targets.
pub fn translate_key_to_char(vk: u32, scan_code: u8, shift_down: bool) -> Option<char> {
    #[cfg(target_os = "windows")]
    {
        if let Some(ch) = win32::vk_to_unicode(vk, scan_code, shift_down) {
            return Some(ch);
        }
    }
    let _ = scan_code;
    fallback_vk_to_char(vk, shift_down)
}

fn fallback_vk_to_char(vk: u32, shift: bool) -> Option<char> {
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
        0xBE | 0x6E => Some(if shift { ':' } else { '.' }),
        0xBA => Some(if shift { ':' } else { ';' }),
        0xBD | 0x6D => Some(if shift { '_' } else { '-' }),
        0x20 => Some(' '),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bare_ipv4_and_pasted_addresses() {
        assert_eq!(normalize_host_addr("84.12.34.56", 27777), "84.12.34.56:27777");
        assert_eq!(
            normalize_host_addr("  http://192.168.1.10/  ", 27777),
            "192.168.1.10:27777"
        );
        assert_eq!(
            normalize_host_addr("84.12.34.56:28000\nsecond line", 27777),
            "84.12.34.56:28000"
        );
        assert_eq!(normalize_host_addr("play.example.com", 27777), "play.example.com:27777");
        assert_eq!(normalize_host_addr("play.example.com:1234", 27777), "play.example.com:1234");
    }

    #[test]
    fn sanitizes_multiline_clipboard_text() {
        assert_eq!(sanitize_clipboard_text("  1.2.3.4:27777\r\nextra", 48), "1.2.3.4:27777");
    }

    #[test]
    fn fallback_supports_colon_on_both_us_and_german_shift_period() {
        assert_eq!(translate_key_to_char(0xBA, 0, true), Some(':'));
        assert_eq!(translate_key_to_char(0xBE, 0, true), Some(':'));
        assert_eq!(translate_key_to_char(0xBE, 0, false), Some('.'));
    }
}
