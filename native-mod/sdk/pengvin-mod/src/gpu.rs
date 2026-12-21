//! GPU overlay, card-grab capture, and streamed texture override services (ABI v1.1).

/// A premultiplied RGBA8 external overlay frame supplied by a mod on the Vulkan present thread.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ExternalOverlayFrame {
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub rgba_ptr: *const u8,
    pub rgba_len: usize,
    /// Normalized `[left, top, right, bottom]` in `0..=1`; `[0.0, 0.0, 1.0, 1.0]` for full screen.
    pub placement: [f32; 4],
}

impl Default for ExternalOverlayFrame {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            generation: 0,
            rgba_ptr: std::ptr::null(),
            rgba_len: 0,
            placement: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

/// Callback invoked on the present thread to fetch an external RGBA8 overlay frame.
/// Return `true` after populating `out_frame` to display the overlay, or `false` to hide it.
pub type ExternalOverlayProviderFn = unsafe extern "C" fn(
    user: usize,
    width: u32,
    height: u32,
    out_frame: *mut ExternalOverlayFrame,
) -> bool;

/// Notification callback invoked when a pending card-grab frame finishes GPU readback.
pub type CardGrabNotifyFn = unsafe extern "C" fn(user: usize);

/// Callback receiving a completed card-grab frame synchronously inside `card_grab_take_cropped`.
pub type CardGrabTakeFn = unsafe extern "C" fn(
    user: usize,
    seq: u32,
    width: u32,
    height: u32,
    has_rect: bool,
    rect: *const [u32; 4],
    rgba_ptr: *const u8,
    rgba_len: usize,
);

/// Callback invoked on the decoded RGBA8 band `[v_min, v_max]` of a runtime-registered custom BC7
/// texture override (`rgba` holds `w * h * 4` bytes starting at row `y0` within `uv_w x uv_h`).
pub type CustomBc7PatchFn = unsafe extern "C" fn(
    rgba: *mut u8,
    w: usize,
    h: usize,
    y0: usize,
    uv_w: usize,
    uv_h: usize,
    name_hash: u64,
    user_data: usize,
);

/// Raw C-ABI v1.1 table for external overlay composition, card-grab readback, and texture overrides.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GpuExtApi {
    pub ctx: usize,
    pub set_external_overlay:
        unsafe extern "C" fn(ctx: usize, provider: Option<ExternalOverlayProviderFn>, user: usize),
    pub card_grab_set_notify:
        unsafe extern "C" fn(ctx: usize, cb: Option<CardGrabNotifyFn>, user: usize),
    pub card_grab_last_extent:
        unsafe extern "C" fn(ctx: usize, out_w: *mut u32, out_h: *mut u32) -> bool,
    pub card_grab_request_cropped:
        unsafe extern "C" fn(ctx: usize, seq: u32, has_rect: bool, rect: *const [u32; 4]),
    pub card_grab_has_ready: unsafe extern "C" fn(ctx: usize) -> bool,
    pub card_grab_take_cropped:
        unsafe extern "C" fn(ctx: usize, cb: CardGrabTakeFn, user: usize) -> bool,
    pub tex_set_enabled: unsafe extern "C" fn(ctx: usize, on: bool),
    pub tex_enabled: unsafe extern "C" fn(ctx: usize) -> bool,
    pub tex_set_mask_colours_styled: unsafe extern "C" fn(
        ctx: usize,
        name_hash: u64,
        zones_present: u8,
        zones_rgb: *const [[u8; 3]; 3],
        has_eye: bool,
        eye_rgb: *const [u8; 3],
        eye_style: u8,
    ) -> bool,
    pub tex_set_eye_scope: unsafe extern "C" fn(ctx: usize, scope: u8) -> bool,
    pub tex_set_eye_colour:
        unsafe extern "C" fn(ctx: usize, lead: u8, has_rgb: bool, rgb: *const [u8; 3]) -> bool,
    pub tex_set_player_eye:
        unsafe extern "C" fn(ctx: usize, has_rgb: bool, rgb: *const [u8; 3]) -> bool,
    pub tex_private_eye_texture: unsafe extern "C" fn(ctx: usize) -> u64,
    pub tex_register_custom_bc7: unsafe extern "C" fn(
        ctx: usize,
        name_hash: u64,
        v_min: f32,
        v_max: f32,
        patch: CustomBc7PatchFn,
        user_data: usize,
    ),
    pub tex_bump_custom_bc7: unsafe extern "C" fn(ctx: usize, name_hash: u64) -> bool,
}

/// Ergonomic Rust wrapper around [`GpuExtApi`].
#[derive(Clone, Copy)]
pub struct GpuExt {
    api: GpuExtApi,
}

/// Completed GPU card-grab result: `(seq, width, height, crop_rect, rgba)`.
pub type CardGrabFrame = (u32, u32, u32, Option<[u32; 4]>, Vec<u8>);

impl GpuExt {
    pub const fn new(api: GpuExtApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &GpuExtApi {
        &self.api
    }

    /// Registers or clears (`None`) an external premultiplied-RGBA8 overlay provider.
    ///
    /// # Safety
    /// When `provider` is `Some`, it and `user` must remain valid until cleared or mod shutdown.
    pub unsafe fn set_external_overlay(
        &self,
        provider: Option<ExternalOverlayProviderFn>,
        user: usize,
    ) {
        unsafe { (self.api.set_external_overlay)(self.api.ctx, provider, user) };
    }

    /// Registers or clears (`None`) a wake callback invoked when a card grab finishes.
    ///
    /// # Safety
    /// When `cb` is `Some`, it and `user` must remain valid until cleared or mod shutdown.
    pub unsafe fn card_grab_set_notify(&self, cb: Option<CardGrabNotifyFn>, user: usize) {
        unsafe { (self.api.card_grab_set_notify)(self.api.ctx, cb, user) };
    }

    pub fn card_grab_last_extent(&self) -> Option<(u32, u32)> {
        let mut w = 0u32;
        let mut h = 0u32;
        let ok = unsafe { (self.api.card_grab_last_extent)(self.api.ctx, &raw mut w, &raw mut h) };
        ok.then_some((w, h))
    }

    pub fn card_grab_request_cropped(&self, seq: u32, rect: Option<[u32; 4]>) {
        let (has_rect, rect_ptr) = match &rect {
            Some(r) => (true, std::ptr::from_ref(r)),
            None => (false, std::ptr::null()),
        };
        unsafe { (self.api.card_grab_request_cropped)(self.api.ctx, seq, has_rect, rect_ptr) };
    }

    pub fn card_grab_has_ready(&self) -> bool {
        unsafe { (self.api.card_grab_has_ready)(self.api.ctx) }
    }

    /// Takes the next ready card-grab frame by invoking `cb` synchronously with borrowed RGBA data.
    ///
    /// # Safety
    /// `cb` must treat `rect` and `rgba_ptr[..rgba_len]` as valid only for the call's duration.
    pub unsafe fn card_grab_take_cropped_raw(&self, cb: CardGrabTakeFn, user: usize) -> bool {
        unsafe { (self.api.card_grab_take_cropped)(self.api.ctx, cb, user) }
    }

    /// Takes the next ready card-grab frame, copying its RGBA bytes into a `Vec<u8>`.
    pub fn card_grab_take_cropped(&self) -> Option<CardGrabFrame> {
        unsafe extern "C" fn collect(
            user: usize,
            seq: u32,
            width: u32,
            height: u32,
            has_rect: bool,
            rect: *const [u32; 4],
            rgba_ptr: *const u8,
            rgba_len: usize,
        ) {
            let slot = unsafe { &mut *(user as *mut Option<CardGrabFrame>) };
            let crop = if has_rect && !rect.is_null() {
                Some(unsafe { rect.read() })
            } else {
                None
            };
            let rgba = if rgba_ptr.is_null() || rgba_len == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(rgba_ptr, rgba_len) }.to_vec()
            };
            *slot = Some((seq, width, height, crop, rgba));
        }

        let mut out: Option<CardGrabFrame> = None;
        let ok = unsafe {
            (self.api.card_grab_take_cropped)(
                self.api.ctx,
                collect,
                std::ptr::from_mut(&mut out) as usize,
            )
        };
        if ok { out } else { None }
    }

    pub fn tex_set_enabled(&self, on: bool) {
        unsafe { (self.api.tex_set_enabled)(self.api.ctx, on) };
    }

    pub fn tex_enabled(&self) -> bool {
        unsafe { (self.api.tex_enabled)(self.api.ctx) }
    }

    pub fn tex_set_mask_colours_styled(
        &self,
        name_hash: u64,
        zones: [Option<[u8; 3]>; 3],
        eye: Option<[u8; 3]>,
        eye_style: u8,
    ) -> bool {
        let mut zones_present = 0u8;
        let mut zones_rgb = [[0u8; 3]; 3];
        for (i, z) in zones.into_iter().enumerate() {
            if let Some(rgb) = z {
                zones_present |= 1u8 << i;
                zones_rgb[i] = rgb;
            }
        }
        let (has_eye, eye_rgb) = match eye {
            Some(rgb) => (true, rgb),
            None => (false, [0u8; 3]),
        };
        unsafe {
            (self.api.tex_set_mask_colours_styled)(
                self.api.ctx,
                name_hash,
                zones_present,
                &raw const zones_rgb,
                has_eye,
                &raw const eye_rgb,
                eye_style,
            )
        }
    }

    pub fn tex_set_eye_scope(&self, scope: u8) -> bool {
        unsafe { (self.api.tex_set_eye_scope)(self.api.ctx, scope) }
    }

    pub fn tex_set_eye_colour(&self, lead: u8, rgb: Option<[u8; 3]>) -> bool {
        let (has_rgb, arr) = match rgb {
            Some(c) => (true, c),
            None => (false, [0u8; 3]),
        };
        unsafe { (self.api.tex_set_eye_colour)(self.api.ctx, lead, has_rgb, &raw const arr) }
    }

    pub fn tex_set_player_eye(&self, rgb: Option<[u8; 3]>) -> bool {
        let (has_rgb, arr) = match rgb {
            Some(c) => (true, c),
            None => (false, [0u8; 3]),
        };
        unsafe { (self.api.tex_set_player_eye)(self.api.ctx, has_rgb, &raw const arr) }
    }

    pub fn tex_private_eye_texture(&self) -> u64 {
        unsafe { (self.api.tex_private_eye_texture)(self.api.ctx) }
    }

    /// Registers a custom BC7 texture patch callback for `name_hash` over UV band `[v_min, v_max]`.
    ///
    /// # Safety
    /// `patch` and `user_data` must remain valid for as long as the texture override may run.
    pub unsafe fn tex_register_custom_bc7(
        &self,
        name_hash: u64,
        v_min: f32,
        v_max: f32,
        patch: CustomBc7PatchFn,
        user_data: usize,
    ) {
        unsafe {
            (self.api.tex_register_custom_bc7)(
                self.api.ctx,
                name_hash,
                v_min,
                v_max,
                patch,
                user_data,
            )
        };
    }

    pub fn tex_bump_custom_bc7(&self, name_hash: u64) -> bool {
        unsafe { (self.api.tex_bump_custom_bc7)(self.api.ctx, name_hash) }
    }
}
