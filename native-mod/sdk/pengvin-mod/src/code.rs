//! ABI v1.6 code near the title: blocks a mod builds code in, patches made with every other title
//! thread stopped, and function tables for that code.

pub const CODE_OK: u32 = 0;
pub const CODE_INVALID: u32 = 1;
/// Expected bytes differ; nothing was written.
pub const CODE_MISMATCH: u32 = 2;
/// A thread stayed inside a patch, or threads did not stop in time.
pub const CODE_BUSY: u32 = 3;
/// The protection change was refused.
pub const CODE_FAILED: u32 = 4;
pub const CODE_PATCH_MAX: u32 = 64;

/// One patch, lent for the call only; laid out as `pengvin_code_patch_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CodePatch {
    /// `size_of::<CodePatch>()`.
    pub size: u32,
    /// 1 to [`CODE_PATCH_MAX`].
    pub len: u32,
    /// In the title's image or one of this mod's near blocks.
    pub addr: usize,
    /// Null, or `len` bytes the site must hold.
    pub expected: *const u8,
    /// `len` bytes to write.
    pub bytes: *const u8,
    /// Null, or `len` bytes: what the site held.
    pub out_previous: *mut u8,
}

impl CodePatch {
    /// The `size` of a v1.6 patch: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 40;
}

/// Raw C-ABI v1.6 table for code near the title.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CodeApi {
    pub ctx: usize,
    /// Zeroed whole pages within rel32 reach of the whole title image; `PAGE_READWRITE` or
    /// `PAGE_EXECUTE_READWRITE`. 0 on failure.
    pub near_alloc: unsafe extern "C" fn(ctx: usize, len: usize, access: u32) -> usize,
    pub near_protect: unsafe extern "C" fn(ctx: usize, addr: usize, len: usize, access: u32) -> bool,
    pub near_free: unsafe extern "C" fn(ctx: usize, addr: usize) -> bool,
    /// `CODE_*`.
    pub patch_paused:
        unsafe extern "C" fn(ctx: usize, patches: *const CodePatch, count: usize, attempts: u32) -> u32,
    pub add_function_table:
        unsafe extern "C" fn(ctx: usize, functions: *const core::ffi::c_void, count: u32, base: u64) -> bool,
    pub delete_function_table: unsafe extern "C" fn(ctx: usize, functions: *const core::ffi::c_void) -> bool,
}

impl CodeApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn near_alloc(_: usize, _: usize, _: u32) -> usize {
            0
        }
        unsafe extern "C" fn near_protect(_: usize, _: usize, _: usize, _: u32) -> bool {
            false
        }
        unsafe extern "C" fn near_free(_: usize, _: usize) -> bool {
            false
        }
        unsafe extern "C" fn patch_paused(_: usize, _: *const CodePatch, _: usize, _: u32) -> u32 {
            CODE_INVALID
        }
        unsafe extern "C" fn add_function_table(_: usize, _: *const core::ffi::c_void, _: u32, _: u64) -> bool {
            false
        }
        unsafe extern "C" fn delete_function_table(_: usize, _: *const core::ffi::c_void) -> bool {
            false
        }
        Self { ctx, near_alloc, near_protect, near_free, patch_paused, add_function_table, delete_function_table }
    }
}
