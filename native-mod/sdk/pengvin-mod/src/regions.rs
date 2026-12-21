//! ABI v1.6 memory regions: `VirtualQuery` over the whole process.

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_FREE: u32 = 0x10000;
pub const MEM_PRIVATE: u32 = 0x20000;
pub const MEM_MAPPED: u32 = 0x40000;
pub const MEM_IMAGE: u32 = 0x100_0000;
/// The title's own reservations (`VirtualAlloc`, views).
pub const OWNER_TITLE: u32 = 1;
/// The title's image, host libraries, PengVIn's stubs.
pub const OWNER_IMAGE: u32 = 2;
/// Any other memory: the heap, mappings, stacks.
pub const OWNER_HOST: u32 = 3;

/// One answer of [`RegionsApi::query`], laid out as `pengvin_memory_region_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryRegion {
    /// Set by the caller: `size_of::<MemoryRegion>()`.
    pub size: u32,
    /// `OWNER_*`, 0 when free.
    pub owner: u32,
    /// The page holding the address.
    pub base: usize,
    /// The start of the reservation, image or mapping; 0 when free.
    pub allocation_base: usize,
    /// From `base` to the end of the run alike in state, protect and type.
    pub region_size: u64,
    /// `MEM_COMMIT`, `MEM_RESERVE` or `MEM_FREE`.
    pub state: u32,
    /// `PAGE_*`; 0 unless committed.
    pub protect: u32,
    pub allocation_protect: u32,
    /// `VirtualQuery`'s `Type`: `MEM_PRIVATE`, `MEM_MAPPED` or `MEM_IMAGE`; 0 when free.
    pub kind: u32,
}

impl MemoryRegion {
    /// The `size` of a v1.6 answer: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 48;
}

/// Raw C-ABI v1.6 table for memory regions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RegionsApi {
    pub ctx: usize,
    /// Any thread except inside `CodeApi::patch_paused`. `false` only for a null `out`, a `size`
    /// below 48, or an address past user space.
    pub query: unsafe extern "C" fn(ctx: usize, addr: usize, out: *mut MemoryRegion) -> bool,
}

impl RegionsApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn query(_: usize, _: usize, _: *mut MemoryRegion) -> bool {
            false
        }
        Self { ctx, query }
    }
}
