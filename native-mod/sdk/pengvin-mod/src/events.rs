//! Cross-mod event bus, file read watchers, VFS overrides, and pre-upscaler Vulkan hooks.

use std::ffi::c_char;

use crate::Utf8;

/// Defer event delivery until the next script tick instead of dispatching synchronously.
pub const EVENT_DEFERRED: u32 = 1 << 0;
/// Do not deliver the emitted event to subscribers registered by the emitting mod.
pub const EVENT_EXCLUDE_SELF: u32 = 1 << 1;

/// Callback invoked when a subscribed event is emitted.
pub type EventFn = unsafe extern "C" fn(user: usize, name: Utf8, payload: Utf8);

/// Raw C-ABI table for the cross-mod pub/sub event bus.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EventsApi {
    pub ctx: usize,
    pub subscribe: unsafe extern "C" fn(ctx: usize, name: Utf8, callback: EventFn, user: usize) -> u64,
    pub unsubscribe: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    pub emit: unsafe extern "C" fn(ctx: usize, name: Utf8, payload: Utf8, flags: u32) -> bool,
}

/// Safe Rust wrapper around [`EventsApi`].
#[derive(Clone, Copy)]
pub struct Events {
    api: EventsApi,
}

impl Events {
    pub const fn new(api: EventsApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &EventsApi {
        &self.api
    }

    pub fn subscribe(&self, name: &str, callback: EventFn, user: usize) -> Option<u64> {
        let handle = unsafe { (self.api.subscribe)(self.api.ctx, Utf8::new(name), callback, user) };
        (handle != 0).then_some(handle)
    }

    pub fn unsubscribe(&self, handle: u64) -> bool {
        unsafe { (self.api.unsubscribe)(self.api.ctx, handle) }
    }

    pub fn emit(&self, name: &str, payload: &str, flags: u32) -> bool {
        unsafe { (self.api.emit)(self.api.ctx, Utf8::new(name), Utf8::new(payload), flags) }
    }
}

pub const PLAN_AS_USUAL: u32 = 0;
pub const PLAN_PREFIX: u32 = 1;
pub const PLAN_SKIP: u32 = 2;

pub const PATH_DSTORAGE: u32 = 0;
pub const PATH_READFILE: u32 = 1;

pub const COMPRESSION_NONE: u32 = 0;
pub const COMPRESSION_ZLIB: u32 = 1;
pub const COMPRESSION_BCPACK: u32 = 2;

/// One watcher's callbacks for title file opens and reads.
///
/// The first argument of each callback is the `user` value passed to [`WorldApi::watch_files`].
/// Absent callbacks default to: never claim (`on_open`), read as usual with cookie 0
/// (`before_read`), and serve `filled` bytes unchanged (`after_read`).
#[derive(Clone, Copy)]
#[repr(C)]
pub struct FileWatcher {
    /// `size_of::<FileWatcher>() as u32`.
    pub size: u32,
    /// `(user, path, path_len, file_len) -> nonzero claim token or 0`.
    pub on_open: Option<unsafe extern "C" fn(usize, *const u8, usize, u64) -> u64>,
    /// `(user, token)`: all handles and in-flight reads for a claimed file have ended.
    pub on_close: Option<unsafe extern "C" fn(usize, u64)>,
    /// `(user, token, read) -> ReadPlan`: runs before a read of a claimed file.
    pub before_read: Option<unsafe extern "C" fn(usize, u64, *const ReadInfo) -> ReadPlan>,
    /// `(user, token, read, out, out_len, filled, cookie) -> bytes served or -1 to fail`.
    pub after_read: Option<
        unsafe extern "C" fn(usize, u64, *const ReadInfo, *mut u8, usize, usize, u64) -> i64,
    >,
    /// ABI v1.6, read when `size` covers it. `(user, token, object)`: once per DirectStorage open
    /// of a claimed file, with the file object the title gets back, on the opening thread.
    pub on_object: Option<unsafe extern "C" fn(usize, u64, usize)>,
}

impl FileWatcher {
    /// Minimum `size` accepted by an ABI v1 host.
    pub const SIZE_V1: u32 = 40;
    /// The `size` that carries `on_object`.
    pub const SIZE_V1_6: u32 = 48;
}

impl Default for FileWatcher {
    fn default() -> Self {
        Self {
            size: Self::SIZE_V1_6,
            on_open: None,
            on_close: None,
            before_read: None,
            after_read: None,
            on_object: None,
        }
    }
}

/// Read descriptor lent to `FileWatcher::before_read` and `FileWatcher::after_read`.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ReadInfo {
    /// `size_of::<ReadInfo>() as u32` of the host; fields past it are absent.
    pub size: u32,
    /// [`PATH_DSTORAGE`] or [`PATH_READFILE`].
    pub path_kind: u32,
    /// [`COMPRESSION_NONE`], bit 0 [`COMPRESSION_ZLIB`], bit 1 [`COMPRESSION_BCPACK`] (mode in bits 8..).
    pub compression: u32,
    /// File offset of the source bytes.
    pub offset: u64,
    /// Bytes requested from the file (`ReadFile`: bytes asked for).
    pub source_size: u64,
    /// Bytes the title receives (`ReadFile`: equal to `source_size`).
    pub destination_size: u64,
    /// Title memory destination address when contiguous, or `0` for page lists / host buffers.
    pub destination: u64,
    /// Title's DirectStorage request name (UTF-8, borrowed for the call only); empty for `ReadFile`.
    pub name: *const u8,
    pub name_len: usize,
}

impl ReadInfo {
    /// Returns the borrowed DirectStorage request name as `&str` if valid UTF-8.
    ///
    /// # Safety
    /// Must only be called while `self` is borrowed inside a `FileWatcher` callback.
    pub unsafe fn name_str(&self) -> Option<&str> {
        if self.name_len == 0 {
            return Some("");
        }
        if self.name.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(self.name, self.name_len) };
        std::str::from_utf8(bytes).ok()
    }
}

/// Host read strategy returned from `FileWatcher::before_read`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ReadPlan {
    /// [`PLAN_AS_USUAL`], [`PLAN_PREFIX`], or [`PLAN_SKIP`].
    pub kind: u32,
    /// Prefix byte count when `kind == PLAN_PREFIX`.
    pub len: u64,
    /// Opaque cookie forwarded unchanged to `after_read` for the same read.
    pub cookie: u64,
}

impl ReadPlan {
    pub const fn as_usual(cookie: u64) -> Self {
        Self {
            kind: PLAN_AS_USUAL,
            len: 0,
            cookie,
        }
    }

    pub const fn prefix(len: u64, cookie: u64) -> Self {
        Self {
            kind: PLAN_PREFIX,
            len,
            cookie,
        }
    }

    pub const fn skip(cookie: u64) -> Self {
        Self {
            kind: PLAN_SKIP,
            len: 0,
            cookie,
        }
    }
}

/// Vulkan `vkGetDeviceProcAddr` function pointer type without pulling Vulkan crates into `pengvin-mod`.
pub type VkGetDeviceProcAddr =
    unsafe extern "system" fn(usize, *const c_char) -> Option<unsafe extern "system" fn()>;

/// C-ABI frame descriptor handed to registered pre-upscaler Vulkan render hooks.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PreUpscaleFrame {
    pub size: u32,
    pub device: usize,
    pub physical_device: usize,
    pub get_device_proc_addr: Option<VkGetDeviceProcAddr>,
    pub cmd: usize,
    pub color_image: u64,
    pub color_width: u32,
    pub color_height: u32,
    pub depth_image: u64,
    pub motion_image: u64,
    pub output_image: u64,
}

/// Callback invoked right before the external upscaler pass on a recording command buffer.
pub type PreUpscaleHookFn = unsafe extern "C" fn(user: usize, frame: *const PreUpscaleFrame);

/// Raw C-ABI table for title file watchers, DirectStorage VFS overrides, and pre-upscale hooks.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WorldApi {
    pub ctx: usize,
    /// Registers a file watcher; returns a nonzero handle or `0` on failure.
    pub watch_files: unsafe extern "C" fn(ctx: usize, watcher: *const FileWatcher, user: usize) -> u64,
    /// Unregisters a previously registered file watcher.
    pub unwatch_files: extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// Registers a DirectStorage file-read override `(path_suffix, file_offset, bytes) -> handle`.
    pub register_vfs_override: unsafe extern "C" fn(
        ctx: usize,
        path_suffix: Utf8,
        file_offset: u64,
        data: *const u8,
        len: usize,
    ) -> u64,
    /// Unregisters a previously registered VFS override.
    pub unregister_vfs_override: extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// Registers a pre-upscaler Vulkan render hook; returns a nonzero handle or `0` on failure.
    pub register_pre_upscale: extern "C" fn(ctx: usize, callback: PreUpscaleHookFn, user: usize) -> u64,
    /// Unregisters a previously registered pre-upscaler render hook.
    pub unregister_pre_upscale: extern "C" fn(ctx: usize, handle: u64) -> bool,
}

/// Safe Rust wrapper around [`WorldApi`].
#[derive(Clone, Copy)]
pub struct World {
    api: WorldApi,
}

impl World {
    pub const fn new(api: WorldApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &WorldApi {
        &self.api
    }

    pub fn watch_files(&self, watcher: &FileWatcher, user: usize) -> Option<u64> {
        let handle = unsafe { (self.api.watch_files)(self.api.ctx, watcher, user) };
        (handle != 0).then_some(handle)
    }

    pub fn unwatch_files(&self, handle: u64) -> bool {
        (self.api.unwatch_files)(self.api.ctx, handle)
    }

    pub fn register_vfs_override(
        &self,
        path_suffix: &str,
        file_offset: u64,
        data: &[u8],
    ) -> Option<u64> {
        let handle = unsafe {
            (self.api.register_vfs_override)(
                self.api.ctx,
                Utf8::new(path_suffix),
                file_offset,
                data.as_ptr(),
                data.len(),
            )
        };
        (handle != 0).then_some(handle)
    }

    pub fn unregister_vfs_override(&self, handle: u64) -> bool {
        (self.api.unregister_vfs_override)(self.api.ctx, handle)
    }

    pub fn register_pre_upscale(&self, callback: PreUpscaleHookFn, user: usize) -> Option<u64> {
        let handle = (self.api.register_pre_upscale)(self.api.ctx, callback, user);
        (handle != 0).then_some(handle)
    }

    pub fn unregister_pre_upscale(&self, handle: u64) -> bool {
        (self.api.unregister_pre_upscale)(self.api.ctx, handle)
    }
}
