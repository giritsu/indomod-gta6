//! Pictures laid over the title's own textures (ABI v1.3), such as a page on a screen in the
//! title's world.

/// A picture for every RGBA8 texture of exactly `width` x `height` the title draws or copies into.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TextureLayer {
    /// `size_of::<TextureLayer>() as u32`.
    pub size: u32,
    pub width: u32,
    pub height: u32,
    /// How many boxes `boxes` holds; 0 lays the whole picture.
    pub box_count: u32,
    /// `width * height` texels of 4 bytes, top row first, in the texture's own encoding. The host
    /// copies them before `set` returns.
    pub rgba: *const u8,
    pub rgba_len: usize,
    /// The parts laid, as `[left, top, right, bottom]`; the title's own picture stays elsewhere.
    pub boxes: *const [u32; 4],
}

/// Raw C-ABI table for texture layers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TextureLayersApi {
    pub ctx: usize,
    /// Lays `layer` each time the title is done with such a texture, in place of the mod's layer of
    /// that size; false when refused.
    pub set: unsafe extern "C" fn(ctx: usize, layer: *const TextureLayer) -> bool,
    /// Takes the mod's layer of that size away; false when there was none.
    pub clear: unsafe extern "C" fn(ctx: usize, width: u32, height: u32) -> bool,
    /// How often the mod's layer of that size was laid since it was first set; stays 0 while the
    /// title has no such texture.
    pub laid: unsafe extern "C" fn(ctx: usize, width: u32, height: u32) -> u64,
}

impl TextureLayersApi {
    /// A table whose calls all refuse; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn set(_: usize, _: *const TextureLayer) -> bool {
            false
        }
        unsafe extern "C" fn clear(_: usize, _: u32, _: u32) -> bool {
            false
        }
        unsafe extern "C" fn laid(_: usize, _: u32, _: u32) -> u64 {
            0
        }
        Self { ctx, set, clear, laid }
    }
}

/// Safe handle over [`TextureLayersApi`].
#[derive(Clone, Copy)]
pub struct TextureLayers<'a> {
    pub(crate) api: &'a TextureLayersApi,
}

impl TextureLayers<'_> {
    /// Lays `boxes` of the picture (all of it when empty) over every RGBA8 texture of its size;
    /// false when refused, or on a host from before ABI v1.3.
    pub fn set(&self, width: u32, height: u32, rgba: &[u8], boxes: &[[u32; 4]]) -> bool {
        let Ok(box_count) = u32::try_from(boxes.len()) else {
            return false;
        };
        let layer = TextureLayer {
            size: size_of::<TextureLayer>() as u32,
            width,
            height,
            box_count,
            rgba: rgba.as_ptr(),
            rgba_len: rgba.len(),
            boxes: boxes.as_ptr(),
        };
        // SAFETY: the host pins `ctx` for the mod's lifetime and reads `layer` only during the call.
        unsafe { (self.api.set)(self.api.ctx, &layer) }
    }

    pub fn clear(&self, width: u32, height: u32) -> bool {
        // SAFETY: as in `set`.
        unsafe { (self.api.clear)(self.api.ctx, width, height) }
    }

    pub fn laid(&self, width: u32, height: u32) -> u64 {
        // SAFETY: as in `set`.
        unsafe { (self.api.laid)(self.api.ctx, width, height) }
    }
}
