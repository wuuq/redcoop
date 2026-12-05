use redcoop_protocol::PlatformKind;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct RuntimeEnvironment {
    pub platform: PlatformKind,
    pub wine_version: Option<String>,
    pub recommended_socket_buf_bytes: usize,
}

static ENV_INFO: OnceLock<RuntimeEnvironment> = OnceLock::new();

/// Automatically detects whether RedCoop.asi is running under native Windows
/// or under Linux Proton / Wine (via `ntdll.dll!wine_get_version`).
pub fn detect_environment() -> &'static RuntimeEnvironment {
    ENV_INFO.get_or_init(|| {
        #[cfg(target_os = "windows")]
        {
            if let Some(ver) = detect_wine_version_windows() {
                return RuntimeEnvironment {
                    platform: PlatformKind::LinuxProton,
                    wine_version: Some(ver),
                    recommended_socket_buf_bytes: 1024 * 1024, // 1MB buffer to absorb DXVK/VKD3D stutters
                };
            }
            RuntimeEnvironment {
                platform: PlatformKind::Windows,
                wine_version: None,
                recommended_socket_buf_bytes: 512 * 1024,
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            RuntimeEnvironment {
                platform: PlatformKind::LinuxNative,
                wine_version: None,
                recommended_socket_buf_bytes: 1024 * 1024,
            }
        }
    })
}

#[cfg(target_os = "windows")]
fn detect_wine_version_windows() -> Option<String> {
    use std::ffi::{CStr, c_char, c_void};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lpModuleName: *const c_char) -> *mut c_void;
        fn GetProcAddress(hModule: *mut c_void, lpProcName: *const c_char) -> *mut c_void;
    }

    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr());
        if ntdll.is_null() {
            return None;
        }
        let proc = GetProcAddress(ntdll, c"wine_get_version".as_ptr());
        if proc.is_null() {
            return None;
        }
        let get_ver: extern "C" fn() -> *const c_char = std::mem::transmute(proc);
        let ptr = get_ver();
        if ptr.is_null() {
            return Some("Wine/Proton (unknown)".into());
        }
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}

pub fn log_line(path: &str, msg: &str) {
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[RedCoop] {msg}");
    }
}
