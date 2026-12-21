//! ABI v1.6 detour chains: any number of mods hook one function; the newest runs first and its
//! original calls the one before it. `HooksApi::install_detour` still holds a function alone.

pub const HOOK_OK: u32 = 0;
/// Bad desc, target not title code, or detour not executable.
pub const HOOK_INVALID: u32 = 1;
/// `expected` does not match the function's own bytes.
pub const HOOK_BYTES_DIFFER: u32 = 2;
/// The first instructions cannot be moved.
pub const HOOK_UNSUPPORTED: u32 = 3;
/// No memory within reach of the target.
pub const HOOK_NO_MEMORY: u32 = 4;
/// The jump could not be written or restored now.
pub const HOOK_BUSY: u32 = 5;
/// `install_detour` holds it, or another hook covers its bytes.
pub const HOOK_TAKEN: u32 = 6;
/// No such handle or detour of this mod.
pub const HOOK_NOT_FOUND: u32 = 7;

/// A link to install, lent for the call only; laid out as `pengvin_detour_desc_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DetourDesc {
    /// `size_of::<DetourDesc>()`.
    pub size: u32,
    /// 0.
    pub flags: u32,
    pub target: usize,
    /// Null, or `expected_len` bytes the function starts with.
    pub expected: *const u8,
    /// 0, or 5 to 32.
    pub expected_len: usize,
    /// Win64 code.
    pub detour: usize,
    /// Optional, 8-aligned: set before the detour goes live.
    pub out_original: *mut usize,
}

impl DetourDesc {
    /// The `size` of a v1.6 request: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 48;
}

/// Raw C-ABI v1.6 table for detour chains.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DetoursApi {
    pub ctx: usize,
    /// `HOOK_*`; on `HOOK_OK` `*out_handle` names the link. Any thread.
    pub install: unsafe extern "C" fn(ctx: usize, desc: *const DetourDesc, out_handle: *mut u64) -> u32,
    /// Unlinks; never fails for a live handle.
    pub remove: unsafe extern "C" fn(ctx: usize, handle: u64) -> u32,
    /// Off: calls skip this link and go on down the chain.
    pub set_enabled: unsafe extern "C" fn(ctx: usize, handle: u64, enabled: bool) -> u32,
    /// The same for this mod's `install_detour` detour on `target`.
    pub set_target_enabled: unsafe extern "C" fn(ctx: usize, target: usize, enabled: bool) -> u32,
}

impl DetoursApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn install(_: usize, _: *const DetourDesc, _: *mut u64) -> u32 {
            HOOK_INVALID
        }
        unsafe extern "C" fn remove(_: usize, _: u64) -> u32 {
            HOOK_NOT_FOUND
        }
        unsafe extern "C" fn set_enabled(_: usize, _: u64, _: bool) -> u32 {
            HOOK_NOT_FOUND
        }
        unsafe extern "C" fn set_target_enabled(_: usize, _: usize, _: bool) -> u32 {
            HOOK_NOT_FOUND
        }
        Self { ctx, install, remove, set_enabled, set_target_enabled }
    }
}

/// Raw C-ABI v1.6 table: more about hooked functions; laid out as `pengvin_detours_more_api_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DetoursMoreApi {
    pub ctx: usize,
    /// The title's own bytes at `target..target + len`, as its executable holds them once
    /// relocated, whatever jumps, chains or patches are written there now. `false` when the range
    /// is not inside the title's image or its executable cannot be read. Any thread.
    pub original_bytes: unsafe extern "C" fn(ctx: usize, target: usize, out: *mut u8, len: usize) -> bool,
}

impl DetoursMoreApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn original_bytes(_: usize, _: usize, _: *mut u8, _: usize) -> bool {
            false
        }
        Self { ctx, original_bytes }
    }
}
