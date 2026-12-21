//! ABI v1.2 tables appended to [`crate::HostApi`]: script fibers, drawing from the tick, input
//! extensions and native/memory extras.

use crate::Utf8;

/// Entry point of a fiber started with [`FibersApi::spawn`].
pub type FiberFn = unsafe extern "C" fn(user: usize);

/// Cooperative fibers resumed on the title's script thread, once per tick.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FibersApi {
    pub ctx: usize,
    /// Starts `entry(user)` on its own stack; returns 0 when refused.
    pub spawn: unsafe extern "C" fn(ctx: usize, entry: FiberFn, user: usize) -> u64,
    /// Stops a fiber at its next wait; false when unknown or already done.
    pub cancel: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// From inside a fiber: yield for at least `ms` (0 = until the next tick). False outside a fiber.
    pub wait: unsafe extern "C" fn(ctx: usize, ms: f64) -> bool,
}

/// Drawing recorded from the tick or a fiber and shown on the next overlay frames, in output
/// pixels. Each tick replaces what the previous tick drew.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Draw2dApi {
    pub ctx: usize,
    pub rect: unsafe extern "C" fn(ctx: usize, x: f32, y: f32, w: f32, h: f32, rgba: u32),
    pub line: unsafe extern "C" fn(ctx: usize, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, rgba: u32),
    pub circle: unsafe extern "C" fn(ctx: usize, cx: f32, cy: f32, radius: f32, rgba: u32),
    /// `align`: 0 left, 1 centre, 2 right.
    pub text: unsafe extern "C" fn(ctx: usize, text: Utf8, x: f32, y: f32, scale: f32, rgba: u32, align: i32),
    /// Image file under the mod or data folder (PNG, JPEG, BMP, GIF, WebP); returns an id or -1.
    pub create_texture: unsafe extern "C" fn(ctx: usize, path: Utf8) -> i32,
    /// Encoded image bytes; returns an id or -1.
    pub create_texture_memory: unsafe extern "C" fn(ctx: usize, data: *const u8, len: usize) -> i32,
    pub release_texture: unsafe extern "C" fn(ctx: usize, id: i32) -> bool,
    pub draw_image: unsafe extern "C" fn(ctx: usize, id: i32, x: f32, y: f32, w: f32, h: f32, alpha: f32),
    /// Additive blend, `rgba` tints.
    pub draw_image_add: unsafe extern "C" fn(ctx: usize, id: i32, x: f32, y: f32, w: f32, h: f32, rgba: u32),
}

/// Input beyond [`crate::input::InputApi`].
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputExtApi {
    pub ctx: usize,
    /// Keeps virtual key `vk` from the title for this frame (call every frame to hold it).
    pub block_key: unsafe extern "C" fn(ctx: usize, vk: u8),
    /// Sends a key edge to the title as if typed; false when the queue is full.
    pub inject_key: unsafe extern "C" fn(ctx: usize, vk: u8, down: bool) -> bool,
    /// While on, typed characters are queued for [`InputExtApi::drain_typed`].
    pub set_want_text: unsafe extern "C" fn(ctx: usize, want: bool),
    /// Moves up to `cap` queued Unicode scalar values into `out`; returns how many.
    pub drain_typed: unsafe extern "C" fn(ctx: usize, out: *mut u32, cap: usize) -> usize,
    /// True while any mod holds input focus.
    pub focus_held: unsafe extern "C" fn(ctx: usize) -> bool,
    /// While on, pad buttons and triggers also reach `on_key` as `VK_GAMEPAD_*` edges with repeats.
    pub set_pad_keys: unsafe extern "C" fn(ctx: usize, on: bool),
}

/// Native table and memory extras.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativesExtApi {
    pub ctx: usize,
    /// Number of natives the title registers.
    pub count: unsafe extern "C" fn(ctx: usize) -> usize,
    /// Writes the name of native `hash` into `out` (not NUL-terminated); returns its full length, 0 when unknown.
    pub name_of: unsafe extern "C" fn(ctx: usize, hash: u64, out: *mut u8, cap: usize) -> usize,
    /// Like `memory.find_pattern`, but writes up to `cap` match addresses into `out` and returns
    /// how many matches there are in total.
    pub find_pattern_all:
        unsafe extern "C" fn(ctx: usize, start: usize, len: usize, pattern: Utf8, out: *mut usize, cap: usize) -> usize,
}

/// Safe handle over [`FibersApi`].
#[derive(Clone, Copy)]
pub struct Fibers<'a> {
    pub(crate) api: &'a FibersApi,
}

impl Fibers<'_> {
    pub fn spawn(&self, entry: FiberFn, user: usize) -> Option<u64> {
        // SAFETY: the host pins `ctx` for the mod's lifetime.
        let handle = unsafe { (self.api.spawn)(self.api.ctx, entry, user) };
        (handle != 0).then_some(handle)
    }

    pub fn cancel(&self, handle: u64) -> bool {
        // SAFETY: as in `spawn`.
        unsafe { (self.api.cancel)(self.api.ctx, handle) }
    }

    pub fn wait(&self, ms: f64) -> bool {
        // SAFETY: as in `spawn`.
        unsafe { (self.api.wait)(self.api.ctx, ms) }
    }
}

/// Safe handle over [`Draw2dApi`].
#[derive(Clone, Copy)]
pub struct Draw2d<'a> {
    pub(crate) api: &'a Draw2dApi,
}

impl Draw2d<'_> {
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32) {
        // SAFETY: the host pins `ctx` for the mod's lifetime.
        unsafe { (self.api.rect)(self.api.ctx, x, y, w, h, rgba) }
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, rgba: u32) {
        // SAFETY: as in `rect`.
        unsafe { (self.api.line)(self.api.ctx, x0, y0, x1, y1, thickness, rgba) }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, rgba: u32) {
        // SAFETY: as in `rect`.
        unsafe { (self.api.circle)(self.api.ctx, cx, cy, radius, rgba) }
    }

    pub fn text(&self, text: &str, x: f32, y: f32, scale: f32, rgba: u32, align: i32) {
        // SAFETY: as in `rect`; `text` is borrowed for the call.
        unsafe { (self.api.text)(self.api.ctx, Utf8::new(text), x, y, scale, rgba, align) }
    }

    pub fn create_texture(&self, path: &str) -> Option<i32> {
        // SAFETY: as in `text`.
        let id = unsafe { (self.api.create_texture)(self.api.ctx, Utf8::new(path)) };
        (id >= 0).then_some(id)
    }

    pub fn create_texture_memory(&self, data: &[u8]) -> Option<i32> {
        // SAFETY: as in `text`.
        let id = unsafe { (self.api.create_texture_memory)(self.api.ctx, data.as_ptr(), data.len()) };
        (id >= 0).then_some(id)
    }

    pub fn release_texture(&self, id: i32) -> bool {
        // SAFETY: as in `rect`.
        unsafe { (self.api.release_texture)(self.api.ctx, id) }
    }

    pub fn draw_image(&self, id: i32, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
        // SAFETY: as in `rect`.
        unsafe { (self.api.draw_image)(self.api.ctx, id, x, y, w, h, alpha) }
    }

    pub fn draw_image_add(&self, id: i32, x: f32, y: f32, w: f32, h: f32, rgba: u32) {
        // SAFETY: as in `rect`.
        unsafe { (self.api.draw_image_add)(self.api.ctx, id, x, y, w, h, rgba) }
    }
}

/// Safe handle over [`InputExtApi`].
#[derive(Clone, Copy)]
pub struct InputExt<'a> {
    pub(crate) api: &'a InputExtApi,
}

impl InputExt<'_> {
    pub fn block_key(&self, vk: u8) {
        // SAFETY: the host pins `ctx` for the mod's lifetime.
        unsafe { (self.api.block_key)(self.api.ctx, vk) }
    }

    pub fn inject_key(&self, vk: u8, down: bool) -> bool {
        // SAFETY: as in `block_key`.
        unsafe { (self.api.inject_key)(self.api.ctx, vk, down) }
    }

    pub fn set_want_text(&self, want: bool) {
        // SAFETY: as in `block_key`.
        unsafe { (self.api.set_want_text)(self.api.ctx, want) }
    }

    /// Appends the typed characters to `out`.
    pub fn drain_typed(&self, out: &mut String) {
        let mut buf = [0u32; 64];
        loop {
            // SAFETY: `buf` is writable for its length.
            let n = unsafe { (self.api.drain_typed)(self.api.ctx, buf.as_mut_ptr(), buf.len()) }.min(buf.len());
            out.extend(buf[..n].iter().filter_map(|&c| char::from_u32(c)));
            if n < buf.len() {
                return;
            }
        }
    }

    pub fn focus_held(&self) -> bool {
        // SAFETY: as in `block_key`.
        unsafe { (self.api.focus_held)(self.api.ctx) }
    }

    pub fn set_pad_keys(&self, on: bool) {
        // SAFETY: as in `block_key`.
        unsafe { (self.api.set_pad_keys)(self.api.ctx, on) }
    }
}

/// Safe handle over [`NativesExtApi`].
#[derive(Clone, Copy)]
pub struct NativesExt<'a> {
    pub(crate) api: &'a NativesExtApi,
}

impl NativesExt<'_> {
    pub fn count(&self) -> usize {
        // SAFETY: the host pins `ctx` for the mod's lifetime.
        unsafe { (self.api.count)(self.api.ctx) }
    }

    pub fn name_of(&self, hash: u64) -> Option<String> {
        let mut buf = vec![0u8; 128];
        loop {
            // SAFETY: `buf` is writable for its length.
            let len = unsafe { (self.api.name_of)(self.api.ctx, hash, buf.as_mut_ptr(), buf.len()) };
            if len == 0 {
                return None;
            }
            if len <= buf.len() {
                buf.truncate(len);
                return String::from_utf8(buf).ok();
            }
            buf.resize(len, 0);
        }
    }

    /// Every match of `pattern` in `[start, start + len)`, up to `cap` addresses, and the total count.
    pub fn find_pattern_all(&self, start: usize, len: usize, pattern: &str, cap: usize) -> (Vec<usize>, usize) {
        let mut out = vec![0usize; cap];
        // SAFETY: `out` is writable for `cap` entries.
        let total = unsafe {
            (self.api.find_pattern_all)(self.api.ctx, start, len, Utf8::new(pattern), out.as_mut_ptr(), cap)
        };
        out.truncate(total.min(cap));
        (out, total)
    }
}

mod unsupported {
    use crate::Utf8;

    pub(super) unsafe extern "C" fn spawn(_: usize, _: super::FiberFn, _: usize) -> u64 {
        0
    }
    pub(super) unsafe extern "C" fn ctx_u64_false(_: usize, _: u64) -> bool {
        false
    }
    pub(super) unsafe extern "C" fn wait(_: usize, _: f64) -> bool {
        false
    }
    pub(super) unsafe extern "C" fn rect(_: usize, _: f32, _: f32, _: f32, _: f32, _: u32) {}
    pub(super) unsafe extern "C" fn line(_: usize, _: f32, _: f32, _: f32, _: f32, _: f32, _: u32) {}
    pub(super) unsafe extern "C" fn circle(_: usize, _: f32, _: f32, _: f32, _: u32) {}
    pub(super) unsafe extern "C" fn text(_: usize, _: Utf8, _: f32, _: f32, _: f32, _: u32, _: i32) {}
    pub(super) unsafe extern "C" fn texture(_: usize, _: Utf8) -> i32 {
        -1
    }
    pub(super) unsafe extern "C" fn texture_memory(_: usize, _: *const u8, _: usize) -> i32 {
        -1
    }
    pub(super) unsafe extern "C" fn release(_: usize, _: i32) -> bool {
        false
    }
    pub(super) unsafe extern "C" fn image(_: usize, _: i32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    pub(super) unsafe extern "C" fn image_add(_: usize, _: i32, _: f32, _: f32, _: f32, _: f32, _: u32) {}
    pub(super) unsafe extern "C" fn key(_: usize, _: u8) {}
    pub(super) unsafe extern "C" fn inject(_: usize, _: u8, _: bool) -> bool {
        false
    }
    pub(super) unsafe extern "C" fn set(_: usize, _: bool) {}
    pub(super) unsafe extern "C" fn drain(_: usize, _: *mut u32, _: usize) -> usize {
        0
    }
    pub(super) unsafe extern "C" fn ctx_false(_: usize) -> bool {
        false
    }
    pub(super) unsafe extern "C" fn count(_: usize) -> usize {
        0
    }
    pub(super) unsafe extern "C" fn name_of(_: usize, _: u64, _: *mut u8, _: usize) -> usize {
        0
    }
    pub(super) unsafe extern "C" fn find_all(_: usize, _: usize, _: usize, _: Utf8, _: *mut usize, _: usize) -> usize {
        0
    }
}

impl FibersApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        Self { ctx, spawn: unsupported::spawn, cancel: unsupported::ctx_u64_false, wait: unsupported::wait }
    }
}

impl Draw2dApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        Self {
            ctx,
            rect: unsupported::rect,
            line: unsupported::line,
            circle: unsupported::circle,
            text: unsupported::text,
            create_texture: unsupported::texture,
            create_texture_memory: unsupported::texture_memory,
            release_texture: unsupported::release,
            draw_image: unsupported::image,
            draw_image_add: unsupported::image_add,
        }
    }
}

impl InputExtApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        Self {
            ctx,
            block_key: unsupported::key,
            inject_key: unsupported::inject,
            set_want_text: unsupported::set,
            drain_typed: unsupported::drain,
            focus_held: unsupported::ctx_false,
            set_pad_keys: unsupported::set,
        }
    }
}

impl NativesExtApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        Self { ctx, count: unsupported::count, name_of: unsupported::name_of, find_pattern_all: unsupported::find_all }
    }
}
