//! ABI v1.6 pause menu: whose row of the title's pause menu a UI node is.

/// The title's own, or a row nobody claimed.
pub const PAUSE_ROW_TITLE: u32 = 0;
/// PengVIn's own rows.
pub const PAUSE_ROW_HOST: u32 = 1;
/// Claimed by the calling mod.
pub const PAUSE_ROW_THIS: u32 = 2;
/// Claimed by another mod.
pub const PAUSE_ROW_OTHER: u32 = 3;

/// Raw C-ABI v1.6 table for the pause menu.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PauseMenuApi {
    pub ctx: usize,
    /// `PAUSE_ROW_*` of the row whose UI node is at `row`. Any thread.
    pub row_owner: unsafe extern "C" fn(ctx: usize, row: usize) -> u32,
    /// Claims a row until the pause page closes; `false` when it is PengVIn's or another mod's.
    pub claim_row: unsafe extern "C" fn(ctx: usize, row: usize) -> bool,
}

impl PauseMenuApi {
    /// A table that knows no rows; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn row_owner(_: usize, _: usize) -> u32 {
            PAUSE_ROW_TITLE
        }
        unsafe extern "C" fn claim_row(_: usize, _: usize) -> bool {
            false
        }
        Self { ctx, row_owner, claim_row }
    }
}
