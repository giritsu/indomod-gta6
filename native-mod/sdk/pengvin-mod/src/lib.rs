//! Native Linux Mod ABI v1 and safe Rust SDK for PengVIn.
//!
//! A native mod is a Linux x86-64 `cdylib` exporting [`pengvin_mod_entry`](EntryFn).
//! Rust mods implement [`NativeMod`] and invoke [`declare_mod!`] to export the entry point with
//! automatic panic guards across every `extern "C"` boundary. C/C++ mods include
//! `include/pengvin_mod.h`.

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

pub mod actions;
pub mod audio;
pub mod code;
pub mod commands;
pub mod config;
pub mod detours;
pub mod events;
pub mod ext;
pub mod gate;
pub mod gpu;
pub mod hooks;
pub mod input;
pub mod keyboard;
pub mod layers;
pub mod native_watch;
pub mod net;
pub mod overlay;
pub mod pause;
pub mod retained;
pub mod programs;
pub mod regions;
pub mod saves;
pub mod screens;
pub mod session;
pub mod title;
pub mod vehicles;
pub mod window;

use actions::{Actions, ActionsApi, ActionsExt, ActionsExtApi};
use audio::{Audio, AudioApi};
use config::{Config, ConfigApi};
use events::{Events, EventsApi, World, WorldApi};
use gpu::{GpuExt, GpuExtApi};
use hooks::{Hooks, HooksApi, Memory, MemoryApi, MemoryExt, MemoryExtApi, Natives, NativesApi};
use input::{Input, InputApi, Pad};
use layers::{TextureLayers, TextureLayersApi};
use overlay::Overlay;

/// Frozen major ABI version checked by both host and mod during [`EntryFn`].
pub const ABI_VERSION: u32 = 1;

/// Newest minor ABI version this crate describes: its [`HostApi`] is the 1.`ABI_MINOR` table. A mod
/// names the interface it needs as `abi = "1.6"` in `mod.toml`; a host refuses one newer than this.
/// Raise it with the `// ABI v1.N` fields appended to [`HostApi`].
pub const ABI_MINOR: u32 = 6;

/// NUL-terminated dynamic symbol name exported by native Linux mods.
pub const ENTRY_SYMBOL: &[u8] = b"pengvin_mod_entry\0";

/// Mod initialization entry point exported as `pengvin_mod_entry`.
///
/// The host passes a pinned [`HostApi`] valid until after [`ModCallbacks::shutdown`] returns and a
/// zeroed [`ModCallbacks`] with `callbacks.size = size_of::<ModCallbacks>() as u32`. Return `true`
/// to accept loading, or `false` to reject loading and discard any staged patches.
pub type EntryFn =
    unsafe extern "C" fn(host: *const HostApi, callbacks: *mut ModCallbacks) -> bool;

/// Borrowed UTF-8 byte view across the C ABI. No trailing NUL is required.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Utf8 {
    pub data: *const u8,
    pub len: usize,
}

impl Default for Utf8 {
    fn default() -> Self {
        Self::empty()
    }
}

impl fmt::Debug for Utf8 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Utf8")
            .field("data", &self.data)
            .field("len", &self.len)
            .finish()
    }
}

impl Utf8 {
    pub const fn empty() -> Self {
        Self {
            data: std::ptr::null(),
            len: 0,
        }
    }

    pub const fn new(text: &str) -> Self {
        Self {
            data: text.as_ptr(),
            len: text.len(),
        }
    }

    /// Validates and borrows this view as `&str` if `len <= limit` and the bytes are valid UTF-8.
    ///
    /// # Safety
    /// The backing storage must remain readable for the lifetime of the returned reference whenever
    /// `self.len > 0` and `!self.data.is_null()`.
    pub unsafe fn text(&self, limit: usize) -> Option<&str> {
        if self.len == 0 {
            return Some("");
        }
        if self.data.is_null() || self.len > limit {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.len) };
        std::str::from_utf8(bytes).ok()
    }
}

impl From<&str> for Utf8 {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

/// Severity level for host-managed per-mod logging.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogLevel {
    Error = 0,
    Warn = 1,
    #[default]
    Info = 2,
    Debug = 3,
}

impl LogLevel {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            0 => Self::Error,
            1 => Self::Warn,
            2 => Self::Info,
            3 => Self::Debug,
            _ => Self::Info,
        }
    }
}

/// Root C-ABI host table passed to `pengvin_mod_entry`.
///
/// The host pins this table and all embedded sub-table contexts until after
/// [`ModCallbacks::shutdown`] returns. Future minor extensions append fields after `world` and
/// gate reads by `size`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostApi {
    /// Must equal [`ABI_VERSION`].
    pub abi_version: u32,
    /// `size_of::<HostApi>() as u32` of the host.
    pub size: u32,
    /// Base virtual address of the loaded title executable image.
    pub title_base: usize,
    /// Size of the loaded title executable image in bytes.
    pub title_image_size: u32,
    /// PE `TimeDateStamp` of the title executable.
    pub title_timestamp: u32,
    /// Stable mod identifier (directory name or loose `.so` stem).
    pub mod_id: Utf8,
    /// Persistent mod-owned data directory under `<title.mods>/.pengvin/data/<mod-id>/`.
    pub data_dir: Utf8,
    /// Opaque host context for `log` and `toast`.
    pub ctx: usize,
    /// Writes one line to the per-mod log (`level` is a [`LogLevel`] discriminant).
    pub log: unsafe extern "C" fn(ctx: usize, level: u8, msg: Utf8),
    /// Displays a corner toast notification for `duration_ms` milliseconds (clamped by the host).
    pub toast: unsafe extern "C" fn(ctx: usize, msg: Utf8, duration_ms: u32),
    pub actions: ActionsApi,
    pub config: ConfigApi,
    pub natives: NativesApi,
    pub memory: MemoryApi,
    pub hooks: HooksApi,
    pub input: InputApi,
    pub audio: AudioApi,
    pub events: EventsApi,
    pub world: WorldApi,
    /// Package directory `<title.mods>/<mod-id>/` (or mods root for a loose `.so`).
    pub mod_dir: Utf8,
    pub actions_ext: ActionsExtApi,
    pub memory_ext: MemoryExtApi,
    pub gpu_ext: GpuExtApi,
    // ABI v1.2.
    pub fibers: ext::FibersApi,
    pub draw2d: ext::Draw2dApi,
    pub input_ext: ext::InputExtApi,
    pub natives_ext: ext::NativesExtApi,
    // ABI v1.3.
    pub texture_layers: TextureLayersApi,
    // ABI v1.4.
    pub screens: screens::ScreensApi,
    pub programs: programs::ProgramsApi,
    // ABI v1.5.
    pub register_command:
        Option<unsafe extern "C" fn(ctx: usize, desc: *const commands::CommandDesc) -> bool>,
    // ABI v1.6.
    /// The folder holding the title's executable (the title's `G:` drive), absolute; empty when
    /// the host has none or it is not UTF-8.
    pub title_dir: Utf8,
    pub session: session::SessionApi,
    pub regions: regions::RegionsApi,
    pub detours: detours::DetoursApi,
    pub code: code::CodeApi,
    pub input_more: input::InputMoreApi,
    pub pause_menu: pause::PauseMenuApi,
    pub native_watch: native_watch::NativeWatchApi,
    pub keyboard: keyboard::KeyboardApi,
    pub net: net::HostNetApi,
    pub saves: saves::SavesApi,
    pub detours_more: detours::DetoursMoreApi,
    pub window: window::WindowApi,
    pub http: net::HttpApi,
}

/// Callback table populated by a mod inside `pengvin_mod_entry`.
///
/// Every callback is optional (`None` disables it). Mods must never unwind across these functions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ModCallbacks {
    /// `size_of::<ModCallbacks>() as u32` set by the host before calling `pengvin_mod_entry`.
    pub size: u32,
    /// Opaque mod-owned pointer passed as the first argument to every callback below.
    pub user: usize,
    /// Called once per eligible title frame on the script thread (where `natives.invoke` is valid).
    pub tick: Option<unsafe extern "C" fn(user: usize, frame: u32, dt: f64, player_ready: bool)>,
    /// Called on the HUD compositing thread when drawing overlays.
    pub overlay: Option<unsafe extern "C" fn(user: usize, surface: *const Overlay)>,
    /// Low-level keyboard edge listener; return `true` to consume the key from the title.
    pub on_key:
        Option<unsafe extern "C" fn(user: usize, vk: u8, down: bool, repeats: u16, modifiers: u8) -> bool>,
    /// Low-level mouse filter; return `true` to consume motion/buttons/wheel from the title.
    pub on_mouse:
        Option<unsafe extern "C" fn(user: usize, buttons: u8, dx: i32, dy: i32, wheel: i32) -> bool>,
    /// Mutable gamepad filter; return consumed `PAD_*` mask (`u32::MAX` consumes the whole device).
    pub on_gamepad: Option<unsafe extern "C" fn(user: usize, slot: u32, connected: bool, pad: *mut Pad) -> u32>,
    /// Called when the session ends; flush state and stop worker threads.
    pub shutdown: Option<unsafe extern "C" fn(user: usize)>,
}

impl Default for ModCallbacks {
    fn default() -> Self {
        Self {
            size: size_of::<Self>() as u32,
            user: 0,
            tick: None,
            overlay: None,
            on_key: None,
            on_mouse: None,
            on_gamepad: None,
            shutdown: None,
        }
    }
}

/// Safe Rust handle wrapping the host-pinned [`HostApi`].
///
/// May be stored in a mod struct and copied across threads; all host services remain valid until
/// after [`ModCallbacks::shutdown`] returns (note that [`Natives::invoke`] still requires the
/// title's script thread).
#[derive(Clone, Copy)]
pub struct Host {
    raw: *const HostApi,
}

// SAFETY: The ABI v1 contract guarantees the host pins `HostApi` and all sub-table contexts until
// after `shutdown` returns, and that every sub-table entry point is safe to reference from any
// thread (script-thread requirements on `natives.invoke` are enforced at call time).
unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Host {
    /// Validates and wraps a raw [`HostApi`] pointer received in `pengvin_mod_entry`.
    ///
    /// # Safety
    /// If non-null, `api` must be properly aligned and readable for at least its leading
    /// `abi_version` and `size` fields (8 bytes), and when those match [`ABI_VERSION`] and at least
    /// the ABI v1.2 table, must point to `size` bytes of a valid host-pinned [`HostApi`] that stays
    /// live until after [`ModCallbacks::shutdown`] returns.
    pub unsafe fn from_raw(api: *const HostApi) -> Option<Self> {
        let (host, legacy) = unsafe { Self::bind(api) }?;
        if let Some(table) = legacy {
            let _ = Arc::into_raw(table);
        }
        Some(host)
    }

    unsafe fn bind(api: *const HostApi) -> Option<(Self, Option<Arc<HostApi>>)> {
        if api.is_null() {
            return None;
        }
        let abi_version = unsafe { (&raw const (*api).abi_version).read() };
        let size = unsafe { (&raw const (*api).size).read() } as usize;
        let v1_2 = std::mem::offset_of!(HostApi, texture_layers);
        if abi_version != ABI_VERSION || size < v1_2 {
            return None;
        }
        if size >= size_of::<HostApi>() {
            return Some((Self { raw: api }, None));
        }
        let v1_3 = std::mem::offset_of!(HostApi, screens);
        let v1_4 = std::mem::offset_of!(HostApi, register_command);
        let v1_5 = std::mem::offset_of!(HostApi, title_dir);
        let known = if size >= v1_5 {
            v1_5
        } else if size >= v1_4 {
            v1_4
        } else if size >= v1_3 {
            v1_3
        } else {
            v1_2
        };
        let mut table = Arc::<HostApi>::new_uninit();
        let full = Arc::get_mut(&mut table).unwrap().as_mut_ptr();
        let table = unsafe {
            std::ptr::copy_nonoverlapping(api.cast::<u8>(), full.cast::<u8>(), known);
            if known < v1_3 {
                (&raw mut (*full).texture_layers).write(TextureLayersApi::unsupported(0));
            }
            if known < v1_4 {
                (&raw mut (*full).screens).write(screens::ScreensApi::unsupported(0));
                (&raw mut (*full).programs).write(programs::ProgramsApi::unsupported(0));
            }
            if known < v1_5 {
                (&raw mut (*full).register_command).write(None);
            }
            (&raw mut (*full).title_dir).write(Utf8::empty());
            (&raw mut (*full).session).write(session::SessionApi::unsupported(0));
            (&raw mut (*full).regions).write(regions::RegionsApi::unsupported(0));
            (&raw mut (*full).detours).write(detours::DetoursApi::unsupported(0));
            (&raw mut (*full).code).write(code::CodeApi::unsupported(0));
            (&raw mut (*full).input_more).write(input::InputMoreApi::unsupported(0));
            (&raw mut (*full).pause_menu).write(pause::PauseMenuApi::unsupported(0));
            (&raw mut (*full).native_watch).write(native_watch::NativeWatchApi::unsupported(0));
            (&raw mut (*full).keyboard).write(keyboard::KeyboardApi::unsupported(0));
            (&raw mut (*full).net).write(net::HostNetApi::unsupported(0));
            (&raw mut (*full).saves).write(saves::SavesApi::unsupported(0));
            (&raw mut (*full).detours_more).write(detours::DetoursMoreApi::unsupported(0));
            (&raw mut (*full).window).write(window::WindowApi::unsupported(0));
            (&raw mut (*full).http).write(net::HttpApi::unsupported(0));
            table.assume_init()
        };
        Some((Self { raw: Arc::as_ptr(&table) }, Some(table)))
    }

    pub fn raw(&self) -> &HostApi {
        // SAFETY: validated in `from_raw` and pinned by the host until after `shutdown`.
        unsafe { &*self.raw }
    }

    pub fn title_base(&self) -> usize {
        self.raw().title_base
    }

    pub fn title_image_size(&self) -> u32 {
        self.raw().title_image_size
    }

    pub fn title_timestamp(&self) -> u32 {
        self.raw().title_timestamp
    }

    pub fn mod_id(&self) -> &str {
        // SAFETY: `mod_id` is pinned by the host alongside `HostApi`.
        unsafe { self.raw().mod_id.text(4096) }.unwrap_or("")
    }

    pub fn data_dir(&self) -> &str {
        // SAFETY: `data_dir` is pinned by the host alongside `HostApi`.
        unsafe { self.raw().data_dir.text(65_536) }.unwrap_or("")
    }

    pub fn mod_dir(&self) -> &str {
        // SAFETY: `mod_dir` is pinned by the host alongside `HostApi`.
        unsafe { self.raw().mod_dir.text(65_536) }.unwrap_or("")
    }

    /// The folder holding the title's executable (its G: drive); empty on an older host, offline,
    /// or when the folder's name is not UTF-8.
    pub fn title_dir(&self) -> &str {
        // SAFETY: `title_dir` is pinned by the host alongside `HostApi`.
        unsafe { self.raw().title_dir.text(65_536) }.unwrap_or("")
    }

    pub fn log(&self, level: LogLevel, msg: &str) {
        let raw = self.raw();
        // SAFETY: `msg` is borrowed only for the synchronous log call.
        unsafe { (raw.log)(raw.ctx, level as u8, Utf8::new(msg)) };
    }

    pub fn toast(&self, msg: &str, duration_ms: u32) {
        let raw = self.raw();
        // SAFETY: `msg` is borrowed only for the synchronous toast call.
        unsafe { (raw.toast)(raw.ctx, Utf8::new(msg), duration_ms) };
    }

    pub fn actions(&self) -> Actions {
        Actions::new(self.raw().actions)
    }

    pub fn config(&self) -> Config {
        Config::new(self.raw().config)
    }

    pub fn natives(&self) -> Natives {
        Natives::new(self.raw().natives)
    }

    pub fn memory(&self) -> Memory {
        Memory::new(self.raw().memory)
    }

    pub fn hooks(&self) -> Hooks {
        Hooks::new(self.raw().hooks)
    }

    pub fn input(&self) -> Input {
        Input::new(self.raw().input)
    }

    pub fn audio(&self) -> Audio {
        Audio::new(self.raw().audio)
    }

    pub fn events(&self) -> Events {
        Events::new(self.raw().events)
    }

    pub fn world(&self) -> World {
        World::new(self.raw().world)
    }

    pub fn actions_ext(&self) -> ActionsExt {
        ActionsExt::new(self.raw().actions_ext)
    }

    pub fn memory_ext(&self) -> MemoryExt {
        MemoryExt::new(self.raw().memory_ext)
    }

    pub fn gpu_ext(&self) -> GpuExt {
        GpuExt::new(self.raw().gpu_ext)
    }

    pub fn fibers(&self) -> ext::Fibers<'_> {
        ext::Fibers { api: &self.raw().fibers }
    }

    pub fn draw2d(&self) -> ext::Draw2d<'_> {
        ext::Draw2d { api: &self.raw().draw2d }
    }

    pub fn input_ext(&self) -> ext::InputExt<'_> {
        ext::InputExt { api: &self.raw().input_ext }
    }

    pub fn natives_ext(&self) -> ext::NativesExt<'_> {
        ext::NativesExt { api: &self.raw().natives_ext }
    }

    pub fn texture_layers(&self) -> TextureLayers<'_> {
        TextureLayers { api: &self.raw().texture_layers }
    }

    pub fn screens(&self) -> screens::Screens<'_> {
        screens::Screens { api: &self.raw().screens }
    }

    pub fn programs(&self) -> programs::Programs<'_> {
        programs::Programs { api: &self.raw().programs }
    }
}

/// Ergonomic Rust trait for implementing a native Linux mod via [`declare_mod!`].
///
/// Callbacks can run on different threads (`tick` on the script thread, `overlay` on the HUD
/// compositing thread, input listeners on the input thread), so `NativeMod` requires `Send + Sync`
/// and passes `&self` to runtime callbacks.
pub trait NativeMod: Sized + Send + Sync + 'static {
    /// Set to `true` when implementing [`Self::overlay`]. Leaving this `false` avoids waking the
    /// overlay compositor when nothing else is drawing.
    const HAS_OVERLAY: bool = false;
    /// Set to `true` when implementing [`Self::on_key`].
    const HAS_KEY_LISTENER: bool = false;
    /// Set to `true` when implementing [`Self::on_mouse`].
    const HAS_MOUSE_LISTENER: bool = false;
    /// Set to `true` when implementing [`Self::on_gamepad`].
    const HAS_GAMEPAD_LISTENER: bool = false;

    /// Constructs the mod instance during `pengvin_mod_entry`.
    fn init(host: Host) -> Result<Self, String>;

    /// Optional hook invoked immediately after [`Self::init`] once `self` has a stable heap
    /// address (valid until [`Self::shutdown`] completes), making `self as *const Self as usize`
    /// safe to pass as `user` to action, config, or event callbacks.
    fn register(&self, _host: Host) -> Result<(), String> {
        Ok(())
    }

    fn tick(&self, _frame: u32, _dt: f64, _player_ready: bool) {}

    fn overlay(&self, _surface: &Overlay) {}

    fn on_key(&self, _vk: u8, _down: bool, _repeats: u16, _modifiers: u8) -> bool {
        false
    }

    fn on_mouse(&self, _buttons: u8, _dx: i32, _dy: i32, _wheel: i32) -> bool {
        false
    }

    fn on_gamepad(&self, _slot: u32, _connected: bool, _pad: &mut Pad) -> u32 {
        0
    }

    fn shutdown(&self) {}
}

struct ModInstance<T: NativeMod> {
    host: Host,
    state: T,
    legacy: Option<Arc<HostApi>>,
}

fn format_panic(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_owned()
    }
}

fn log_panic(host: Host, site: &str, payload: Box<dyn Any + Send>) {
    let detail = format_panic(payload);
    host.log(LogLevel::Error, &format!("panic in {site}: {detail}"));
}

fn start<T>(host: Host, site: &str, f: impl FnOnce() -> Result<T, String>) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(value)) => return Some(value),
        Ok(Err(message)) => host.log(LogLevel::Error, &message),
        Err(payload) => log_panic(host, site, payload),
    }
    None
}

impl<T: NativeMod> ModInstance<T> {
    unsafe fn dispatch<R: Default>(user: usize, site: &str, call: impl FnOnce(&T) -> R) -> R {
        let Some(instance) = (unsafe { (user as *const Self).as_ref() }) else {
            return R::default();
        };
        catch_unwind(AssertUnwindSafe(|| call(&instance.state))).unwrap_or_else(|payload| {
            log_panic(instance.host, site, payload);
            R::default()
        })
    }

    unsafe fn destroy(raw: *mut Self) {
        let mut instance = unsafe { Box::from_raw(raw) };
        let host = instance.host;
        let _legacy = instance.legacy.take();
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(instance))) {
            log_panic(host, "drop", payload);
        }
    }

    unsafe extern "C" fn tick(user: usize, frame: u32, dt: f64, player_ready: bool) {
        unsafe { Self::dispatch(user, "tick", |m| m.tick(frame, dt, player_ready)) };
    }

    unsafe extern "C" fn overlay(user: usize, surface: *const Overlay) {
        if user == 0 || surface.is_null() {
            return;
        }
        let size = unsafe { (&raw const (*surface).size).read() };
        if size as usize >= size_of::<Overlay>() {
            unsafe { Self::dispatch(user, "overlay", |m| m.overlay(&*surface)) };
        }
    }

    unsafe extern "C" fn on_key(user: usize, vk: u8, down: bool, repeats: u16, modifiers: u8) -> bool {
        unsafe { Self::dispatch(user, "on_key", |m| m.on_key(vk, down, repeats, modifiers)) }
    }

    unsafe extern "C" fn on_mouse(user: usize, buttons: u8, dx: i32, dy: i32, wheel: i32) -> bool {
        unsafe { Self::dispatch(user, "on_mouse", |m| m.on_mouse(buttons, dx, dy, wheel)) }
    }

    unsafe extern "C" fn on_gamepad(user: usize, slot: u32, connected: bool, pad: *mut Pad) -> u32 {
        if pad.is_null() {
            return 0;
        }
        unsafe { Self::dispatch(user, "on_gamepad", |m| m.on_gamepad(slot, connected, &mut *pad)) }
    }

    unsafe extern "C" fn shutdown(user: usize) {
        if user != 0 {
            unsafe { Self::dispatch(user, "shutdown", T::shutdown) };
            unsafe { Self::destroy(user as *mut Self) };
        }
    }
}

/// Entry-point implementation invoked by [`declare_mod!`].
///
/// # Safety
/// Must be called by the host with valid ABI v1 `host` and `callbacks` pointers.
pub unsafe fn run_entry<T: NativeMod>(
    host_ptr: *const HostApi,
    callbacks_ptr: *mut ModCallbacks,
) -> bool {
    let Some((host, legacy)) = (unsafe { Host::bind(host_ptr) }) else {
        return false;
    };
    if callbacks_ptr.is_null() {
        return false;
    }
    // SAFETY: read only the leading `size` field before forming a full `&mut ModCallbacks`.
    let cb_size = unsafe { (&raw const (*callbacks_ptr).size).read() };
    if (cb_size as usize) < size_of::<ModCallbacks>() {
        host.log(LogLevel::Error, "ModCallbacks struct size too small for ABI v1");
        return false;
    }
    // SAFETY: `callbacks_ptr` is exclusively borrowed and verified to cover `ModCallbacks`.
    let callbacks = unsafe { &mut *callbacks_ptr };

    let Some(state) = start(host, "init", || T::init(host)) else {
        return false;
    };

    // Convert to a raw pointer before `register` so any raw pointers derived from `&self`
    // inside `register` are never invalidated by a subsequent `Box` move.
    let raw = Box::into_raw(Box::new(ModInstance { host, state, legacy }));
    if start(host, "register", || unsafe { &*raw }.state.register(host)).is_none() {
        unsafe { ModInstance::<T>::destroy(raw) };
        return false;
    }

    callbacks.user = raw as usize;
    callbacks.tick = Some(ModInstance::<T>::tick);
    callbacks.overlay = T::HAS_OVERLAY.then_some(ModInstance::<T>::overlay);
    callbacks.on_key = T::HAS_KEY_LISTENER.then_some(ModInstance::<T>::on_key);
    callbacks.on_mouse = T::HAS_MOUSE_LISTENER.then_some(ModInstance::<T>::on_mouse);
    callbacks.on_gamepad = T::HAS_GAMEPAD_LISTENER.then_some(ModInstance::<T>::on_gamepad);
    callbacks.shutdown = Some(ModInstance::<T>::shutdown);
    true
}

/// Exports the ABI v1 `pengvin_mod_entry` symbol for a [`NativeMod`] implementation.
#[macro_export]
macro_rules! declare_mod {
    ($ty:ty) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn pengvin_mod_entry(
            host: *const $crate::HostApi,
            callbacks: *mut $crate::ModCallbacks,
        ) -> bool {
            // SAFETY: forwarded directly from the host's ABI v1 entry call.
            unsafe { $crate::run_entry::<$ty>(host, callbacks) }
        }
    };
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of};
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::*;
    use crate::actions::{ActionDesc, ActionsExtApi, KeyChord, PadChord};
    use crate::events::{
        COMPRESSION_BCPACK, COMPRESSION_NONE, COMPRESSION_ZLIB, EVENT_DEFERRED, EVENT_EXCLUDE_SELF,
        FileWatcher, PATH_DSTORAGE, PATH_READFILE, PLAN_AS_USUAL, PLAN_PREFIX,
        PLAN_SKIP, PreUpscaleFrame, ReadInfo, ReadPlan,
    };
    use crate::gpu::{ExternalOverlayFrame, GpuExtApi};
    use crate::hooks::{MemoryExtApi, Regs};
    use crate::input::{
        BLOCK_ALL_PAD, BLOCK_KEYBOARD, BLOCK_MOUSE, BLOCK_PAD_NAV, MOD_ALT, MOD_CTRL,
        MOD_SHIFT, PAD_A, PAD_B, PAD_DPAD_DOWN, PAD_DPAD_LEFT, PAD_DPAD_RIGHT, PAD_DPAD_UP,
        PAD_LEFT_SHOULDER, PAD_LEFT_THUMB, PAD_MENU, PAD_RIGHT_SHOULDER, PAD_RIGHT_THUMB,
        PAD_VIEW, PAD_X, PAD_Y, Pad, VK_F8, VK_GAMEPAD_A, VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON,
    };
    use crate::overlay::{MeshVertex, Overlay};

    #[test]
    fn rust_and_c_mods_see_the_published_abi_v1_layout() {
        assert_eq!(ABI_VERSION, 1);
        // Appending to HostApi changes the size pinned below and means raising ABI_MINOR with it.
        assert_eq!(ABI_MINOR, 6);
        assert_eq!(ENTRY_SYMBOL, b"pengvin_mod_entry\0");

        let mut header = String::from("#include <stddef.h>\n#include \"pengvin_mod.h\"\n");
        let mut check = |expr: &str, value: usize| {
            header.push_str(&format!("_Static_assert({expr} == {value}, \"{expr}\");\n"));
        };
        macro_rules! layout {
            ($ty:ty, $c:ident, $size:literal $(, $field:ident: $offset:literal)* $(,)?) => {{
                assert_eq!(size_of::<$ty>(), $size, stringify!($ty));
                check(concat!("sizeof(", stringify!($c), ")"), $size);
                check(concat!("_Alignof(", stringify!($c), ")"), align_of::<$ty>());
                $(
                    assert_eq!(offset_of!($ty, $field), $offset, stringify!($ty.$field));
                    check(concat!("offsetof(", stringify!($c), ", ", stringify!($field), ")"), $offset);
                )*
            }};
        }
        assert_eq!(align_of::<HostApi>(), 8);
        assert_eq!(align_of::<ModCallbacks>(), 8);
        assert_eq!(align_of::<Regs>(), 8);
        layout!(HostApi, pengvin_host_api_t, 1624,
            abi_version: 0, size: 4, title_base: 8, title_image_size: 16, title_timestamp: 20,
            mod_id: 24, data_dir: 40, ctx: 56, log: 64, toast: 72, actions: 80, config: 96,
            natives: 208, memory: 248, hooks: 304, input: 368, audio: 440, events: 616,
            world: 648, mod_dir: 704, actions_ext: 720, memory_ext: 752, gpu_ext: 808, fibers: 936,
            draw2d: 968, input_ext: 1048, natives_ext: 1104, texture_layers: 1136, screens: 1168,
            programs: 1200, register_command: 1216, title_dir: 1224, session: 1240, regions: 1280,
            detours: 1296, code: 1336, input_more: 1392, pause_menu: 1432, native_watch: 1456,
            keyboard: 1480, net: 1512, saves: 1528, detours_more: 1560, window: 1576, http: 1600,
        );
        layout!(net::HttpApi, pengvin_http_api_t, 24, get: 8, cancel: 16);
        layout!(net::HttpGet, pengvin_http_get_t, 72,
            size: 0, timeout_ms: 4, connect_timeout_ms: 8, reserved: 12, url: 16, headers: 32,
            body_cap: 48, done: 56, user: 64,
        );
        layout!(net::HttpAnswer, pengvin_http_answer_t, 32,
            error: 0, status: 4, flags: 8, reserved: 12, body: 16, len: 24,
        );
        check("PENGVIN_HTTP_TRUNCATED", net::HTTP_TRUNCATED as usize);
        check("PENGVIN_HTTP_MOST_BODY", net::HTTP_MOST_BODY as usize);
        check("PENGVIN_HTTP_MOST_TIMEOUT_MS", net::HTTP_MOST_TIMEOUT_MS as usize);
        check("PENGVIN_HTTP_MOST_WAITING", net::HTTP_MOST_WAITING as usize);
        layout!(detours::DetoursMoreApi, pengvin_detours_more_api_t, 16, original_bytes: 8);
        layout!(window::WindowApi, pengvin_window_api_t, 24, set_cursor_hidden: 8, sample_shown: 16);
        layout!(window::WindowPoint, pengvin_window_point_t, 8, x: 0, y: 4);
        check("PENGVIN_SAMPLE_SHOWN_MAX", window::SAMPLE_SHOWN_MAX as usize);
        layout!(native_watch::NativeWatchDesc, pengvin_native_watch_desc_t, 40,
            size: 0, hash: 8, pre: 16, post: 24, user: 32,
        );
        layout!(native_watch::NativeWatchApi, pengvin_native_watch_api_t, 24, watch: 8, unwatch: 16);
        layout!(keyboard::KeyboardApi, pengvin_keyboard_api_t, 32,
            key_text: 8, scan_code: 16, window_state: 24,
        );
        layout!(net::HostNetApi, pengvin_host_net_api_t, 16, listen_host_loopback: 8);
        layout!(saves::SaveBlobs, pengvin_save_blobs_t, 40, read: 8, write: 16, erase: 24, title_touches: 32);
        layout!(saves::SaveWatcher, pengvin_save_watcher_t, 40,
            size: 0, on_read_begins: 8, on_read: 16, on_write: 24, on_write_done: 32,
        );
        layout!(saves::SavesApi, pengvin_saves_api_t, 32, watch: 8, unwatch: 16, read_now: 24);
        layout!(session::SessionApi, pengvin_session_api_t, 40,
            request_exit: 8, canvas_release: 16, to_title_path: 24, to_host_path: 32,
        );
        layout!(regions::MemoryRegion, pengvin_memory_region_t, 48,
            size: 0, owner: 4, base: 8, allocation_base: 16, region_size: 24, state: 32,
            protect: 36, allocation_protect: 40, kind: 44,
        );
        layout!(regions::RegionsApi, pengvin_regions_api_t, 16, query: 8);
        layout!(detours::DetourDesc, pengvin_detour_desc_t, 48,
            size: 0, flags: 4, target: 8, expected: 16, expected_len: 24, detour: 32,
            out_original: 40,
        );
        layout!(detours::DetoursApi, pengvin_detours_api_t, 40,
            install: 8, remove: 16, set_enabled: 24, set_target_enabled: 32,
        );
        layout!(code::CodePatch, pengvin_code_patch_t, 40,
            size: 0, len: 4, addr: 8, expected: 16, bytes: 24, out_previous: 32,
        );
        layout!(code::CodeApi, pengvin_code_api_t, 56,
            near_alloc: 8, near_protect: 16, near_free: 24, patch_paused: 32,
            add_function_table: 40, delete_function_table: 48,
        );
        layout!(input::PointerView, pengvin_pointer_view_t, 32,
            size: 0, flags: 4, x: 8, y: 12, picture: 16,
        );
        layout!(input::InputMoreApi, pengvin_input_more_api_t, 40,
            mouse_buttons: 8, pad_extras: 16, pointer_view: 24, rumble: 32,
        );
        layout!(pause::PauseMenuApi, pengvin_pause_menu_api_t, 24, row_owner: 8, claim_row: 16);
        layout!(commands::CommandDesc, pengvin_command_desc_t, 80, callback: 56, release: 72);
        layout!(screens::ScreensApi, pengvin_screens_api_t, 32);
        layout!(programs::ProgramsApi, pengvin_programs_api_t, 16);
        layout!(screens::ScreenWatcher, pengvin_screen_watcher_t, 40, on_read: 32);
        layout!(screens::ScreenPaint, pengvin_screen_paint_t, 64,
            screen: 24, pixels: 32, flags: 40, when: 56,
        );
        layout!(screens::ScreenPoint, pengvin_screen_point_t, 12, colour: 8);
        layout!(programs::ProgramRun, pengvin_program_run_t, 32,
            argv: 8, input: 16, extra: 20, flags: 24,
        );
        layout!(programs::ProgramStarted, pengvin_program_started_t, 48, output: 8, extra: 16);
        layout!(ext::FibersApi, pengvin_fibers_api_t, 32);
        layout!(ext::Draw2dApi, pengvin_draw2d_api_t, 80);
        layout!(ext::InputExtApi, pengvin_input_ext_api_t, 56);
        layout!(ext::NativesExtApi, pengvin_natives_ext_api_t, 32);
        layout!(ActionsExtApi, pengvin_actions_ext_api_t, 32);
        layout!(MemoryExtApi, pengvin_memory_ext_api_t, 56);
        layout!(ExternalOverlayFrame, pengvin_external_overlay_frame_t, 48,
            width: 0, height: 4, generation: 8, rgba_ptr: 16, rgba_len: 24, placement: 32,
        );
        layout!(GpuExtApi, pengvin_gpu_ext_api_t, 128);
        layout!(ModCallbacks, pengvin_mod_callbacks_t, 64,
            size: 0, user: 8, tick: 16, overlay: 24, on_key: 32, on_mouse: 40, on_gamepad: 48,
            shutdown: 56,
        );
        layout!(Overlay, pengvin_overlay_t, 208,
            size: 0, ctx: 8, width: 16, height: 20, rect: 24, outline: 32, line: 40, text: 48,
            measure: 56, image: 64, push_clip: 72, pop_clip: 80, canvas_create: 88,
            canvas_update: 96, canvas_draw: 104, canvas_destroy: 112, image_add: 120,
            image_release: 128, image_load_memory: 136, image_draw_memory: 144,
            image_release_memory: 152, canvas_update_rect: 160, canvas_draw_add: 168,
            circle: 176, triangle: 184, rect_gradient: 192, draw_mesh: 200,
        );
        layout!(MeshVertex, pengvin_mesh_vertex_t, 32);
        layout!(KeyChord, pengvin_key_chord_t, 2, vk: 0, modifiers: 1);
        layout!(PadChord, pengvin_pad_chord_t, 4, buttons: 0);
        layout!(ActionDesc, pengvin_action_desc_t, 80,
            size: 0, id: 8, label: 24, description: 40, default_key: 56, consume: 58,
            default_pad: 60, callback: 64, user: 72,
        );
        layout!(Pad, pengvin_pad_t, 28, buttons: 0, left_trigger: 4, right_y: 24);
        layout!(Regs, pengvin_regs_t, 0x190,
            xmm: 0x000, rsp: 0x100, r15: 0x108, r14: 0x110, r13: 0x118, r12: 0x120, rbp: 0x128,
            rdi: 0x130, rsi: 0x138, rbx: 0x140, r11: 0x148, r10: 0x150, r9: 0x158, r8: 0x160,
            rdx: 0x168, rcx: 0x170, rax: 0x178, flags: 0x180, ret: 0x188,
        );
        layout!(FileWatcher, pengvin_file_watcher_t, 48,
            size: 0, on_open: 8, on_close: 16, before_read: 24, after_read: 32, on_object: 40,
        );
        layout!(ReadInfo, pengvin_read_info_t, 64,
            size: 0, path_kind: 4, compression: 8, offset: 16, source_size: 24,
            destination_size: 32, destination: 40, name: 48, name_len: 56,
        );
        layout!(ReadPlan, pengvin_read_plan_t, 24, kind: 0, len: 8, cookie: 16);
        layout!(PreUpscaleFrame, pengvin_pre_upscale_frame_t, 80,
            size: 0, device: 8, cmd: 32, color_image: 40, output_image: 72,
        );
        layout!(layers::TextureLayer, pengvin_texture_layer_t, 40, boxes: 32);
        layout!(TextureLayersApi, pengvin_texture_layers_api_t, 32);
        check("PENGVIN_MOD_ABI_VERSION", ABI_VERSION as usize);
        check("PENGVIN_MOD_ABI_MINOR", ABI_MINOR as usize);
        check("PENGVIN_SCREEN_WATCHER_SIZE_V1_4", screens::ScreenWatcher::SIZE_V1_4 as usize);
        check("PENGVIN_SCREEN_PAINT_SIZE_V1_4", screens::ScreenPaint::SIZE_V1_4 as usize);
        check("PENGVIN_SCREEN_PAINT_BLEND", screens::ScreenPaint::BLEND as usize);
        check("PENGVIN_SCREEN_PAINT_MOST_POINTS", screens::ScreenPaint::MOST_POINTS as usize);
        check("PENGVIN_PROGRAM_RUN_SIZE_V1_4", programs::ProgramRun::SIZE_V1_4 as usize);
        check("PENGVIN_PROGRAM_STARTED_SIZE_V1_4", programs::ProgramStarted::SIZE_V1_4 as usize);
        check("PENGVIN_PROGRAM_RUN_MOST_EXTRA", programs::ProgramRun::MOST_EXTRA as usize);
        check("PENGVIN_PROGRAM_NETWORK", programs::ProgramRun::NETWORK as usize);
        check("PENGVIN_FILE_WATCHER_SIZE_V1", FileWatcher::SIZE_V1 as usize);
        check("PENGVIN_FILE_WATCHER_SIZE_V1_6", FileWatcher::SIZE_V1_6 as usize);
        for (name, value) in [
            ("PENGVIN_MEM_COMMIT", regions::MEM_COMMIT),
            ("PENGVIN_MEM_RESERVE", regions::MEM_RESERVE),
            ("PENGVIN_MEM_FREE", regions::MEM_FREE),
            ("PENGVIN_MEM_PRIVATE", regions::MEM_PRIVATE),
            ("PENGVIN_MEM_MAPPED", regions::MEM_MAPPED),
            ("PENGVIN_MEM_IMAGE", regions::MEM_IMAGE),
            ("PENGVIN_REGION_OWNER_TITLE", regions::OWNER_TITLE),
            ("PENGVIN_REGION_OWNER_IMAGE", regions::OWNER_IMAGE),
            ("PENGVIN_REGION_OWNER_HOST", regions::OWNER_HOST),
            ("PENGVIN_HOOK_OK", detours::HOOK_OK),
            ("PENGVIN_HOOK_INVALID", detours::HOOK_INVALID),
            ("PENGVIN_HOOK_BYTES_DIFFER", detours::HOOK_BYTES_DIFFER),
            ("PENGVIN_HOOK_UNSUPPORTED", detours::HOOK_UNSUPPORTED),
            ("PENGVIN_HOOK_NO_MEMORY", detours::HOOK_NO_MEMORY),
            ("PENGVIN_HOOK_BUSY", detours::HOOK_BUSY),
            ("PENGVIN_HOOK_TAKEN", detours::HOOK_TAKEN),
            ("PENGVIN_HOOK_NOT_FOUND", detours::HOOK_NOT_FOUND),
            ("PENGVIN_CODE_OK", code::CODE_OK),
            ("PENGVIN_CODE_INVALID", code::CODE_INVALID),
            ("PENGVIN_CODE_MISMATCH", code::CODE_MISMATCH),
            ("PENGVIN_CODE_BUSY", code::CODE_BUSY),
            ("PENGVIN_CODE_FAILED", code::CODE_FAILED),
            ("PENGVIN_CODE_PATCH_MAX", code::CODE_PATCH_MAX),
            ("PENGVIN_MOUSE_LEFT", input::MOUSE_LEFT),
            ("PENGVIN_MOUSE_RIGHT", input::MOUSE_RIGHT),
            ("PENGVIN_MOUSE_MIDDLE", input::MOUSE_MIDDLE),
            ("PENGVIN_MOUSE_X1", input::MOUSE_X1),
            ("PENGVIN_MOUSE_X2", input::MOUSE_X2),
            ("PENGVIN_PAD_EXTRA_GUIDE", input::PAD_EXTRA_GUIDE),
            ("PENGVIN_PAD_EXTRA_TOUCHPAD", input::PAD_EXTRA_TOUCHPAD),
            ("PENGVIN_PAD_EXTRA_CREATE", input::PAD_EXTRA_CREATE),
            ("PENGVIN_POINTER_IN_WINDOW", input::POINTER_IN_WINDOW),
            ("PENGVIN_POINTER_IN_PICTURE", input::POINTER_IN_PICTURE),
            ("PENGVIN_PAUSE_ROW_TITLE", pause::PAUSE_ROW_TITLE),
            ("PENGVIN_PAUSE_ROW_HOST", pause::PAUSE_ROW_HOST),
            ("PENGVIN_PAUSE_ROW_THIS", pause::PAUSE_ROW_THIS),
            ("PENGVIN_PAUSE_ROW_OTHER", pause::PAUSE_ROW_OTHER),
            ("PENGVIN_WINDOW_FOCUSED", keyboard::WINDOW_FOCUSED),
            ("PENGVIN_WINDOW_VISIBLE", keyboard::WINDOW_VISIBLE),
            ("PENGVIN_WINDOW_OCCLUDED", keyboard::WINDOW_OCCLUDED),
            ("PENGVIN_WINDOW_OCCLUSION_KNOWN", keyboard::WINDOW_OCCLUSION_KNOWN),
            ("PENGVIN_SAVE_BLOB_MOST", saves::SAVE_BLOB_MOST),
        ] {
            check(name, value as usize);
        }
        check("-PENGVIN_SAVE_ABSENT", (-saves::SAVE_ABSENT) as usize);
        check("-PENGVIN_SAVE_FAILED", (-saves::SAVE_FAILED) as usize);

        let mut cc = Command::new("cc")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/include"))
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-x", "c", "-fsyntax-only", "-"])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("invoke cc");
        cc.stdin.take().unwrap().write_all(header.as_bytes()).unwrap();
        let out = cc.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

        // Pin external ABI constants (GameInput buttons, Win32 VKs, ABI v1 masks).
        assert_eq!(
            [BLOCK_KEYBOARD, BLOCK_PAD_NAV, BLOCK_ALL_PAD, BLOCK_MOUSE],
            [1, 2, 4, 8]
        );
        assert_eq!([MOD_CTRL, MOD_SHIFT, MOD_ALT], [1, 2, 4]);
        assert_eq!(
            [
                PAD_MENU,
                PAD_VIEW,
                PAD_A,
                PAD_B,
                PAD_X,
                PAD_Y,
                PAD_DPAD_UP,
                PAD_DPAD_DOWN,
                PAD_DPAD_LEFT,
                PAD_DPAD_RIGHT,
                PAD_LEFT_SHOULDER,
                PAD_RIGHT_SHOULDER,
                PAD_LEFT_THUMB,
                PAD_RIGHT_THUMB,
            ],
            [
                0x0001, 0x0002, 0x0004, 0x0008, 0x0010, 0x0020, 0x0040, 0x0080, 0x0100, 0x0200,
                0x0400, 0x0800, 0x1000, 0x2000,
            ]
        );
        assert_eq!((VK_F8, VK_GAMEPAD_A, VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON), (0x77, 0xC3, 0xD2));
        assert_eq!([EVENT_DEFERRED, EVENT_EXCLUDE_SELF], [1, 2]);
        assert_eq!(
            [
                PATH_DSTORAGE,
                PATH_READFILE,
                PLAN_AS_USUAL,
                PLAN_PREFIX,
                PLAN_SKIP,
                COMPRESSION_NONE,
                COMPRESSION_ZLIB,
                COMPRESSION_BCPACK,
            ],
            [0, 1, 0, 1, 2, 0, 1, 2]
        );
    }

    #[test]
    fn utf8_borrow_validation_rejects_null_overlong_and_invalid_utf8() {
        let valid = "hud";
        let bad = [0xFF_u8, 0xFE];
        let cases = [
            ("empty_null", Utf8::empty(), 8, Some("")),
            (
                "nonempty_null",
                Utf8 {
                    data: std::ptr::null(),
                    len: 3,
                },
                8,
                None,
            ),
            ("exact_limit", Utf8::new(valid), 3, Some("hud")),
            ("over_limit", Utf8::new(valid), 2, None),
            (
                "invalid_utf8",
                Utf8 {
                    data: bad.as_ptr(),
                    len: bad.len(),
                },
                8,
                None,
            ),
        ];
        for (name, view, limit, want) in cases {
            // SAFETY: non-null pointers in `cases` refer to live local bindings.
            assert_eq!(unsafe { view.text(limit) }, want, "case {name}");
        }
    }
}
