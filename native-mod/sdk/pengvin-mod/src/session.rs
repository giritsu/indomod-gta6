//! ABI v1.6 session: the title's paths, ending the title, and freeing canvases outside a pass.

use crate::Utf8;

/// Raw C-ABI v1.6 table for the session.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SessionApi {
    pub ctx: usize,
    /// Ends the title as the pause menu's Exit Game does. Any thread; returns at once. `true`
    /// when accepted or an exit is already under way; `false` during `pengvin_mod_entry` or on a
    /// host that cannot end the title.
    pub request_exit: unsafe extern "C" fn(ctx: usize) -> bool,
    /// Frees a canvas this mod made, from any thread, outside an overlay pass: it is gone from the
    /// next pass on. `false` when `id` is not a live canvas of this mod.
    pub canvas_release: unsafe extern "C" fn(ctx: usize, id: u32) -> bool,
    /// A host path to the path the title opens it by. The full UTF-8 length without the NUL,
    /// writing at most `cap - 1` bytes and a NUL; 0 for a relative, empty or invalid path.
    pub to_title_path: unsafe extern "C" fn(ctx: usize, host_path: Utf8, out: *mut u8, cap: usize) -> usize,
    /// A path the title would open to the host file it reaches; as `to_title_path`, and 0 when
    /// nothing is there.
    pub to_host_path: unsafe extern "C" fn(ctx: usize, title_path: Utf8, out: *mut u8, cap: usize) -> usize,
}

impl SessionApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn request_exit(_: usize) -> bool {
            false
        }
        unsafe extern "C" fn canvas_release(_: usize, _: u32) -> bool {
            false
        }
        unsafe extern "C" fn path(_: usize, _: Utf8, _: *mut u8, _: usize) -> usize {
            0
        }
        Self { ctx, request_exit, canvas_release, to_title_path: path, to_host_path: path }
    }
}
