//! ABI v1.4 screens: reading and painting the pictures the title draws by itself at a given size,
//! such as the in-game phone's 512x1024 screen.
//!
//! A screen is one 8-bit RGBA colour target the title draws with no other target and no depth. A
//! watcher names a size; for every screen of that size it can read a region back and paint pixels
//! over what the title drew. Both happen when the title stops drawing into the screen, so a paint
//! lies over everything the title drew there and is in place before the title shows the picture
//! or uses it. A read sees what the title drew, without paints. A screen is named by a nonzero id
//! that stays the same while the title keeps the picture.

/// `(user, screen, rgba, len)`: a read is done. `rgba` is the region's rows, `read_width * 4`
/// bytes each, valid for the call only. Called on a thread of its own, never a title thread.
pub type ScreenReadFn = unsafe extern "C" fn(user: usize, screen: u64, rgba: *const u8, len: usize);

/// Raw C-ABI v1.4 table for screens.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScreensApi {
    pub ctx: usize,
    /// Registers a watcher. The `ScreenWatcher` is copied; it need live only for the call. Returns
    /// a nonzero handle, or 0 if refused (null, a `size` below `ScreenWatcher::SIZE_V1_4`, a width
    /// or height of 0 or past 16384, a read region outside the screen or past 4096x4096 pixels, or
    /// 64 watchers already).
    pub watch: unsafe extern "C" fn(ctx: usize, watcher: *const ScreenWatcher, user: usize) -> u64,
    /// Removes one of this mod's watchers and its paints. No read callback starts after it
    /// returns. A mod's watchers are removed when it shuts down.
    pub unwatch: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
    /// Sets what one of this mod's watchers paints on a screen, in place of what it painted there
    /// before, every time the title draws the screen. The pixels are copied. False if refused (a
    /// handle not this mod's, a `size` below `ScreenPaint::SIZE_V1_4`, a region outside the screen
    /// or past 4096x4096 pixels, or a 17th screen the watcher paints on, every screen counted as
    /// one).
    pub paint: unsafe extern "C" fn(ctx: usize, handle: u64, paint: *const ScreenPaint) -> bool,
}

impl ScreensApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn watch(_: usize, _: *const ScreenWatcher, _: usize) -> u64 {
            0
        }
        unsafe extern "C" fn unwatch(_: usize, _: u64) -> bool {
            false
        }
        unsafe extern "C" fn paint(_: usize, _: u64, _: *const ScreenPaint) -> bool {
            false
        }
        Self {
            ctx,
            watch,
            unwatch,
            paint,
        }
    }
}

/// What a watcher wants of the screens of one size.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScreenWatcher {
    /// `size_of::<ScreenWatcher>()`.
    pub size: u32,
    pub width: u32,
    pub height: u32,
    /// The region read back, in pixels; a zero `read_width` reads nothing.
    pub read_x: u32,
    pub read_y: u32,
    pub read_width: u32,
    pub read_height: u32,
    /// The least time between two reads of one screen, in milliseconds.
    pub read_every_ms: u32,
    pub on_read: Option<ScreenReadFn>,
}

impl ScreenWatcher {
    /// The `size` of a v1.4 watcher: the smallest a host accepts, whatever this struct grows to.
    pub const SIZE_V1_4: u32 = 40;
}

/// What a watcher paints on a screen, lent to `ScreensApi::paint` for the call only.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScreenPaint {
    /// `size_of::<ScreenPaint>()`.
    pub size: u32,
    pub x: u32,
    pub y: u32,
    /// A zero width, or null `pixels`, stops painting on `screen`.
    pub width: u32,
    pub height: u32,
    /// Bytes from one row of `pixels` to the next, at least `width * 4`.
    pub stride: u32,
    /// The screen's id from a read, or 0 for every screen of the watcher's size.
    pub screen: u64,
    /// `height` rows of `width` RGBA pixels, `stride` bytes apart.
    pub pixels: *const u8,
    /// `ScreenPaint::BLEND`, or 0.
    pub flags: u32,
    /// The paint shows on a frame only if at least `when_needed` of the `when_count` points in
    /// `when` have their colour then; 0 needed shows it always. The points are checked on the
    /// card in the title's own picture of that frame, before any paint is laid, so the paint
    /// comes and goes with what the title draws, whatever other paints cover the points.
    pub when_needed: u32,
    /// At most `ScreenPaint::MOST_POINTS`.
    pub when_count: u32,
    pub when: *const ScreenPoint,
}

impl ScreenPaint {
    /// The `size` of a v1.4 paint: the smallest a host accepts, whatever this struct grows to.
    pub const SIZE_V1_4: u32 = 64;
    /// The pixels are laid over the picture by their alpha, in place of replacing it.
    pub const BLEND: u32 = 1;
    pub const MOST_POINTS: u32 = 16;
}

/// A point of a screen and the colour it should have: each of red, green and blue within
/// `tolerance` of `colour`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenPoint {
    pub x: u32,
    pub y: u32,
    pub colour: [u8; 3],
    pub tolerance: u8,
}

/// Safe handle over [`ScreensApi`].
#[derive(Clone, Copy)]
pub struct Screens<'a> {
    pub(crate) api: &'a ScreensApi,
}

impl Screens<'_> {
    /// Registers `watcher`; `user` is passed back as the first argument of its callback.
    pub fn watch(&self, watcher: &ScreenWatcher, user: usize) -> Option<u64> {
        // SAFETY: `watcher` is live; the host copies it before returning.
        let handle = unsafe { (self.api.watch)(self.api.ctx, watcher, user) };
        (handle != 0).then_some(handle)
    }

    pub fn unwatch(&self, handle: u64) -> bool {
        // SAFETY: plain values.
        unsafe { (self.api.unwatch)(self.api.ctx, handle) }
    }

    /// Paints `rgba`, rows of `width * 4` bytes, at `(x, y)` on `screen` (0: every screen of the
    /// watcher's size), in place of what the title drew there. An empty `rgba` stops painting
    /// there.
    pub fn paint(&self, handle: u64, screen: u64, rect: (u32, u32, u32, u32), rgba: &[u8]) -> bool {
        self.paint_when(handle, screen, rect, rgba, 0, &[], 0)
    }

    /// As [`Screens::paint`], with `ScreenPaint`'s `flags`, and shown only while at least
    /// `needed` of the points `when` have their colour.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_when(
        &self,
        handle: u64,
        screen: u64,
        (x, y, width, height): (u32, u32, u32, u32),
        rgba: &[u8],
        flags: u32,
        when: &[ScreenPoint],
        needed: u32,
    ) -> bool {
        let full = (width as usize) * (height as usize) * 4;
        if !rgba.is_empty() && rgba.len() < full {
            return false;
        }
        let paint = ScreenPaint {
            size: size_of::<ScreenPaint>() as u32,
            x,
            y,
            width: if rgba.is_empty() { 0 } else { width },
            height,
            stride: width * 4,
            screen,
            pixels: rgba.as_ptr(),
            flags,
            when_needed: needed,
            when_count: when.len() as u32,
            when: when.as_ptr(),
        };
        // SAFETY: `paint` and what it points at are live; the host copies them.
        unsafe { (self.api.paint)(self.api.ctx, handle, &paint) }
    }
}
