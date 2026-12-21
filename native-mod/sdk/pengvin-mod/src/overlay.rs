//! GPU-composited 2D HUD overlay surface borrowed during `ModCallbacks::overlay`.

pub use crate::Utf8;

pub type Shape = unsafe extern "C" fn(usize, f32, f32, f32, f32, f32, f32, f32, f32, f32);
pub type Outline = unsafe extern "C" fn(usize, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32);

/// Indexed 2D triangle-mesh vertex in output pixels with normalized UV and straight RGBA color.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshVertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Borrowed only during `ModCallbacks::overlay`. All coordinates are in output pixels and colors
/// are straight RGBA in `0.0..=1.0`.
#[repr(C)]
pub struct Overlay {
    pub size: u32,
    pub ctx: usize,
    pub width: f32,
    pub height: f32,
    /// `x, y, width, height, r, g, b, a, radius`
    pub rect: Shape,
    /// `x, y, width, height, r, g, b, a, radius, thickness`
    pub outline: Outline,
    /// `x1, y1, x2, y2, r, g, b, a, thickness`
    pub line: Shape,
    /// `x, y, text, scale, r, g, b, a, alignment (0 left, 1 center, 2 right)`
    pub text: unsafe extern "C" fn(usize, f32, f32, Utf8, f32, f32, f32, f32, f32, i32),
    pub measure: unsafe extern "C" fn(usize, Utf8, f32, *mut f32, *mut f32),
    /// Absolute path, `x, y, width, height`, and RGBA tint.
    pub image: unsafe extern "C" fn(usize, Utf8, f32, f32, f32, f32, f32, f32, f32, f32) -> i32,
    /// Intersected screen-space clip rectangle: `x, y, width, height`.
    pub push_clip: unsafe extern "C" fn(usize, f32, f32, f32, f32),
    pub pop_clip: unsafe extern "C" fn(usize),
    /// Streaming RGBA8 canvas: `width, height` -> nonzero handle on success, `0` on failure.
    pub canvas_create: unsafe extern "C" fn(usize, u32, u32) -> u32,
    /// `id, rgba, byte_len, stride_bytes` -> `1` on success, `0` on failure.
    pub canvas_update: unsafe extern "C" fn(usize, u32, *const u8, usize, u32) -> i32,
    /// `id, x, y, width, height`, and RGBA tint -> `1` on success, `0` on failure.
    pub canvas_draw:
        unsafe extern "C" fn(usize, u32, f32, f32, f32, f32, f32, f32, f32, f32) -> i32,
    pub canvas_destroy: unsafe extern "C" fn(usize, u32),
    /// Additive-blended image (RGB overdrive `0..=2`, alpha `0..=1`).
    pub image_add:
        unsafe extern "C" fn(usize, Utf8, f32, f32, f32, f32, f32, f32, f32, f32) -> i32,
    /// Evict a cached image path so subsequent loads re-read disk.
    pub image_release: unsafe extern "C" fn(usize, Utf8) -> i32,
    /// Decode PNG/JPEG/BMP/GIF/WebP bytes under an arbitrary `u64` key.
    pub image_load_memory:
        unsafe extern "C" fn(usize, u64, *const u8, usize, *mut u32, *mut u32) -> i32,
    /// Draw an in-memory image (`additive != 0` enables RGB overdrive blending).
    pub image_draw_memory:
        unsafe extern "C" fn(usize, u64, f32, f32, f32, f32, f32, f32, f32, f32, i32) -> i32,
    /// Evict an in-memory decoded image by key.
    pub image_release_memory: unsafe extern "C" fn(usize, u64) -> i32,
    /// Update a sub-rectangle `[x..x+w, y..y+h]` of a streaming RGBA8 canvas.
    pub canvas_update_rect:
        unsafe extern "C" fn(usize, u32, u32, u32, u32, u32, *const u8, usize, u32) -> i32,
    /// Additive-blended canvas draw (RGB overdrive `0..=2`, alpha `0..=1`).
    pub canvas_draw_add:
        unsafe extern "C" fn(usize, u32, f32, f32, f32, f32, f32, f32, f32, f32) -> i32,
    /// Filled (`thickness <= 0`) or stroked circle: `cx, cy, radius, RGBA, thickness`.
    pub circle: unsafe extern "C" fn(usize, f32, f32, f32, f32, f32, f32, f32, f32),
    /// Filled triangle: `x0, y0, x1, y1, x2, y2, RGBA`.
    pub triangle: unsafe extern "C" fn(usize, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    /// 4-corner gradient rect: `x, y, w, h, corners` (`[tl, tr, br, bl]` straight RGBA).
    pub rect_gradient: unsafe extern "C" fn(usize, f32, f32, f32, f32, *const [f32; 4]),
    /// Indexed 2D triangle mesh (`canvas_id == 0` for untextured vertex colors).
    pub draw_mesh:
        unsafe extern "C" fn(usize, u32, *const MeshVertex, usize, *const u32, usize),
}

impl Overlay {
    pub fn text_scale(&self, size: f32) -> f32 {
        const SAMPLE: &str = "The quick brown fox jumps over the lazy dog";
        const SAMPLE_EM: f32 = 20.764;
        let want = SAMPLE_EM * size * self.height;
        let mut scale = (size * self.height / 16.0).clamp(0.25, 16.0);
        let mut best = (f32::INFINITY, scale);
        for _ in 0..4 {
            let (width, _) = self.measure(SAMPLE, scale);
            if !width.is_finite() || width <= 0.0 {
                break;
            }
            let miss = (width - want).abs();
            if miss < best.0 {
                best = (miss, scale);
            }
            scale = (scale * want / width).clamp(0.25, 16.0);
        }
        best.1
    }

    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4], radius: f32) {
        // SAFETY: `self.ctx` is live for the duration of the overlay callback.
        unsafe {
            (self.rect)(
                self.ctx, x, y, w, h, color[0], color[1], color[2], color[3], radius,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn outline(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
        radius: f32,
        thickness: f32,
    ) {
        // SAFETY: `self.ctx` is live for the duration of the overlay callback.
        unsafe {
            (self.outline)(
                self.ctx, x, y, w, h, color[0], color[1], color[2], color[3], radius, thickness,
            );
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: [f32; 4], thickness: f32) {
        // SAFETY: `self.ctx` is live for the duration of the overlay callback.
        unsafe {
            (self.line)(
                self.ctx, x1, y1, x2, y2, color[0], color[1], color[2], color[3], thickness,
            );
        }
    }

    pub fn text(
        &self,
        x: f32,
        y: f32,
        text: &str,
        scale: f32,
        color: [f32; 4],
        align: i32,
    ) {
        // SAFETY: `text` is borrowed only for the synchronous draw call.
        unsafe {
            (self.text)(
                self.ctx,
                x,
                y,
                Utf8::new(text),
                scale,
                color[0],
                color[1],
                color[2],
                color[3],
                align,
            );
        }
    }

    pub fn measure(&self, text: &str, scale: f32) -> (f32, f32) {
        let mut w = 0.0_f32;
        let mut h = 0.0_f32;
        // SAFETY: `text`, `w`, and `h` are live for the synchronous measure call.
        unsafe {
            (self.measure)(self.ctx, Utf8::new(text), scale, &raw mut w, &raw mut h);
        }
        (w, h)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image(&self, path: &str, x: f32, y: f32, w: f32, h: f32, tint: [f32; 4]) -> bool {
        // SAFETY: `path` is borrowed only for the synchronous call.
        unsafe {
            (self.image)(
                self.ctx,
                Utf8::new(path),
                x,
                y,
                w,
                h,
                tint[0],
                tint[1],
                tint[2],
                tint[3],
            ) != 0
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { (self.push_clip)(self.ctx, x, y, w, h) };
    }

    pub fn pop_clip(&self) {
        unsafe { (self.pop_clip)(self.ctx) };
    }

    pub fn canvas_create(&self, width: u32, height: u32) -> Option<u32> {
        let id = unsafe { (self.canvas_create)(self.ctx, width, height) };
        (id != 0).then_some(id)
    }

    pub fn canvas_update(&self, id: u32, rgba: &[u8], stride_bytes: u32) -> bool {
        unsafe { (self.canvas_update)(self.ctx, id, rgba.as_ptr(), rgba.len(), stride_bytes) != 0 }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn canvas_update_rect(
        &self,
        id: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        rgba: &[u8],
        stride_bytes: u32,
    ) -> bool {
        unsafe {
            (self.canvas_update_rect)(
                self.ctx,
                id,
                x,
                y,
                w,
                h,
                rgba.as_ptr(),
                rgba.len(),
                stride_bytes,
            ) != 0
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn canvas_draw(&self, id: u32, x: f32, y: f32, w: f32, h: f32, tint: [f32; 4]) -> bool {
        unsafe {
            (self.canvas_draw)(
                self.ctx, id, x, y, w, h, tint[0], tint[1], tint[2], tint[3],
            ) != 0
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn canvas_draw_add(
        &self,
        id: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: [f32; 4],
    ) -> bool {
        unsafe {
            (self.canvas_draw_add)(
                self.ctx, id, x, y, w, h, tint[0], tint[1], tint[2], tint[3],
            ) != 0
        }
    }

    pub fn canvas_destroy(&self, id: u32) {
        unsafe { (self.canvas_destroy)(self.ctx, id) };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_add(&self, path: &str, x: f32, y: f32, w: f32, h: f32, tint: [f32; 4]) -> bool {
        unsafe {
            (self.image_add)(
                self.ctx,
                Utf8::new(path),
                x,
                y,
                w,
                h,
                tint[0],
                tint[1],
                tint[2],
                tint[3],
            ) != 0
        }
    }

    pub fn image_release(&self, path: &str) -> bool {
        unsafe { (self.image_release)(self.ctx, Utf8::new(path)) != 0 }
    }

    pub fn image_load_memory(&self, key: u64, encoded: &[u8]) -> Option<(u32, u32)> {
        let mut w = 0u32;
        let mut h = 0u32;
        let ok = unsafe {
            (self.image_load_memory)(
                self.ctx,
                key,
                encoded.as_ptr(),
                encoded.len(),
                &raw mut w,
                &raw mut h,
            ) != 0
        };
        ok.then_some((w, h))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn image_draw_memory(
        &self,
        key: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        tint: [f32; 4],
        additive: bool,
    ) -> bool {
        unsafe {
            (self.image_draw_memory)(
                self.ctx,
                key,
                x,
                y,
                w,
                h,
                tint[0],
                tint[1],
                tint[2],
                tint[3],
                i32::from(additive),
            ) != 0
        }
    }

    pub fn image_release_memory(&self, key: u64) -> bool {
        unsafe { (self.image_release_memory)(self.ctx, key) != 0 }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: [f32; 4], thickness: f32) {
        unsafe {
            (self.circle)(
                self.ctx, cx, cy, radius, color[0], color[1], color[2], color[3], thickness,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn triangle(
        &self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: [f32; 4],
    ) {
        unsafe {
            (self.triangle)(
                self.ctx, x0, y0, x1, y1, x2, y2, color[0], color[1], color[2], color[3],
            );
        }
    }

    pub fn rect_gradient(&self, x: f32, y: f32, w: f32, h: f32, corners: &[[f32; 4]; 4]) {
        unsafe { (self.rect_gradient)(self.ctx, x, y, w, h, corners.as_ptr()) };
    }

    pub fn draw_mesh(&self, canvas_id: u32, vertices: &[MeshVertex], indices: &[u32]) {
        unsafe {
            (self.draw_mesh)(
                self.ctx,
                canvas_id,
                vertices.as_ptr(),
                vertices.len(),
                indices.as_ptr(),
                indices.len(),
            );
        }
    }
}
