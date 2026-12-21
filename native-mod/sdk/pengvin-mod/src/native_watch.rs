//! ABI v1.6 native watch: watching the title's calls of one native from its scripts.

/// `(user, hash, args, argc, results) -> true` skips the native. On the script thread, inside the call.
pub type NativePreFn =
    unsafe extern "C" fn(user: usize, hash: u64, args: *const u64, argc: u32, results: *mut u64) -> bool;
/// `(user, hash, args, argc, results)` after the native ran. On the script thread, inside the call.
pub type NativePostFn =
    unsafe extern "C" fn(user: usize, hash: u64, args: *const u64, argc: u32, results: *const u64);

/// A watch to set, lent for the call only; laid out as `pengvin_native_watch_desc_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeWatchDesc {
    /// `size_of::<NativeWatchDesc>()`.
    pub size: u32,
    pub hash: u64,
    pub pre: Option<NativePreFn>,
    pub post: Option<NativePostFn>,
    pub user: usize,
}

impl NativeWatchDesc {
    /// The `size` of a v1.6 request: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 40;
}

/// Raw C-ABI v1.6 table for native watches.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NativeWatchApi {
    pub ctx: usize,
    /// A nonzero handle, or 0 when refused. Any thread.
    pub watch: unsafe extern "C" fn(ctx: usize, desc: *const NativeWatchDesc) -> u64,
    /// Returns once no callback of the watch runs. Not from inside one of its callbacks.
    pub unwatch: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
}

impl NativeWatchApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn watch(_: usize, _: *const NativeWatchDesc) -> u64 {
            0
        }
        unsafe extern "C" fn unwatch(_: usize, _: u64) -> bool {
            false
        }
        Self { ctx, watch, unwatch }
    }
}
