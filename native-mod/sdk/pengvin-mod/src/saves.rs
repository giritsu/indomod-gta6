//! ABI v1.6 saves: a mod's own blobs in the title's save containers, kept beside the title's.
//! Each mod's blob names are its own, and the title never sees them.

use crate::Utf8;

/// The most bytes one blob holds.
pub const SAVE_BLOB_MOST: u32 = 65536;
/// No blob of that name.
pub const SAVE_ABSENT: i64 = -1;
/// The read failed.
pub const SAVE_FAILED: i64 = -2;

/// Lent for one watcher callback; laid out as `pengvin_save_blobs_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SaveBlobs {
    pub ctx: usize,
    /// The blob's full length, writing at most `cap` bytes; [`SAVE_ABSENT`] or [`SAVE_FAILED`].
    pub read: unsafe extern "C" fn(ctx: usize, name: Utf8, out: *mut u8, cap: usize) -> i64,
    /// In `on_write` only: joins the title's update.
    pub write: unsafe extern "C" fn(ctx: usize, name: Utf8, data: *const u8, len: usize) -> bool,
    pub erase: unsafe extern "C" fn(ctx: usize, name: Utf8) -> bool,
    /// Whether the title's own read or update names this blob: in `on_read`, a blob it asked
    /// for (a read asking for no names asks for all); in `on_write`, one it writes or erases.
    pub title_touches: unsafe extern "C" fn(ctx: usize, name: Utf8) -> bool,
}

/// A mod's save watcher, copied by `watch`; laid out as `pengvin_save_watcher_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SaveWatcher {
    /// `size_of::<SaveWatcher>()`.
    pub size: u32,
    /// The title is about to read blobs from `container`.
    pub on_read_begins: Option<unsafe extern "C" fn(user: usize, container: Utf8)>,
    /// The title has read blobs from `container`; `blobs` reads this mod's own from it.
    pub on_read: Option<unsafe extern "C" fn(user: usize, container: Utf8, blobs: *const SaveBlobs)>,
    /// The title submits an update of `container`; `blobs`' writes and erases join it.
    pub on_write: Option<unsafe extern "C" fn(user: usize, container: Utf8, blobs: *const SaveBlobs)>,
    /// After `on_write`: whether the title's submit of that update was accepted.
    pub on_write_done: Option<unsafe extern "C" fn(user: usize, container: Utf8, accepted: bool)>,
}

impl SaveWatcher {
    /// The `size` of a v1.6 watcher: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 40;
}

/// Raw C-ABI v1.6 table for saves.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SavesApi {
    pub ctx: usize,
    /// A nonzero handle, or 0.
    pub watch: unsafe extern "C" fn(ctx: usize, watcher: *const SaveWatcher, user: usize) -> u64,
    pub unwatch: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// Reads one blob from `container` now, outside the title's own reads. Any thread.
    pub read_now:
        unsafe extern "C" fn(ctx: usize, container: Utf8, name: Utf8, out: *mut u8, cap: usize) -> i64,
}

impl SavesApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn watch(_: usize, _: *const SaveWatcher, _: usize) -> u64 {
            0
        }
        unsafe extern "C" fn unwatch(_: usize, _: u64) -> bool {
            false
        }
        unsafe extern "C" fn read_now(_: usize, _: Utf8, _: Utf8, _: *mut u8, _: usize) -> i64 {
            SAVE_FAILED
        }
        Self { ctx, watch, unwatch, read_now }
    }
}
