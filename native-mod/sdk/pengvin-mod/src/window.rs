//! ABI v1.6 `window`: the title window's pointer and the picture it shows.

/// The most points one `sample_shown` call reads.
pub const SAMPLE_SHOWN_MAX: u32 = 64;

/// A pixel of the title window, from its top left; laid out as `pengvin_window_point_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowPoint {
    pub x: i32,
    pub y: i32,
}

/// Raw C-ABI v1.6 table; laid out as `pengvin_window_api_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WindowApi {
    pub ctx: usize,
    /// Hides the pointer over the title window while any mod asks it hidden and no mod asks it
    /// visible (`input.set_cursor_visible`). Cleared when the mod closes. Any thread.
    pub set_cursor_hidden: unsafe extern "C" fn(ctx: usize, hidden: bool),
    /// Reads `count` (at most [`SAMPLE_SHOWN_MAX`]) window pixels of the title's picture at the
    /// next present into `out_rgba` (4 bytes each), waiting for it; `count` 0 answers the window's
    /// size alone. Not on the title's threads nor on the present path. See the C header.
    pub sample_shown: unsafe extern "C" fn(
        ctx: usize,
        points: *const WindowPoint,
        count: u32,
        out_rgba: *mut u8,
        out_width: *mut u32,
        out_height: *mut u32,
    ) -> bool,
}

impl WindowApi {
    /// A table whose calls all do nothing or refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn set_cursor_hidden(_: usize, _: bool) {}
        unsafe extern "C" fn sample_shown(
            _: usize,
            _: *const WindowPoint,
            _: u32,
            _: *mut u8,
            _: *mut u32,
            _: *mut u32,
        ) -> bool {
            false
        }
        Self { ctx, set_cursor_hidden, sample_shown }
    }
}
