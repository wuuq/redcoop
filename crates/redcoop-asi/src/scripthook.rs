use redcoop_protocol::Vec3;
use std::ffi::c_void;
use std::sync::OnceLock;

/// RAGE ScriptHook aligned Vector3 return layout (each component padded to 8 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct ScrVector {
    pub x: f32,
    pub _pad0: u32,
    pub y: f32,
    pub _pad1: u32,
    pub z: f32,
    pub _pad2: u32,
}

impl From<ScrVector> for Vec3 {
    fn from(v: ScrVector) -> Self {
        Vec3::new(v.x, v.y, v.z)
    }
}

pub type ScriptMainFn = extern "C" fn();
pub type KeyboardHandlerFn = extern "C" fn(
    key: u32,
    repeats: u16,
    scan_code: u8,
    is_extended: i32,
    is_with_alt: i32,
    was_down_before: i32,
    is_up_now: i32,
);

/// Function pointer table dynamically bound from `ScriptHookRDR2.dll` (works with both
/// Alexander Blade's ScriptHookRDR2 and ScriptHookRDR2 V2 on Windows and Linux Proton).
pub struct ScriptHookApi {
    pub script_register: extern "C" fn(module: *mut c_void, func: ScriptMainFn),
    pub script_unregister: extern "C" fn(module: *mut c_void),
    pub script_wait: extern "C" fn(time_ms: u32),
    pub native_init: extern "C" fn(hash: u64),
    pub native_push64: extern "C" fn(val: u64),
    pub native_call: extern "C" fn() -> *mut u64,
    pub keyboard_register: Option<extern "C" fn(handler: KeyboardHandlerFn)>,
    pub keyboard_unregister: Option<extern "C" fn(handler: KeyboardHandlerFn)>,
    pub get_global_ptr: Option<extern "C" fn(global_id: i32) -> *mut u64>,
    pub get_game_version: Option<extern "C" fn() -> i32>,
    pub world_get_all_peds: Option<extern "C" fn(arr: *mut i32, arr_size: i32) -> i32>,
    pub world_get_all_vehicles: Option<extern "C" fn(arr: *mut i32, arr_size: i32) -> i32>,
    pub world_get_all_objects: Option<extern "C" fn(arr: *mut i32, arr_size: i32) -> i32>,
}

// Safety: ScriptHook exports are immutable process-wide function pointers.
unsafe impl Send for ScriptHookApi {}
unsafe impl Sync for ScriptHookApi {}

static API: OnceLock<Option<ScriptHookApi>> = OnceLock::new();

pub fn api() -> Option<&'static ScriptHookApi> {
    API.get_or_init(load_scripthook_api).as_ref()
}

#[cfg(target_os = "windows")]
fn load_scripthook_api() -> Option<ScriptHookApi> {
    use std::ffi::c_char;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lpModuleName: *const c_char) -> *mut c_void;
        fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut c_void;
        fn GetProcAddress(hModule: *mut c_void, lpProcName: *const c_char) -> *mut c_void;
    }

    unsafe {
        let mut h = GetModuleHandleA(c"ScriptHookRDR2.dll".as_ptr());
        if h.is_null() {
            h = LoadLibraryA(c"ScriptHookRDR2.dll".as_ptr());
        }
        if h.is_null() {
            return None;
        }

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let p = GetProcAddress(h, $name.as_ptr());
                if p.is_null() {
                    return None;
                }
                std::mem::transmute::<*mut c_void, $ty>(p)
            }};
        }

        macro_rules! opt_sym {
            ($name:literal, $ty:ty) => {{
                let p = GetProcAddress(h, $name.as_ptr());
                if p.is_null() {
                    None
                } else {
                    Some(std::mem::transmute::<*mut c_void, $ty>(p))
                }
            }};
        }

        Some(ScriptHookApi {
            script_register: sym!(c"?scriptRegister@@YAXPEAUHINSTANCE__@@P6AXXZ@Z", extern "C" fn(*mut c_void, ScriptMainFn)),
            script_unregister: sym!(c"?scriptUnregister@@YAXPEAUHINSTANCE__@@@Z", extern "C" fn(*mut c_void)),
            script_wait: sym!(c"?scriptWait@@YAXK@Z", extern "C" fn(u32)),
            native_init: sym!(c"?nativeInit@@YAX_K@Z", extern "C" fn(u64)),
            native_push64: sym!(c"?nativePush64@@YAX_K@Z", extern "C" fn(u64)),
            native_call: sym!(c"?nativeCall@@YAPEA_KXZ", extern "C" fn() -> *mut u64),
            keyboard_register: opt_sym!(c"?keyboardHandlerRegister@@YAXP6AXKGEHHHH@Z@Z", extern "C" fn(KeyboardHandlerFn)),
            keyboard_unregister: opt_sym!(c"?keyboardHandlerUnregister@@YAXP6AXKGEHHHH@Z@Z", extern "C" fn(KeyboardHandlerFn)),
            get_global_ptr: opt_sym!(c"?getGlobalPtr@@YAPEA_KH@Z", extern "C" fn(i32) -> *mut u64),
            get_game_version: opt_sym!(c"?getGameVersion@@YA?AW4eGameVersion@@XZ", extern "C" fn() -> i32),
            world_get_all_peds: opt_sym!(c"?worldGetAllPeds@@YAHPEAHH@Z", extern "C" fn(*mut i32, i32) -> i32),
            world_get_all_vehicles: opt_sym!(c"?worldGetAllVehicles@@YAHPEAHH@Z", extern "C" fn(*mut i32, i32) -> i32),
            world_get_all_objects: opt_sym!(c"?worldGetAllObjects@@YAHPEAHH@Z", extern "C" fn(*mut i32, i32) -> i32),
        })
    }
}

#[cfg(not(target_os = "windows"))]
fn load_scripthook_api() -> Option<ScriptHookApi> {
    None
}

#[inline]
pub fn arg_i32(v: i32) -> u64 {
    v as u32 as u64
}

#[inline]
pub fn arg_u32(v: u32) -> u64 {
    v as u64
}

#[inline]
pub fn arg_bool(v: bool) -> u64 {
    if v { 1 } else { 0 }
}

#[inline]
pub fn arg_f32(v: f32) -> u64 {
    v.to_bits() as u64
}

#[inline]
pub fn arg_ptr<T>(p: *const T) -> u64 {
    p as usize as u64
}

pub fn invoke_raw(hash: u64, args: &[u64]) -> Option<*mut u64> {
    let sh = api()?;
    (sh.native_init)(hash);
    for &a in args {
        (sh.native_push64)(a);
    }
    Some((sh.native_call)())
}

pub fn invoke_void(hash: u64, args: &[u64]) {
    let _ = invoke_raw(hash, args);
}

pub fn invoke_i32(hash: u64, args: &[u64]) -> i32 {
    match invoke_raw(hash, args) {
        Some(ptr) if !ptr.is_null() => unsafe { *(ptr as *const i32) },
        _ => 0,
    }
}

pub fn invoke_u32(hash: u64, args: &[u64]) -> u32 {
    match invoke_raw(hash, args) {
        Some(ptr) if !ptr.is_null() => unsafe { *(ptr as *const u32) },
        _ => 0,
    }
}

pub fn invoke_f32(hash: u64, args: &[u64]) -> f32 {
    match invoke_raw(hash, args) {
        Some(ptr) if !ptr.is_null() => unsafe { *(ptr as *const f32) },
        _ => 0.0,
    }
}

pub fn invoke_bool(hash: u64, args: &[u64]) -> bool {
    invoke_i32(hash, args) != 0
}

pub fn invoke_vec3(hash: u64, args: &[u64]) -> Vec3 {
    match invoke_raw(hash, args) {
        Some(ptr) if !ptr.is_null() => unsafe { (*(ptr as *const ScrVector)).into() },
        _ => Vec3::ZERO,
    }
}

pub fn script_wait(ms: u32) {
    if let Some(sh) = api() {
        (sh.script_wait)(ms);
    }
}

/// Enumerate all loaded ped handles in the game world via ScriptHookRDR2's `worldGetAllPeds`.
pub fn world_get_all_peds(max_count: usize) -> Vec<i32> {
    let Some(sh) = api() else { return Vec::new() };
    let Some(f) = sh.world_get_all_peds else { return Vec::new() };
    let cap = max_count.min(1024);
    let mut buf = vec![0i32; cap];
    let n = f(buf.as_mut_ptr(), cap as i32).clamp(0, cap as i32) as usize;
    buf.truncate(n);
    buf
}

/// Enumerate all loaded vehicle/wagon handles in the game world via `worldGetAllVehicles`.
pub fn world_get_all_vehicles(max_count: usize) -> Vec<i32> {
    let Some(sh) = api() else { return Vec::new() };
    let Some(f) = sh.world_get_all_vehicles else { return Vec::new() };
    let cap = max_count.min(512);
    let mut buf = vec![0i32; cap];
    let n = f(buf.as_mut_ptr(), cap as i32).clamp(0, cap as i32) as usize;
    buf.truncate(n);
    buf
}
