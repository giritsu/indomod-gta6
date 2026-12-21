//! ABI v1.6 keyboard: what the player's layout types, scan codes, and the window's state.

pub const WINDOW_FOCUSED: u32 = 1 << 0;
pub const WINDOW_VISIBLE: u32 = 1 << 1;
pub const WINDOW_OCCLUDED: u32 = 1 << 2;
pub const WINDOW_OCCLUSION_KNOWN: u32 = 1 << 3;

/// Raw C-ABI v1.6 table for the keyboard.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyboardApi {
    pub ctx: usize,
    /// The text the layout types for `vk` with `MOD_*` held: its full UTF-8 length, writing at most
    /// `cap` bytes (no NUL); 0 for none or a dead key.
    pub key_text: unsafe extern "C" fn(ctx: usize, vk: u8, modifiers: u8, out: *mut u8, cap: usize) -> usize,
    /// `MapVirtualKey(vk, MAPVK_VK_TO_VSC_EX)`; 0 for none.
    pub scan_code: unsafe extern "C" fn(ctx: usize, vk: u8) -> u32,
    /// `WINDOW_*` of the title's window.
    pub window_state: unsafe extern "C" fn(ctx: usize) -> u32,
}

impl KeyboardApi {
    /// A table whose calls all answer nothing; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn key_text(_: usize, _: u8, _: u8, _: *mut u8, _: usize) -> usize {
            0
        }
        unsafe extern "C" fn scan_code(_: usize, _: u8) -> u32 {
            0
        }
        unsafe extern "C" fn window_state(_: usize) -> u32 {
            0
        }
        Self { ctx, key_text, scan_code, window_state }
    }
}
