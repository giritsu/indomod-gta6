//! Native Linux Mod ABI v1 and safe Rust SDK for PengVIn.
//!
//! A native mod is a Linux x86-64 `cdylib` exporting [`pengvin_mod_entry`](EntryFn).
//! Rust mods implement [`NativeMod`] and invoke [`declare_mod!`] to export the entry point with
//! automatic panic guards across every `extern "C"` boundary. C/C++ mods include
//! `include/pengvin_mod.h`.

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

pub mod actions;
pub mod audio;
pub mod config;
pub mod events;
pub mod ext;
pub mod gate;
pub mod gpu;
pub mod hooks;
pub mod input;
pub mod layers;
pub mod overlay;
pub mod programs;
pub mod screens;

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
/// names the interface it needs as `abi = "1.4"` in `mod.toml`; a host refuses one newer than this.
/// Raise it with the `// ABI v1.N` fields appended to [`HostApi`].
pub const ABI_MINOR: u32 = 4;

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
        if api.is_null() {
            return None;
        }
        // SAFETY: read only the leading header fields before forming a full `&HostApi`.
        let abi_version = unsafe { (&raw const (*api).abi_version).read() };
        let size = unsafe { (&raw const (*api).size).read() };
        let v1_2 = std::mem::offset_of!(HostApi, texture_layers);
        if abi_version != ABI_VERSION || (size as usize) < v1_2 {
            return None;
        }
        if (size as usize) < size_of::<HostApi>() {
            let v1_3 = std::mem::offset_of!(HostApi, screens);
            let known = if (size as usize) < v1_3 { v1_2 } else { v1_3 };
            let full = Box::leak(Box::new(std::mem::MaybeUninit::<HostApi>::uninit())).as_mut_ptr();
            // SAFETY: the host has the fields up to `known`, and every field after them is written
            // here.
            unsafe {
                std::ptr::copy_nonoverlapping(api.cast::<u8>(), full.cast::<u8>(), known);
                if known < v1_3 {
                    (&raw mut (*full).texture_layers).write(TextureLayersApi::unsupported(0));
                }
                (&raw mut (*full).screens).write(screens::ScreensApi::unsupported(0));
                (&raw mut (*full).programs).write(programs::ProgramsApi::unsupported(0));
            }
            return Some(Self { raw: full });
        }
        Some(Self { raw: api })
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

unsafe extern "C" fn trampoline_tick<T: NativeMod>(
    user: usize,
    frame: u32,
    dt: f64,
    player_ready: bool,
) {
    if user == 0 {
        return;
    }
    // SAFETY: `user` is the live `Box<ModInstance<T>>` installed in `run_entry`.
    let inst = unsafe { &*(user as *const ModInstance<T>) };
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        inst.state.tick(frame, dt, player_ready);
    })) {
        log_panic(inst.host, "tick", payload);
    }
}

unsafe extern "C" fn trampoline_overlay<T: NativeMod>(user: usize, surface: *const Overlay) {
    if user == 0 || surface.is_null() {
        return;
    }
    // SAFETY: read only the leading `size` field before forming a full `&Overlay`.
    let surface_size = unsafe { (&raw const (*surface).size).read() };
    if (surface_size as usize) < size_of::<Overlay>() {
        return;
    }
    // SAFETY: `user` is live until `shutdown`, and `surface` has been verified to cover `Overlay`.
    let inst = unsafe { &*(user as *const ModInstance<T>) };
    let overlay = unsafe { &*surface };
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        inst.state.overlay(overlay);
    })) {
        log_panic(inst.host, "overlay", payload);
    }
}

unsafe extern "C" fn trampoline_on_key<T: NativeMod>(
    user: usize,
    vk: u8,
    down: bool,
    repeats: u16,
    modifiers: u8,
) -> bool {
    if user == 0 {
        return false;
    }
    // SAFETY: `user` is the live `Box<ModInstance<T>>` installed in `run_entry`.
    let inst = unsafe { &*(user as *const ModInstance<T>) };
    match catch_unwind(AssertUnwindSafe(|| {
        inst.state.on_key(vk, down, repeats, modifiers)
    })) {
        Ok(consumed) => consumed,
        Err(payload) => {
            log_panic(inst.host, "on_key", payload);
            false
        }
    }
}

unsafe extern "C" fn trampoline_on_mouse<T: NativeMod>(
    user: usize,
    buttons: u8,
    dx: i32,
    dy: i32,
    wheel: i32,
) -> bool {
    if user == 0 {
        return false;
    }
    // SAFETY: `user` is the live `Box<ModInstance<T>>` installed in `run_entry`.
    let inst = unsafe { &*(user as *const ModInstance<T>) };
    match catch_unwind(AssertUnwindSafe(|| {
        inst.state.on_mouse(buttons, dx, dy, wheel)
    })) {
        Ok(consumed) => consumed,
        Err(payload) => {
            log_panic(inst.host, "on_mouse", payload);
            false
        }
    }
}

unsafe extern "C" fn trampoline_on_gamepad<T: NativeMod>(
    user: usize,
    slot: u32,
    connected: bool,
    pad: *mut Pad,
) -> u32 {
    if user == 0 || pad.is_null() {
        return 0;
    }
    // SAFETY: `user` is live until `shutdown`, and `pad` is exclusively borrowed for this call.
    let inst = unsafe { &*(user as *const ModInstance<T>) };
    let pad_ref = unsafe { &mut *pad };
    match catch_unwind(AssertUnwindSafe(|| {
        inst.state.on_gamepad(slot, connected, pad_ref)
    })) {
        Ok(consumed) => consumed,
        Err(payload) => {
            log_panic(inst.host, "on_gamepad", payload);
            0
        }
    }
}

unsafe extern "C" fn trampoline_shutdown<T: NativeMod>(user: usize) {
    if user == 0 {
        return;
    }
    let raw = user as *mut ModInstance<T>;
    // SAFETY: keep `raw` as a shared pointer until `shutdown()` finishes joining any worker
    // threads that may still read `&self` pointers obtained during `register`.
    let host = unsafe { (&*raw).host };
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `raw` remains live and shared for the duration of `shutdown()`.
        unsafe { &*raw }.state.shutdown();
    })) {
        log_panic(host, "shutdown", payload);
    }
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `shutdown()` has completed and no other callbacks or worker threads remain.
        drop(unsafe { Box::from_raw(raw) });
    })) {
        log_panic(host, "drop", payload);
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
    let Some(host) = (unsafe { Host::from_raw(host_ptr) }) else {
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

    let state = match catch_unwind(AssertUnwindSafe(|| T::init(host))) {
        Ok(Ok(state)) => state,
        Ok(Err(err)) => {
            host.log(LogLevel::Error, &err);
            return false;
        }
        Err(payload) => {
            log_panic(host, "init", payload);
            return false;
        }
    };

    // Convert to a raw pointer before `register` so any raw pointers derived from `&self`
    // inside `register` are never invalidated by a subsequent `Box` move.
    let raw = Box::into_raw(Box::new(ModInstance { host, state }));
    let reg_result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `raw` is heap-allocated and initialized for the duration of `register`.
        unsafe { &*raw }.state.register(host)
    }));
    match reg_result {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            host.log(LogLevel::Error, &err);
            let _ = catch_unwind(AssertUnwindSafe(|| {
                // SAFETY: `register` failed and `raw` is never exposed to callbacks.
                drop(unsafe { Box::from_raw(raw) });
            }));
            return false;
        }
        Err(payload) => {
            log_panic(host, "register", payload);
            let _ = catch_unwind(AssertUnwindSafe(|| {
                // SAFETY: `register` panicked and `raw` is never exposed to callbacks.
                drop(unsafe { Box::from_raw(raw) });
            }));
            return false;
        }
    }

    callbacks.user = raw as usize;
    callbacks.tick = Some(trampoline_tick::<T>);
    callbacks.overlay = T::HAS_OVERLAY.then_some(trampoline_overlay::<T>);
    callbacks.on_key = T::HAS_KEY_LISTENER.then_some(trampoline_on_key::<T>);
    callbacks.on_mouse = T::HAS_MOUSE_LISTENER.then_some(trampoline_on_mouse::<T>);
    callbacks.on_gamepad = T::HAS_GAMEPAD_LISTENER.then_some(trampoline_on_gamepad::<T>);
    callbacks.shutdown = Some(trampoline_shutdown::<T>);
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
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;

    use super::*;
    use crate::actions::{ActionDesc, ActionId, ActionsApi, ActionsExtApi, KeyChord, PadChord};
    use crate::audio::AudioApi;
    use crate::config::{ConfigApi, ConfigId};
    use crate::events::{
        COMPRESSION_BCPACK, COMPRESSION_NONE, COMPRESSION_ZLIB, EVENT_DEFERRED, EVENT_EXCLUDE_SELF,
        EventsApi, FileWatcher, PATH_DSTORAGE, PATH_READFILE, PLAN_AS_USUAL, PLAN_PREFIX,
        PLAN_SKIP, PreUpscaleFrame, ReadInfo, ReadPlan, WorldApi,
    };
    use crate::gpu::{
        CardGrabNotifyFn, CardGrabTakeFn, CustomBc7PatchFn, ExternalOverlayFrame,
        ExternalOverlayProviderFn, GpuExtApi,
    };
    use crate::hooks::{
        GuardedFn, HooksApi, MemoryApi, MemoryExtApi, NativesApi, Regs, ScriptObserverFn,
    };
    use crate::input::{
        BLOCK_ALL_PAD, BLOCK_KEYBOARD, BLOCK_MOUSE, BLOCK_PAD_NAV, InputApi, MOD_ALT, MOD_CTRL,
        MOD_SHIFT, PAD_A, PAD_B, PAD_DPAD_DOWN, PAD_DPAD_LEFT, PAD_DPAD_RIGHT, PAD_DPAD_UP,
        PAD_LEFT_SHOULDER, PAD_LEFT_THUMB, PAD_MENU, PAD_RIGHT_SHOULDER, PAD_RIGHT_THUMB,
        PAD_VIEW, PAD_X, PAD_Y, Pad, VK_F8, VK_GAMEPAD_A, VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON,
    };
    use crate::overlay::{MeshVertex, Overlay};

    #[test]
    fn abi_v1_struct_sizes_and_key_offsets() {
        assert_eq!(ABI_VERSION, 1);
        // Appending to HostApi changes the size pinned below and means raising ABI_MINOR with it.
        assert_eq!((ABI_MINOR, size_of::<HostApi>()), (4, 1216));
        assert_eq!(ENTRY_SYMBOL, b"pengvin_mod_entry\0");

        let host_offsets = [
            ("HostApi.abi_version", offset_of!(HostApi, abi_version), 0),
            ("HostApi.size", offset_of!(HostApi, size), 4),
            ("HostApi.title_base", offset_of!(HostApi, title_base), 8),
            ("HostApi.title_image_size", offset_of!(HostApi, title_image_size), 16),
            ("HostApi.title_timestamp", offset_of!(HostApi, title_timestamp), 20),
            ("HostApi.mod_id", offset_of!(HostApi, mod_id), 24),
            ("HostApi.data_dir", offset_of!(HostApi, data_dir), 40),
            ("HostApi.ctx", offset_of!(HostApi, ctx), 56),
            ("HostApi.log", offset_of!(HostApi, log), 64),
            ("HostApi.toast", offset_of!(HostApi, toast), 72),
            ("HostApi.actions", offset_of!(HostApi, actions), 80),
            ("HostApi.config", offset_of!(HostApi, config), 96),
            ("HostApi.natives", offset_of!(HostApi, natives), 208),
            ("HostApi.memory", offset_of!(HostApi, memory), 248),
            ("HostApi.hooks", offset_of!(HostApi, hooks), 304),
            ("HostApi.input", offset_of!(HostApi, input), 368),
            ("HostApi.audio", offset_of!(HostApi, audio), 440),
            ("HostApi.events", offset_of!(HostApi, events), 616),
            ("HostApi.world", offset_of!(HostApi, world), 648),
            ("HostApi.mod_dir", offset_of!(HostApi, mod_dir), 704),
            ("HostApi.actions_ext", offset_of!(HostApi, actions_ext), 720),
            ("HostApi.memory_ext", offset_of!(HostApi, memory_ext), 752),
            ("HostApi.gpu_ext", offset_of!(HostApi, gpu_ext), 808),
            ("HostApi.fibers", offset_of!(HostApi, fibers), 936),
            ("HostApi.draw2d", offset_of!(HostApi, draw2d), 968),
            ("HostApi.input_ext", offset_of!(HostApi, input_ext), 1048),
            ("HostApi.natives_ext", offset_of!(HostApi, natives_ext), 1104),
            ("HostApi.texture_layers", offset_of!(HostApi, texture_layers), 1136),
            ("HostApi.screens", offset_of!(HostApi, screens), 1168),
            ("HostApi.programs", offset_of!(HostApi, programs), 1200),
            ("HostApi size", size_of::<HostApi>(), 1216),
            ("ScreensApi size", size_of::<screens::ScreensApi>(), 32),
            ("ProgramsApi size", size_of::<programs::ProgramsApi>(), 16),
            ("ScreenWatcher.on_read", offset_of!(screens::ScreenWatcher, on_read), 32),
            ("ScreenWatcher size", size_of::<screens::ScreenWatcher>(), 40),
            ("ScreenPaint.screen", offset_of!(screens::ScreenPaint, screen), 24),
            ("ScreenPaint.pixels", offset_of!(screens::ScreenPaint, pixels), 32),
            ("ScreenPaint.flags", offset_of!(screens::ScreenPaint, flags), 40),
            ("ScreenPaint.when", offset_of!(screens::ScreenPaint, when), 56),
            ("ScreenPaint size", size_of::<screens::ScreenPaint>(), 64),
            ("ScreenPoint.colour", offset_of!(screens::ScreenPoint, colour), 8),
            ("ScreenPoint size", size_of::<screens::ScreenPoint>(), 12),
            ("ProgramRun.argv", offset_of!(programs::ProgramRun, argv), 8),
            ("ProgramRun.input", offset_of!(programs::ProgramRun, input), 16),
            ("ProgramRun.extra", offset_of!(programs::ProgramRun, extra), 20),
            ("ProgramRun.flags", offset_of!(programs::ProgramRun, flags), 24),
            ("ProgramRun size", size_of::<programs::ProgramRun>(), 32),
            ("ProgramStarted.output", offset_of!(programs::ProgramStarted, output), 8),
            ("ProgramStarted.extra", offset_of!(programs::ProgramStarted, extra), 16),
            ("ProgramStarted size", size_of::<programs::ProgramStarted>(), 48),
            ("FibersApi size", size_of::<ext::FibersApi>(), 32),
            ("Draw2dApi size", size_of::<ext::Draw2dApi>(), 80),
            ("InputExtApi size", size_of::<ext::InputExtApi>(), 56),
            ("NativesExtApi size", size_of::<ext::NativesExtApi>(), 32),
            ("HostApi align", align_of::<HostApi>(), 8),
            ("ActionsExtApi size", size_of::<ActionsExtApi>(), 32),
            ("MemoryExtApi size", size_of::<MemoryExtApi>(), 56),
            ("ExternalOverlayFrame.width", offset_of!(ExternalOverlayFrame, width), 0),
            ("ExternalOverlayFrame.height", offset_of!(ExternalOverlayFrame, height), 4),
            ("ExternalOverlayFrame.generation", offset_of!(ExternalOverlayFrame, generation), 8),
            ("ExternalOverlayFrame.rgba_ptr", offset_of!(ExternalOverlayFrame, rgba_ptr), 16),
            ("ExternalOverlayFrame.rgba_len", offset_of!(ExternalOverlayFrame, rgba_len), 24),
            ("ExternalOverlayFrame.placement", offset_of!(ExternalOverlayFrame, placement), 32),
            ("ExternalOverlayFrame size", size_of::<ExternalOverlayFrame>(), 48),
            ("GpuExtApi size", size_of::<GpuExtApi>(), 128),
        ];
        for (name, got, want) in host_offsets {
            assert_eq!(got, want, "{name}");
        }

        let callback_offsets = [
            ("ModCallbacks.size", offset_of!(ModCallbacks, size), 0),
            ("ModCallbacks.user", offset_of!(ModCallbacks, user), 8),
            ("ModCallbacks.tick", offset_of!(ModCallbacks, tick), 16),
            ("ModCallbacks.overlay", offset_of!(ModCallbacks, overlay), 24),
            ("ModCallbacks.on_key", offset_of!(ModCallbacks, on_key), 32),
            ("ModCallbacks.on_mouse", offset_of!(ModCallbacks, on_mouse), 40),
            ("ModCallbacks.on_gamepad", offset_of!(ModCallbacks, on_gamepad), 48),
            ("ModCallbacks.shutdown", offset_of!(ModCallbacks, shutdown), 56),
            ("ModCallbacks size", size_of::<ModCallbacks>(), 64),
            ("ModCallbacks align", align_of::<ModCallbacks>(), 8),
        ];
        for (name, got, want) in callback_offsets {
            assert_eq!(got, want, "{name}");
        }

        let overlay_offsets = [
            ("Overlay.size", offset_of!(Overlay, size), 0),
            ("Overlay.ctx", offset_of!(Overlay, ctx), 8),
            ("Overlay.width", offset_of!(Overlay, width), 16),
            ("Overlay.height", offset_of!(Overlay, height), 20),
            ("Overlay.rect", offset_of!(Overlay, rect), 24),
            ("Overlay.outline", offset_of!(Overlay, outline), 32),
            ("Overlay.line", offset_of!(Overlay, line), 40),
            ("Overlay.text", offset_of!(Overlay, text), 48),
            ("Overlay.measure", offset_of!(Overlay, measure), 56),
            ("Overlay.image", offset_of!(Overlay, image), 64),
            ("Overlay.push_clip", offset_of!(Overlay, push_clip), 72),
            ("Overlay.pop_clip", offset_of!(Overlay, pop_clip), 80),
            ("Overlay.canvas_create", offset_of!(Overlay, canvas_create), 88),
            ("Overlay.canvas_update", offset_of!(Overlay, canvas_update), 96),
            ("Overlay.canvas_draw", offset_of!(Overlay, canvas_draw), 104),
            ("Overlay.canvas_destroy", offset_of!(Overlay, canvas_destroy), 112),
            ("Overlay.image_add", offset_of!(Overlay, image_add), 120),
            ("Overlay.image_release", offset_of!(Overlay, image_release), 128),
            ("Overlay.image_load_memory", offset_of!(Overlay, image_load_memory), 136),
            ("Overlay.image_draw_memory", offset_of!(Overlay, image_draw_memory), 144),
            ("Overlay.image_release_memory", offset_of!(Overlay, image_release_memory), 152),
            ("Overlay.canvas_update_rect", offset_of!(Overlay, canvas_update_rect), 160),
            ("Overlay.canvas_draw_add", offset_of!(Overlay, canvas_draw_add), 168),
            ("Overlay.circle", offset_of!(Overlay, circle), 176),
            ("Overlay.triangle", offset_of!(Overlay, triangle), 184),
            ("Overlay.rect_gradient", offset_of!(Overlay, rect_gradient), 192),
            ("Overlay.draw_mesh", offset_of!(Overlay, draw_mesh), 200),
            ("Overlay size", size_of::<Overlay>(), 208),
            ("MeshVertex size", size_of::<MeshVertex>(), 32),
        ];
        for (name, got, want) in overlay_offsets {
            assert_eq!(got, want, "{name}");
        }

        let action_and_pad_offsets = [
            ("KeyChord.vk", offset_of!(KeyChord, vk), 0),
            ("KeyChord.modifiers", offset_of!(KeyChord, modifiers), 1),
            ("KeyChord size", size_of::<KeyChord>(), 2),
            ("PadChord.buttons", offset_of!(PadChord, buttons), 0),
            ("PadChord size", size_of::<PadChord>(), 4),
            ("ActionDesc.size", offset_of!(ActionDesc, size), 0),
            ("ActionDesc.id", offset_of!(ActionDesc, id), 8),
            ("ActionDesc.label", offset_of!(ActionDesc, label), 24),
            ("ActionDesc.description", offset_of!(ActionDesc, description), 40),
            ("ActionDesc.default_key", offset_of!(ActionDesc, default_key), 56),
            ("ActionDesc.consume", offset_of!(ActionDesc, consume), 58),
            ("ActionDesc.default_pad", offset_of!(ActionDesc, default_pad), 60),
            ("ActionDesc.callback", offset_of!(ActionDesc, callback), 64),
            ("ActionDesc.user", offset_of!(ActionDesc, user), 72),
            ("ActionDesc size", size_of::<ActionDesc>(), 80),
            ("Pad.buttons", offset_of!(Pad, buttons), 0),
            ("Pad.left_trigger", offset_of!(Pad, left_trigger), 4),
            ("Pad.right_y", offset_of!(Pad, right_y), 24),
            ("Pad size", size_of::<Pad>(), 28),
        ];
        for (name, got, want) in action_and_pad_offsets {
            assert_eq!(got, want, "{name}");
        }

        let regs_offsets = [
            ("Regs.xmm", offset_of!(Regs, xmm), 0x000),
            ("Regs.rsp", offset_of!(Regs, rsp), 0x100),
            ("Regs.r15", offset_of!(Regs, r15), 0x108),
            ("Regs.r14", offset_of!(Regs, r14), 0x110),
            ("Regs.r13", offset_of!(Regs, r13), 0x118),
            ("Regs.r12", offset_of!(Regs, r12), 0x120),
            ("Regs.rbp", offset_of!(Regs, rbp), 0x128),
            ("Regs.rdi", offset_of!(Regs, rdi), 0x130),
            ("Regs.rsi", offset_of!(Regs, rsi), 0x138),
            ("Regs.rbx", offset_of!(Regs, rbx), 0x140),
            ("Regs.r11", offset_of!(Regs, r11), 0x148),
            ("Regs.r10", offset_of!(Regs, r10), 0x150),
            ("Regs.r9", offset_of!(Regs, r9), 0x158),
            ("Regs.r8", offset_of!(Regs, r8), 0x160),
            ("Regs.rdx", offset_of!(Regs, rdx), 0x168),
            ("Regs.rcx", offset_of!(Regs, rcx), 0x170),
            ("Regs.rax", offset_of!(Regs, rax), 0x178),
            ("Regs.flags", offset_of!(Regs, flags), 0x180),
            ("Regs.ret", offset_of!(Regs, ret), 0x188),
            ("Regs size", size_of::<Regs>(), 0x190),
            ("Regs align", align_of::<Regs>(), 8),
        ];
        for (name, got, want) in regs_offsets {
            assert_eq!(got, want, "{name}");
        }

        let world_offsets = [
            ("FileWatcher.size", offset_of!(FileWatcher, size), 0),
            ("FileWatcher.on_open", offset_of!(FileWatcher, on_open), 8),
            ("FileWatcher.on_close", offset_of!(FileWatcher, on_close), 16),
            ("FileWatcher.before_read", offset_of!(FileWatcher, before_read), 24),
            ("FileWatcher.after_read", offset_of!(FileWatcher, after_read), 32),
            ("FileWatcher size", size_of::<FileWatcher>(), 40),
            ("ReadInfo.size", offset_of!(ReadInfo, size), 0),
            ("ReadInfo.path_kind", offset_of!(ReadInfo, path_kind), 4),
            ("ReadInfo.compression", offset_of!(ReadInfo, compression), 8),
            ("ReadInfo.offset", offset_of!(ReadInfo, offset), 16),
            ("ReadInfo.source_size", offset_of!(ReadInfo, source_size), 24),
            ("ReadInfo.destination_size", offset_of!(ReadInfo, destination_size), 32),
            ("ReadInfo.destination", offset_of!(ReadInfo, destination), 40),
            ("ReadInfo.name", offset_of!(ReadInfo, name), 48),
            ("ReadInfo.name_len", offset_of!(ReadInfo, name_len), 56),
            ("ReadInfo size", size_of::<ReadInfo>(), 64),
            ("ReadPlan.kind", offset_of!(ReadPlan, kind), 0),
            ("ReadPlan.len", offset_of!(ReadPlan, len), 8),
            ("ReadPlan.cookie", offset_of!(ReadPlan, cookie), 16),
            ("ReadPlan size", size_of::<ReadPlan>(), 24),
            ("PreUpscaleFrame.size", offset_of!(PreUpscaleFrame, size), 0),
            ("PreUpscaleFrame.device", offset_of!(PreUpscaleFrame, device), 8),
            ("PreUpscaleFrame.cmd", offset_of!(PreUpscaleFrame, cmd), 32),
            ("PreUpscaleFrame.color_image", offset_of!(PreUpscaleFrame, color_image), 40),
            ("PreUpscaleFrame.output_image", offset_of!(PreUpscaleFrame, output_image), 72),
            ("PreUpscaleFrame size", size_of::<PreUpscaleFrame>(), 80),
        ];
        for (name, got, want) in world_offsets {
            assert_eq!(got, want, "{name}");
        }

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

    struct MockLog {
        entries: Mutex<Vec<(LogLevel, String)>>,
    }

    impl MockLog {
        fn new() -> Self {
            Self {
                entries: Mutex::new(Vec::new()),
            }
        }

        fn entries(&self) -> Vec<(LogLevel, String)> {
            self.entries.lock().unwrap().clone()
        }
    }

    unsafe extern "C" fn stub_log(ctx: usize, level: u8, msg: Utf8) {
        let log = unsafe { &*(ctx as *const MockLog) };
        let text = unsafe { msg.text(4096) }.unwrap_or("<invalid>").to_owned();
        log.entries
            .lock()
            .unwrap()
            .push((LogLevel::from_u8(level), text));
    }
    unsafe extern "C" fn stub_toast(_: usize, _: Utf8, _: u32) {}
    unsafe extern "C" fn stub_action_reg(_: usize, _: *const ActionDesc) -> ActionId {
        0
    }
    unsafe extern "C" fn stub_cfg_bool(
        _: usize,
        _: Utf8,
        _: Utf8,
        _: Utf8,
        _: bool,
        _: Option<config::ConfigBoolFn>,
        _: usize,
    ) -> ConfigId {
        0
    }
    unsafe extern "C" fn stub_cfg_int(
        _: usize,
        _: Utf8,
        _: Utf8,
        _: Utf8,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: Option<config::ConfigIntFn>,
        _: usize,
    ) -> ConfigId {
        0
    }
    unsafe extern "C" fn stub_cfg_float(
        _: usize,
        _: Utf8,
        _: Utf8,
        _: Utf8,
        _: f64,
        _: f64,
        _: f64,
        _: f64,
        _: Option<config::ConfigFloatFn>,
        _: usize,
    ) -> ConfigId {
        0
    }
    unsafe extern "C" fn stub_cfg_choice(
        _: usize,
        _: Utf8,
        _: Utf8,
        _: Utf8,
        _: *const Utf8,
        _: usize,
        _: u32,
        _: Option<config::ConfigChoiceFn>,
        _: usize,
    ) -> ConfigId {
        0
    }
    unsafe extern "C" fn stub_cfg_button(
        _: usize,
        _: Utf8,
        _: Utf8,
        _: Utf8,
        _: Option<config::ConfigButtonFn>,
        _: usize,
    ) -> ConfigId {
        0
    }
    extern "C" fn stub_get_bool(_: usize, _: ConfigId) -> bool {
        false
    }
    extern "C" fn stub_set_bool(_: usize, _: ConfigId, _: bool) -> bool {
        false
    }
    extern "C" fn stub_get_int(_: usize, _: ConfigId) -> i64 {
        0
    }
    extern "C" fn stub_set_int(_: usize, _: ConfigId, _: i64) -> bool {
        false
    }
    extern "C" fn stub_get_float(_: usize, _: ConfigId) -> f64 {
        0.0
    }
    extern "C" fn stub_set_float(_: usize, _: ConfigId, _: f64) -> bool {
        false
    }
    extern "C" fn stub_get_choice(_: usize, _: ConfigId) -> u32 {
        0
    }
    extern "C" fn stub_set_choice(_: usize, _: ConfigId, _: u32) -> bool {
        false
    }
    unsafe extern "C" fn stub_resolve(_: Utf8) -> u64 {
        0
    }
    extern "C" fn stub_exists(_: u64) -> bool {
        false
    }
    unsafe extern "C" fn stub_invoke(
        _: u64,
        _: *const u64,
        _: usize,
        _: *mut u64,
        _: usize,
    ) -> bool {
        false
    }
    extern "C" fn stub_bool0() -> bool {
        false
    }
    unsafe extern "C" fn stub_read(_: usize, _: *mut u8, _: usize) -> bool {
        false
    }
    unsafe extern "C" fn stub_write(_: usize, _: *const u8, _: usize) -> bool {
        false
    }
    extern "C" fn stub_is_readable(_: usize, _: usize) -> bool {
        false
    }
    unsafe extern "C" fn stub_find_pattern(_: usize, _: usize, _: Utf8) -> usize {
        0
    }
    unsafe extern "C" fn stub_call_win64(
        _: usize,
        _: *const u64,
        _: usize,
        _: *mut u64,
        _: *mut u32,
    ) -> bool {
        false
    }
    extern "C" fn stub_usize0() -> usize {
        0
    }
    extern "C" fn stub_u32_0() -> u32 {
        0
    }
    unsafe extern "C" fn stub_stage_patch(
        _: usize,
        _: usize,
        _: *const u8,
        _: *const u8,
        _: usize,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_stage_entry(
        _: usize,
        _: usize,
        _: *const u8,
        _: usize,
        _: Option<hooks::HookCallback>,
        _: Option<hooks::HookCallback>,
        _: usize,
        _: *const u64,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_stage_call(
        _: usize,
        _: usize,
        _: usize,
        _: Option<hooks::HookCallback>,
        _: Option<hooks::HookCallback>,
        _: usize,
        _: *const u64,
        _: bool,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_install_detour(
        _: usize,
        _: usize,
        _: *const u8,
        _: usize,
        _: usize,
        _: *mut usize,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_remove_detour(_: usize, _: usize) -> bool {
        false
    }
    extern "C" fn stub_trampoline(_: usize) -> usize {
        0
    }
    unsafe extern "C" fn stub_alloc_stub(_: *const u8, _: usize) -> usize {
        0
    }
    extern "C" fn stub_focus(_: usize, _: bool) -> bool {
        false
    }
    extern "C" fn stub_block(_: usize, _: u32) {}
    extern "C" fn stub_key_down(_: u8) -> bool {
        false
    }
    unsafe extern "C" fn stub_pad_state(_: u32, _: *mut Pad) -> bool {
        false
    }
    extern "C" fn stub_pad_vendor(_: u32) -> u8 {
        0
    }
    unsafe extern "C" fn stub_pointer(_: *mut f32, _: *mut f32) -> bool {
        false
    }
    extern "C" fn stub_cursor(_: usize, _: bool) {}
    unsafe extern "C" fn stub_clip_file(_: usize, _: u32, _: Utf8, _: f32) -> bool {
        false
    }
    unsafe extern "C" fn stub_clip_pcm(
        _: usize,
        _: u32,
        _: u32,
        _: u16,
        _: *const f32,
        _: usize,
        _: f32,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_slot_f32(_: usize, _: u32, _: f32) {}
    unsafe extern "C" fn stub_slot_void(_: usize, _: u32) {}
    unsafe extern "C" fn stub_slot_bool(_: usize, _: u32) -> bool {
        false
    }
    unsafe extern "C" fn stub_stream_open(_: usize, _: u32, _: u16, _: f32) -> u32 {
        0
    }
    unsafe extern "C" fn stub_stream_write(_: usize, _: u32, _: *const f32, _: usize) -> usize {
        0
    }
    unsafe extern "C" fn stub_stream_queued(_: usize, _: u32) -> usize {
        0
    }
    unsafe extern "C" fn stub_slot_bool_arg(_: usize, _: u32, _: bool) -> bool {
        false
    }
    unsafe extern "C" fn stub_spatial_listener(_: usize, _: f32, _: f32, _: f32, _: f32) {}
    unsafe extern "C" fn stub_spatial_play(
        _: usize,
        _: *const f32,
        _: usize,
        _: u32,
        _: u16,
        _: f32,
        _: f32,
        _: f32,
        _: f32,
        _: f32,
        _: f32,
    ) -> u32 {
        0
    }
    unsafe extern "C" fn stub_spatial_move(_: usize, _: u32, _: f32, _: f32, _: f32) -> bool {
        false
    }
    unsafe extern "C" fn stub_spatial_f32(_: usize, _: u32, _: f32) -> bool {
        false
    }
    unsafe extern "C" fn stub_apu_reg(_: usize, _: audio::PcmTapFn, _: usize) -> u64 {
        0
    }
    unsafe extern "C" fn stub_u64_bool(_: usize, _: u64) -> bool {
        false
    }
    unsafe extern "C" fn stub_ev_sub(_: usize, _: Utf8, _: events::EventFn, _: usize) -> u64 {
        0
    }
    unsafe extern "C" fn stub_ev_emit(_: usize, _: Utf8, _: Utf8, _: u32) -> bool {
        false
    }
    unsafe extern "C" fn stub_watch(_: usize, _: *const FileWatcher, _: usize) -> u64 {
        0
    }
    extern "C" fn stub_u64_bool_safe(_: usize, _: u64) -> bool {
        false
    }
    unsafe extern "C" fn stub_vfs_reg(
        _: usize,
        _: Utf8,
        _: u64,
        _: *const u8,
        _: usize,
    ) -> u64 {
        0
    }
    extern "C" fn stub_pre_upscale(_: usize, _: events::PreUpscaleHookFn, _: usize) -> u64 {
        0
    }
    unsafe extern "C" fn stub_action_is_down(_: usize, _: ActionId) -> bool {
        false
    }
    unsafe extern "C" fn stub_action_get_binding(
        _: usize,
        _: ActionId,
        _: *mut KeyChord,
        _: *mut PadChord,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_action_format_binding(
        _: usize,
        _: ActionId,
        _: *mut u8,
        _: usize,
    ) -> usize {
        0
    }
    unsafe extern "C" fn stub_run_guarded(
        _: usize,
        _: GuardedFn,
        _: usize,
        _: *mut u32,
        _: *mut usize,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_current_script_thread(_: usize) -> usize {
        0
    }
    unsafe extern "C" fn stub_reg_script_observer(
        _: usize,
        _: ScriptObserverFn,
        _: usize,
    ) -> u64 {
        0
    }
    unsafe extern "C" fn stub_output_size(_: usize, _: *mut u32, _: *mut u32) {}
    unsafe extern "C" fn stub_set_ext_overlay(
        _: usize,
        _: Option<ExternalOverlayProviderFn>,
        _: usize,
    ) {
    }
    unsafe extern "C" fn stub_cg_set_notify(_: usize, _: Option<CardGrabNotifyFn>, _: usize) {}
    unsafe extern "C" fn stub_cg_last_extent(_: usize, _: *mut u32, _: *mut u32) -> bool {
        false
    }
    unsafe extern "C" fn stub_cg_request(_: usize, _: u32, _: bool, _: *const [u32; 4]) {}
    unsafe extern "C" fn stub_ctx_bool(_: usize) -> bool {
        false
    }
    unsafe extern "C" fn stub_cg_take(_: usize, _: CardGrabTakeFn, _: usize) -> bool {
        false
    }
    unsafe extern "C" fn stub_ctx_set_bool(_: usize, _: bool) {}
    unsafe extern "C" fn stub_tex_mask(
        _: usize,
        _: u64,
        _: u8,
        _: *const [[u8; 3]; 3],
        _: bool,
        _: *const [u8; 3],
        _: u8,
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_tex_eye_scope(_: usize, _: u8) -> bool {
        false
    }
    unsafe extern "C" fn stub_tex_eye_colour(
        _: usize,
        _: u8,
        _: bool,
        _: *const [u8; 3],
    ) -> bool {
        false
    }
    unsafe extern "C" fn stub_tex_player_eye(_: usize, _: bool, _: *const [u8; 3]) -> bool {
        false
    }
    unsafe extern "C" fn stub_ctx_u64(_: usize) -> u64 {
        0
    }
    unsafe extern "C" fn stub_tex_reg_bc7(
        _: usize,
        _: u64,
        _: f32,
        _: f32,
        _: CustomBc7PatchFn,
        _: usize,
    ) {
    }

    fn mock_host_api(log: &MockLog) -> HostApi {
        HostApi {
            abi_version: ABI_VERSION,
            size: size_of::<HostApi>() as u32,
            title_base: 0x1_4000_0000,
            title_image_size: 0x10_0000,
            title_timestamp: 0x5555_1234,
            mod_id: Utf8::new("test-mod"),
            data_dir: Utf8::new("/tmp/test-mod"),
            ctx: std::ptr::from_ref(log) as usize,
            log: stub_log,
            toast: stub_toast,
            actions: ActionsApi {
                ctx: 0,
                register: stub_action_reg,
            },
            config: ConfigApi {
                ctx: 0,
                register_bool: stub_cfg_bool,
                register_int: stub_cfg_int,
                register_float: stub_cfg_float,
                register_choice: stub_cfg_choice,
                register_button: stub_cfg_button,
                get_bool: stub_get_bool,
                set_bool: stub_set_bool,
                get_int: stub_get_int,
                set_int: stub_set_int,
                get_float: stub_get_float,
                set_float: stub_set_float,
                get_choice: stub_get_choice,
                set_choice: stub_set_choice,
            },
            natives: NativesApi {
                resolve: stub_resolve,
                exists: stub_exists,
                invoke: stub_invoke,
                on_script_thread: stub_bool0,
                script_thread: stub_usize0,
            },
            memory: MemoryApi {
                read: stub_read,
                write: stub_write,
                is_readable: stub_is_readable,
                find_pattern: stub_find_pattern,
                call_win64: stub_call_win64,
                title_tls_block: stub_usize0,
                win32_tid: stub_u32_0,
            },
            hooks: HooksApi {
                ctx: 0,
                stage_patch: stub_stage_patch,
                stage_entry: stub_stage_entry,
                stage_call: stub_stage_call,
                install_detour: stub_install_detour,
                remove_detour: stub_remove_detour,
                trampoline_for: stub_trampoline,
                alloc_near_stub: stub_alloc_stub,
            },
            input: InputApi {
                ctx: 0,
                focus: stub_focus,
                block_title: stub_block,
                is_key_down: stub_key_down,
                pad_state: stub_pad_state,
                pad_vendor: stub_pad_vendor,
                pointer_pos: stub_pointer,
                set_cursor_visible: stub_cursor,
                window_focused: stub_bool0,
            },
            audio: AudioApi {
                ctx: 0,
                clip_play_file: stub_clip_file,
                clip_play_pcm: stub_clip_pcm,
                clip_set_volume: stub_slot_f32,
                clip_stop: stub_slot_void,
                clip_is_playing: stub_slot_bool,
                stream_open: stub_stream_open,
                stream_write: stub_stream_write,
                stream_queued: stub_stream_queued,
                stream_set_volume: stub_slot_f32,
                stream_set_paused: stub_slot_bool_arg,
                stream_flush: stub_slot_bool,
                stream_close: stub_slot_void,
                spatial_set_listener: stub_spatial_listener,
                spatial_play_at: stub_spatial_play,
                spatial_move_voice: stub_spatial_move,
                spatial_set_volume: stub_spatial_f32,
                spatial_set_filter: stub_spatial_f32,
                spatial_stop_voice: stub_slot_bool,
                spatial_is_playing: stub_slot_bool,
                register_apu_tap: stub_apu_reg,
                unregister_apu_tap: stub_u64_bool,
            },
            events: EventsApi {
                ctx: 0,
                subscribe: stub_ev_sub,
                unsubscribe: stub_u64_bool,
                emit: stub_ev_emit,
            },
            world: WorldApi {
                ctx: 0,
                watch_files: stub_watch,
                unwatch_files: stub_u64_bool_safe,
                register_vfs_override: stub_vfs_reg,
                unregister_vfs_override: stub_u64_bool_safe,
                register_pre_upscale: stub_pre_upscale,
                unregister_pre_upscale: stub_u64_bool_safe,
            },
            mod_dir: Utf8::new("/tmp/mods/test-mod"),
            actions_ext: ActionsExtApi {
                ctx: 0,
                is_down: stub_action_is_down,
                get_binding: stub_action_get_binding,
                format_binding: stub_action_format_binding,
            },
            memory_ext: MemoryExtApi {
                ctx: 0,
                run_guarded: stub_run_guarded,
                current_script_thread: stub_current_script_thread,
                register_script_observer: stub_reg_script_observer,
                unregister_script_observer: stub_u64_bool,
                patch_live: stub_stage_patch,
                output_size: stub_output_size,
            },
            gpu_ext: GpuExtApi {
                ctx: 0,
                set_external_overlay: stub_set_ext_overlay,
                card_grab_set_notify: stub_cg_set_notify,
                card_grab_last_extent: stub_cg_last_extent,
                card_grab_request_cropped: stub_cg_request,
                card_grab_has_ready: stub_ctx_bool,
                card_grab_take_cropped: stub_cg_take,
                tex_set_enabled: stub_ctx_set_bool,
                tex_enabled: stub_ctx_bool,
                tex_set_mask_colours_styled: stub_tex_mask,
                tex_set_eye_scope: stub_tex_eye_scope,
                tex_set_eye_colour: stub_tex_eye_colour,
                tex_set_player_eye: stub_tex_player_eye,
                tex_private_eye_texture: stub_ctx_u64,
                tex_register_custom_bc7: stub_tex_reg_bc7,
                tex_bump_custom_bc7: stub_u64_bool,
            },
            fibers: ext::FibersApi::unsupported(0),
            draw2d: ext::Draw2dApi::unsupported(0),
            input_ext: ext::InputExtApi::unsupported(0),
            natives_ext: ext::NativesExtApi::unsupported(0),
            texture_layers: TextureLayersApi::unsupported(0),
            screens: screens::ScreensApi::unsupported(0),
            programs: programs::ProgramsApi::unsupported(0),
        }
    }

    struct InitPanicMod;
    impl NativeMod for InitPanicMod {
        fn init(_host: Host) -> Result<Self, String> {
            panic!("boom during init");
        }
    }

    mod exported_init_panic {
        use super::InitPanicMod;
        crate::declare_mod!(InitPanicMod);
    }

    struct RegisterPanicMod;
    impl NativeMod for RegisterPanicMod {
        fn init(_host: Host) -> Result<Self, String> {
            Ok(Self)
        }
        fn register(&self, _host: Host) -> Result<(), String> {
            panic!("boom during register");
        }
    }

    struct MinimalMod;
    impl NativeMod for MinimalMod {
        fn init(_host: Host) -> Result<Self, String> {
            Ok(Self)
        }
    }

    struct CallbackPanicMod;
    impl NativeMod for CallbackPanicMod {
        const HAS_OVERLAY: bool = true;
        const HAS_KEY_LISTENER: bool = true;
        const HAS_MOUSE_LISTENER: bool = true;
        const HAS_GAMEPAD_LISTENER: bool = true;

        fn init(_host: Host) -> Result<Self, String> {
            Ok(Self)
        }
        fn tick(&self, _: u32, _: f64, _: bool) {
            panic!("tick exploded");
        }
        fn overlay(&self, _: &Overlay) {
            panic!("overlay exploded");
        }
        fn on_key(&self, _: u8, _: bool, _: u16, _: u8) -> bool {
            panic!("on_key exploded");
        }
        fn on_mouse(&self, _: u8, _: i32, _: i32, _: i32) -> bool {
            panic!("on_mouse exploded");
        }
        fn on_gamepad(&self, _: u32, _: bool, _: &mut Pad) -> u32 {
            panic!("on_gamepad exploded");
        }
        fn shutdown(&self) {
            panic!("shutdown exploded");
        }
    }

    fn dummy_overlay() -> Overlay {
        unsafe extern "C" fn s(_: usize, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        unsafe extern "C" fn o(_: usize, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        unsafe extern "C" fn t(_: usize, _: f32, _: f32, _: Utf8, _: f32, _: f32, _: f32, _: f32, _: f32, _: i32) {}
        unsafe extern "C" fn m(_: usize, _: Utf8, _: f32, _: *mut f32, _: *mut f32) {}
        unsafe extern "C" fn img(_: usize, _: Utf8, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) -> i32 { 0 }
        unsafe extern "C" fn pc(_: usize, _: f32, _: f32, _: f32, _: f32) {}
        unsafe extern "C" fn pop(_: usize) {}
        unsafe extern "C" fn cc(_: usize, _: u32, _: u32) -> u32 { 0 }
        unsafe extern "C" fn cu(_: usize, _: u32, _: *const u8, _: usize, _: u32) -> i32 { 0 }
        unsafe extern "C" fn cd(_: usize, _: u32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) -> i32 { 0 }
        unsafe extern "C" fn cdes(_: usize, _: u32) {}
        unsafe extern "C" fn ir(_: usize, _: Utf8) -> i32 { 0 }
        unsafe extern "C" fn ilm(_: usize, _: u64, _: *const u8, _: usize, _: *mut u32, _: *mut u32) -> i32 { 0 }
        unsafe extern "C" fn idm(_: usize, _: u64, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: i32) -> i32 { 0 }
        unsafe extern "C" fn irm(_: usize, _: u64) -> i32 { 0 }
        unsafe extern "C" fn cur(_: usize, _: u32, _: u32, _: u32, _: u32, _: u32, _: *const u8, _: usize, _: u32) -> i32 { 0 }
        unsafe extern "C" fn cir(_: usize, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        unsafe extern "C" fn tri(_: usize, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        unsafe extern "C" fn rg(_: usize, _: f32, _: f32, _: f32, _: f32, _: *const [f32; 4]) {}
        unsafe extern "C" fn dm(_: usize, _: u32, _: *const MeshVertex, _: usize, _: *const u32, _: usize) {}
        Overlay {
            size: size_of::<Overlay>() as u32,
            ctx: 0,
            width: 1920.0,
            height: 1080.0,
            rect: s,
            outline: o,
            line: s,
            text: t,
            measure: m,
            image: img,
            push_clip: pc,
            pop_clip: pop,
            canvas_create: cc,
            canvas_update: cu,
            canvas_draw: cd,
            canvas_destroy: cdes,
            image_add: img,
            image_release: ir,
            image_load_memory: ilm,
            image_draw_memory: idm,
            image_release_memory: irm,
            canvas_update_rect: cur,
            canvas_draw_add: cd,
            circle: cir,
            triangle: tri,
            rect_gradient: rg,
            draw_mesh: dm,
        }
    }

    #[test]
    fn declare_mod_catches_panics_without_unwinding() {
        let log = MockLog::new();
        let host = mock_host_api(&log);

        // 1. Panic inside `init` returns `false` and logs an Error without unwinding.
        let mut cb_init = ModCallbacks::default();
        let ok = unsafe { exported_init_panic::pengvin_mod_entry(&host, &mut cb_init) };
        assert!(!ok);
        assert_eq!(cb_init.user, 0);
        let init_logs = log.entries();
        assert_eq!(init_logs.len(), 1);
        assert_eq!(init_logs[0].0, LogLevel::Error);
        assert!(init_logs[0].1.contains("boom during init"));

        // 2. Panics inside every runtime callback are caught, logged, and return safe defaults.
        let cb_log = MockLog::new();
        let cb_host = mock_host_api(&cb_log);
        let mut cb = ModCallbacks::default();
        let ok = unsafe { run_entry::<CallbackPanicMod>(&cb_host, &mut cb) };
        assert!(ok);
        assert_ne!(cb.user, 0);

        unsafe { (cb.tick.unwrap())(cb.user, 1, 0.016, true) };
        let surface = dummy_overlay();
        let mut small_surface = dummy_overlay();
        small_surface.size = size_of::<Overlay>() as u32 - 1;
        unsafe { (cb.overlay.unwrap())(cb.user, &small_surface) };
        unsafe { (cb.overlay.unwrap())(cb.user, &surface) };
        assert!(!unsafe { (cb.on_key.unwrap())(cb.user, VK_F8, true, 0, 0) });
        assert!(!unsafe { (cb.on_mouse.unwrap())(cb.user, 1, 0, 0, 0) });
        let mut pad = Pad::default();
        assert_eq!(unsafe { (cb.on_gamepad.unwrap())(cb.user, 0, true, &mut pad) }, 0);
        unsafe { (cb.shutdown.unwrap())(cb.user) };

        let entries = cb_log.entries();
        assert_eq!(entries.len(), 6);
        assert!(entries.iter().all(|(lvl, _)| *lvl == LogLevel::Error));

        // 3. Panic inside `register` returns `false`, logs Error, and leaves callbacks unset.
        let reg_log = MockLog::new();
        let reg_host = mock_host_api(&reg_log);
        let mut cb_reg = ModCallbacks::default();
        assert!(!unsafe { run_entry::<RegisterPanicMod>(&reg_host, &mut cb_reg) });
        assert_eq!(cb_reg.user, 0);
        assert_eq!(reg_log.entries().len(), 1);
        assert!(reg_log.entries()[0].1.contains("boom during register"));

        // 4. Default `HAS_*` flags leave optional callbacks None so the host skips idle passes.
        let min_log = MockLog::new();
        let min_host = mock_host_api(&min_log);
        let mut cb_min = ModCallbacks::default();
        assert!(unsafe { run_entry::<MinimalMod>(&min_host, &mut cb_min) });
        assert!(cb_min.tick.is_some());
        assert!(cb_min.shutdown.is_some());
        assert!(cb_min.overlay.is_none());
        assert!(cb_min.on_key.is_none());
        assert!(cb_min.on_mouse.is_none());
        assert!(cb_min.on_gamepad.is_none());
        unsafe { (cb_min.shutdown.unwrap())(cb_min.user) };

        // 5. Version mismatch, undersized HostApi/ModCallbacks, and null pointers are rejected.
        let mut bad_ver = mock_host_api(&log);
        bad_ver.abi_version = ABI_VERSION + 1;
        let mut cb_bad = ModCallbacks::default();
        assert!(!unsafe { run_entry::<CallbackPanicMod>(&bad_ver, &mut cb_bad) });

        let mut small_host = mock_host_api(&log);
        small_host.size = offset_of!(HostApi, texture_layers) as u32 - 1;
        let mut cb_small_host = ModCallbacks::default();
        assert!(!unsafe { run_entry::<CallbackPanicMod>(&small_host, &mut cb_small_host) });

        // A host from before ABI v1.3 or v1.4 runs the mod; what it has is kept, what it lacks
        // refuses.
        unsafe extern "C" fn laid_seven(_: usize, _: u32, _: u32) -> u64 {
            7
        }
        for (version, size, laid) in [
            ("v1.2", offset_of!(HostApi, texture_layers), 0),
            ("v1.3", offset_of!(HostApi, screens), 7),
        ] {
            let mut older = mock_host_api(&log);
            older.size = size as u32;
            older.texture_layers.laid = laid_seven;
            // SAFETY: what an older host leaves after its own table is not one.
            unsafe {
                let tail = (&raw mut older).cast::<u8>().add(size);
                tail.write_bytes(0xFF, size_of::<HostApi>() - size);
            }
            let host = unsafe { Host::from_raw(&older) }.unwrap();
            assert_eq!(host.mod_id(), "test-mod", "{version}");
            assert!(!host.texture_layers().set(1, 1, &[0; 4], &[]), "{version}");
            assert_eq!(host.texture_layers().laid(1, 1), laid, "{version}");
            assert!(!host.screens().unwatch(1), "{version}");
            let started = host.programs().start(&["true"], None, 0, false);
            let errno = started.err().and_then(|e| e.raw_os_error());
            assert_eq!(errno, Some(38), "{version}");
        }

        let valid_host = mock_host_api(&log);
        let mut small_cb = ModCallbacks {
            size: size_of::<ModCallbacks>() as u32 - 1,
            ..ModCallbacks::default()
        };
        assert!(!unsafe { run_entry::<CallbackPanicMod>(&valid_host, &mut small_cb) });

        let mut cb_null_host = ModCallbacks::default();
        assert!(!unsafe { run_entry::<CallbackPanicMod>(std::ptr::null(), &mut cb_null_host) });
        assert!(!unsafe { run_entry::<CallbackPanicMod>(&valid_host, std::ptr::null_mut()) });

        // 6. `Hooks::install_detour` maps `Some(&[])` to `(null, 0)` instead of a dangling ptr.
        unsafe extern "C" fn capture_detour(
            ctx: usize,
            _target: usize,
            expected: *const u8,
            expected_len: usize,
            _detour: usize,
            out_trampoline: *mut usize,
        ) -> bool {
            let seen = unsafe { &mut *(ctx as *mut (bool, usize)) };
            *seen = (expected.is_null(), expected_len);
            unsafe { out_trampoline.write(0x1234) };
            true
        }
        let mut seen = (false, usize::MAX);
        let mut h_api = mock_host_api(&log).hooks;
        h_api.ctx = (&raw mut seen) as usize;
        h_api.install_detour = capture_detour;
        let hooks = Hooks::new(h_api);
        assert_eq!(unsafe { hooks.install_detour(0x1000, Some(&[]), 0x2000) }, Some(0x1234));
        assert_eq!(seen, (true, 0));
    }

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn c_header_matches_c11_syntax() {
        let cc_ok = Command::new("cc")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !cc_ok {
            return;
        }

        let dir = TempDirGuard(
            std::env::temp_dir().join(format!("pengvin-mod-c11-check-{}", std::process::id())),
        );
        std::fs::create_dir_all(&dir.0).expect("create temp dir");
        let src_path = dir.0.join("check.c");
        let obj_path = dir.0.join("check.o");
        let include_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("include");

        let snippet = format!(
            r#"
#include <stddef.h>
#include "pengvin_mod.h"

_Static_assert(PENGVIN_MOD_ABI_VERSION == {abi_version}, "abi version");
_Static_assert(PENGVIN_MOD_ABI_MINOR == {abi_minor}, "abi minor");
_Static_assert(sizeof(pengvin_host_api_t) == {host_size}, "HostApi size");
_Static_assert(sizeof(pengvin_mod_callbacks_t) == {cb_size}, "ModCallbacks size");
_Static_assert(sizeof(pengvin_overlay_t) == {overlay_size}, "Overlay size");
_Static_assert(sizeof(pengvin_mesh_vertex_t) == {vertex_size}, "MeshVertex size");
_Static_assert(sizeof(pengvin_action_desc_t) == {action_desc_size}, "ActionDesc size");
_Static_assert(sizeof(pengvin_key_chord_t) == {key_chord_size}, "KeyChord size");
_Static_assert(sizeof(pengvin_pad_chord_t) == {pad_chord_size}, "PadChord size");
_Static_assert(sizeof(pengvin_pad_t) == {pad_size}, "Pad size");
_Static_assert(sizeof(pengvin_regs_t) == {regs_size}, "Regs size");
_Static_assert(sizeof(pengvin_file_watcher_t) == {watcher_size}, "FileWatcher size");
_Static_assert(sizeof(pengvin_read_info_t) == {read_info_size}, "ReadInfo size");
_Static_assert(sizeof(pengvin_read_plan_t) == {read_plan_size}, "ReadPlan size");
_Static_assert(sizeof(pengvin_pre_upscale_frame_t) == {pre_upscale_size}, "PreUpscaleFrame size");
_Static_assert(sizeof(pengvin_actions_ext_api_t) == {actions_ext_size}, "ActionsExtApi size");
_Static_assert(sizeof(pengvin_memory_ext_api_t) == {memory_ext_size}, "MemoryExtApi size");
_Static_assert(sizeof(pengvin_external_overlay_frame_t) == {ext_overlay_size}, "ExternalOverlayFrame size");
_Static_assert(sizeof(pengvin_gpu_ext_api_t) == {gpu_ext_size}, "GpuExtApi size");

_Static_assert(offsetof(pengvin_host_api_t, actions) == {off_actions}, "HostApi.actions");
_Static_assert(offsetof(pengvin_host_api_t, config) == {off_config}, "HostApi.config");
_Static_assert(offsetof(pengvin_host_api_t, natives) == {off_natives}, "HostApi.natives");
_Static_assert(offsetof(pengvin_host_api_t, memory) == {off_memory}, "HostApi.memory");
_Static_assert(offsetof(pengvin_host_api_t, hooks) == {off_hooks}, "HostApi.hooks");
_Static_assert(offsetof(pengvin_host_api_t, input) == {off_input}, "HostApi.input");
_Static_assert(offsetof(pengvin_host_api_t, audio) == {off_audio}, "HostApi.audio");
_Static_assert(offsetof(pengvin_host_api_t, events) == {off_events}, "HostApi.events");
_Static_assert(offsetof(pengvin_host_api_t, world) == {off_world}, "HostApi.world");
_Static_assert(offsetof(pengvin_host_api_t, mod_dir) == {off_mod_dir}, "HostApi.mod_dir");
_Static_assert(offsetof(pengvin_host_api_t, actions_ext) == {off_actions_ext}, "HostApi.actions_ext");
_Static_assert(offsetof(pengvin_host_api_t, memory_ext) == {off_memory_ext}, "HostApi.memory_ext");
_Static_assert(offsetof(pengvin_host_api_t, gpu_ext) == {off_gpu_ext}, "HostApi.gpu_ext");
_Static_assert(offsetof(pengvin_host_api_t, fibers) == {off_fibers}, "HostApi.fibers");
_Static_assert(offsetof(pengvin_host_api_t, draw2d) == {off_draw2d}, "HostApi.draw2d");
_Static_assert(offsetof(pengvin_host_api_t, input_ext) == {off_input_ext}, "HostApi.input_ext");
_Static_assert(offsetof(pengvin_host_api_t, natives_ext) == {off_natives_ext}, "HostApi.natives_ext");
_Static_assert(offsetof(pengvin_host_api_t, texture_layers) == {off_layers}, "HostApi.texture_layers");
_Static_assert(sizeof(pengvin_texture_layers_api_t) == {layers_size}, "TextureLayersApi size");
_Static_assert(sizeof(pengvin_texture_layer_t) == {layer_size}, "TextureLayer size");
_Static_assert(offsetof(pengvin_texture_layer_t, boxes) == {off_boxes}, "TextureLayer.boxes");
_Static_assert(offsetof(pengvin_host_api_t, screens) == {off_screens}, "HostApi.screens");
_Static_assert(offsetof(pengvin_host_api_t, programs) == {off_programs}, "HostApi.programs");
_Static_assert(sizeof(pengvin_screen_watcher_t) == {screen_watcher_size}, "ScreenWatcher size");
_Static_assert(offsetof(pengvin_screen_watcher_t, on_read) == {off_on_read}, "ScreenWatcher.on_read");
_Static_assert(sizeof(pengvin_screen_paint_t) == {screen_paint_size}, "ScreenPaint size");
_Static_assert(offsetof(pengvin_screen_paint_t, when) == {off_when}, "ScreenPaint.when");
_Static_assert(sizeof(pengvin_screen_point_t) == {screen_point_size}, "ScreenPoint size");
_Static_assert(sizeof(pengvin_program_run_t) == {program_run_size}, "ProgramRun size");
_Static_assert(offsetof(pengvin_program_run_t, flags) == {off_run_flags}, "ProgramRun.flags");
_Static_assert(sizeof(pengvin_program_started_t) == {program_started_size}, "ProgramStarted size");
_Static_assert(PENGVIN_SCREEN_WATCHER_SIZE_V1_4 == {screen_watcher_v1_4}, "ScreenWatcher::SIZE_V1_4");
_Static_assert(PENGVIN_SCREEN_PAINT_SIZE_V1_4 == {screen_paint_v1_4}, "ScreenPaint::SIZE_V1_4");
_Static_assert(PENGVIN_SCREEN_PAINT_BLEND == {screen_blend}, "ScreenPaint::BLEND");
_Static_assert(PENGVIN_SCREEN_PAINT_MOST_POINTS == {screen_most_points}, "ScreenPaint::MOST_POINTS");
_Static_assert(PENGVIN_PROGRAM_RUN_SIZE_V1_4 == {program_run_v1_4}, "ProgramRun::SIZE_V1_4");
_Static_assert(PENGVIN_PROGRAM_STARTED_SIZE_V1_4 == {program_started_v1_4}, "ProgramStarted::SIZE_V1_4");
_Static_assert(PENGVIN_PROGRAM_RUN_MOST_EXTRA == {program_most_extra}, "ProgramRun::MOST_EXTRA");
_Static_assert(PENGVIN_PROGRAM_NETWORK == {program_network}, "ProgramRun::NETWORK");
_Static_assert(sizeof(pengvin_fibers_api_t) == {fibers_size}, "FibersApi size");
_Static_assert(sizeof(pengvin_draw2d_api_t) == {draw2d_size}, "Draw2dApi size");
_Static_assert(sizeof(pengvin_input_ext_api_t) == {input_ext_size}, "InputExtApi size");
_Static_assert(sizeof(pengvin_natives_ext_api_t) == {natives_ext_size}, "NativesExtApi size");
_Static_assert(offsetof(pengvin_external_overlay_frame_t, generation) == {off_ext_gen}, "ExternalOverlayFrame.generation");
_Static_assert(offsetof(pengvin_external_overlay_frame_t, rgba_ptr) == {off_ext_ptr}, "ExternalOverlayFrame.rgba_ptr");
_Static_assert(offsetof(pengvin_external_overlay_frame_t, placement) == {off_ext_placement}, "ExternalOverlayFrame.placement");
_Static_assert(offsetof(pengvin_action_desc_t, consume) == {off_consume}, "ActionDesc.consume");
_Static_assert(offsetof(pengvin_action_desc_t, default_pad) == {off_def_pad}, "ActionDesc.default_pad");
_Static_assert(offsetof(pengvin_regs_t, rsp) == {off_rsp}, "Regs.rsp");
_Static_assert(offsetof(pengvin_regs_t, rax) == {off_rax}, "Regs.rax");
_Static_assert(offsetof(pengvin_regs_t, ret) == {off_ret}, "Regs.ret");

int pengvin_header_check_anchor(void) {{ return 0; }}
"#,
            abi_version = ABI_VERSION,
            abi_minor = ABI_MINOR,
            host_size = size_of::<HostApi>(),
            cb_size = size_of::<ModCallbacks>(),
            overlay_size = size_of::<Overlay>(),
            vertex_size = size_of::<MeshVertex>(),
            action_desc_size = size_of::<ActionDesc>(),
            key_chord_size = size_of::<KeyChord>(),
            pad_chord_size = size_of::<PadChord>(),
            pad_size = size_of::<Pad>(),
            regs_size = size_of::<Regs>(),
            watcher_size = size_of::<FileWatcher>(),
            read_info_size = size_of::<ReadInfo>(),
            read_plan_size = size_of::<ReadPlan>(),
            pre_upscale_size = size_of::<PreUpscaleFrame>(),
            actions_ext_size = size_of::<ActionsExtApi>(),
            memory_ext_size = size_of::<MemoryExtApi>(),
            ext_overlay_size = size_of::<ExternalOverlayFrame>(),
            gpu_ext_size = size_of::<GpuExtApi>(),
            off_actions = offset_of!(HostApi, actions),
            off_config = offset_of!(HostApi, config),
            off_natives = offset_of!(HostApi, natives),
            off_memory = offset_of!(HostApi, memory),
            off_hooks = offset_of!(HostApi, hooks),
            off_input = offset_of!(HostApi, input),
            off_audio = offset_of!(HostApi, audio),
            off_events = offset_of!(HostApi, events),
            off_world = offset_of!(HostApi, world),
            off_mod_dir = offset_of!(HostApi, mod_dir),
            off_actions_ext = offset_of!(HostApi, actions_ext),
            off_memory_ext = offset_of!(HostApi, memory_ext),
            off_gpu_ext = offset_of!(HostApi, gpu_ext),
            off_fibers = offset_of!(HostApi, fibers),
            off_draw2d = offset_of!(HostApi, draw2d),
            off_input_ext = offset_of!(HostApi, input_ext),
            off_natives_ext = offset_of!(HostApi, natives_ext),
            off_layers = offset_of!(HostApi, texture_layers),
            layers_size = size_of::<TextureLayersApi>(),
            layer_size = size_of::<layers::TextureLayer>(),
            off_boxes = offset_of!(layers::TextureLayer, boxes),
            off_screens = offset_of!(HostApi, screens),
            off_programs = offset_of!(HostApi, programs),
            screen_watcher_size = size_of::<screens::ScreenWatcher>(),
            off_on_read = offset_of!(screens::ScreenWatcher, on_read),
            screen_paint_size = size_of::<screens::ScreenPaint>(),
            off_when = offset_of!(screens::ScreenPaint, when),
            screen_point_size = size_of::<screens::ScreenPoint>(),
            program_run_size = size_of::<programs::ProgramRun>(),
            off_run_flags = offset_of!(programs::ProgramRun, flags),
            program_started_size = size_of::<programs::ProgramStarted>(),
            screen_watcher_v1_4 = screens::ScreenWatcher::SIZE_V1_4,
            screen_paint_v1_4 = screens::ScreenPaint::SIZE_V1_4,
            screen_blend = screens::ScreenPaint::BLEND,
            screen_most_points = screens::ScreenPaint::MOST_POINTS,
            program_run_v1_4 = programs::ProgramRun::SIZE_V1_4,
            program_started_v1_4 = programs::ProgramStarted::SIZE_V1_4,
            program_most_extra = programs::ProgramRun::MOST_EXTRA,
            program_network = programs::ProgramRun::NETWORK,
            fibers_size = size_of::<ext::FibersApi>(),
            draw2d_size = size_of::<ext::Draw2dApi>(),
            input_ext_size = size_of::<ext::InputExtApi>(),
            natives_ext_size = size_of::<ext::NativesExtApi>(),
            off_ext_gen = offset_of!(ExternalOverlayFrame, generation),
            off_ext_ptr = offset_of!(ExternalOverlayFrame, rgba_ptr),
            off_ext_placement = offset_of!(ExternalOverlayFrame, placement),
            off_consume = offset_of!(ActionDesc, consume),
            off_def_pad = offset_of!(ActionDesc, default_pad),
            off_rsp = offset_of!(Regs, rsp),
            off_rax = offset_of!(Regs, rax),
            off_ret = offset_of!(Regs, ret),
        );
        std::fs::write(&src_path, snippet).expect("write check.c");

        let out = Command::new("cc")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-c"])
            .arg("-I")
            .arg(&include_dir)
            .arg(&src_path)
            .arg("-o")
            .arg(&obj_path)
            .output()
            .expect("invoke cc");
        assert!(
            out.status.success(),
            "cc failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
