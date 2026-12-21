//! Host audio services: 8-slot clips, streaming PCM, 3D spatial voices, and APU PCM taps.

use crate::Utf8;

/// Callback invoked on decoded title APU PCM buffers (`samples` is interleaved f32, editable in place).
pub type PcmTapFn =
    unsafe extern "C" fn(user: usize, rate: u32, channels: u16, samples: *mut f32, sample_count: usize);

/// Raw C-ABI table for mod audio playback and APU taps.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioApi {
    pub ctx: usize,
    // 8-slot clip channels (slot 0..8)
    pub clip_play_file: unsafe extern "C" fn(ctx: usize, slot: u32, path: Utf8, gain: f32) -> bool,
    pub clip_play_pcm: unsafe extern "C" fn(
        ctx: usize,
        slot: u32,
        rate: u32,
        channels: u16,
        samples: *const f32,
        sample_count: usize,
        gain: f32,
    ) -> bool,
    pub clip_set_volume: unsafe extern "C" fn(ctx: usize, slot: u32, gain: f32),
    pub clip_stop: unsafe extern "C" fn(ctx: usize, slot: u32),
    pub clip_is_playing: unsafe extern "C" fn(ctx: usize, slot: u32) -> bool,

    // Multi-voice streaming PCM
    pub stream_open: unsafe extern "C" fn(ctx: usize, rate: u32, channels: u16, gain: f32) -> u32,
    pub stream_write:
        unsafe extern "C" fn(ctx: usize, handle: u32, samples: *const f32, sample_count: usize) -> usize,
    pub stream_queued: unsafe extern "C" fn(ctx: usize, handle: u32) -> usize,
    pub stream_set_volume: unsafe extern "C" fn(ctx: usize, handle: u32, gain: f32),
    pub stream_set_paused: unsafe extern "C" fn(ctx: usize, handle: u32, paused: bool) -> bool,
    pub stream_flush: unsafe extern "C" fn(ctx: usize, handle: u32) -> bool,
    pub stream_close: unsafe extern "C" fn(ctx: usize, handle: u32),

    // 3D spatial audio mixer
    pub spatial_set_listener: unsafe extern "C" fn(ctx: usize, x: f32, y: f32, z: f32, yaw_rad: f32),
    pub spatial_play_at: unsafe extern "C" fn(
        ctx: usize,
        samples: *const f32,
        sample_count: usize,
        rate: u32,
        channels: u16,
        x: f32,
        y: f32,
        z: f32,
        near: f32,
        far: f32,
        volume: f32,
    ) -> u32,
    pub spatial_move_voice: unsafe extern "C" fn(ctx: usize, voice: u32, x: f32, y: f32, z: f32) -> bool,
    pub spatial_set_volume: unsafe extern "C" fn(ctx: usize, voice: u32, volume: f32) -> bool,
    pub spatial_set_filter: unsafe extern "C" fn(ctx: usize, voice: u32, cutoff_hz: f32) -> bool,
    pub spatial_stop_voice: unsafe extern "C" fn(ctx: usize, voice: u32) -> bool,
    pub spatial_is_playing: unsafe extern "C" fn(ctx: usize, voice: u32) -> bool,

    // APU PCM tap registry
    pub register_apu_tap: unsafe extern "C" fn(ctx: usize, callback: PcmTapFn, user: usize) -> u64,
    pub unregister_apu_tap: unsafe extern "C" fn(ctx: usize, handle: u64) -> bool,
}

/// Safe Rust wrapper around [`AudioApi`].
#[derive(Clone, Copy)]
pub struct Audio {
    api: AudioApi,
}

impl Audio {
    pub const fn new(api: AudioApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &AudioApi {
        &self.api
    }

    pub fn play_file(&self, slot: u32, path: &str, gain: f32) -> bool {
        // SAFETY: `path` is borrowed only for the synchronous call.
        unsafe { (self.api.clip_play_file)(self.api.ctx, slot, Utf8::new(path), gain) }
    }

    pub fn play_pcm(
        &self,
        slot: u32,
        rate: u32,
        channels: u16,
        samples: &[f32],
        gain: f32,
    ) -> bool {
        // SAFETY: `samples` is borrowed only for the synchronous call.
        unsafe {
            (self.api.clip_play_pcm)(
                self.api.ctx,
                slot,
                rate,
                channels,
                samples.as_ptr(),
                samples.len(),
                gain,
            )
        }
    }

    pub fn set_clip_volume(&self, slot: u32, gain: f32) {
        unsafe { (self.api.clip_set_volume)(self.api.ctx, slot, gain) };
    }

    pub fn stop_clip(&self, slot: u32) {
        unsafe { (self.api.clip_stop)(self.api.ctx, slot) };
    }

    pub fn is_clip_playing(&self, slot: u32) -> bool {
        unsafe { (self.api.clip_is_playing)(self.api.ctx, slot) }
    }

    pub fn stream_open(&self, rate: u32, channels: u16, gain: f32) -> Option<u32> {
        let handle = unsafe { (self.api.stream_open)(self.api.ctx, rate, channels, gain) };
        (handle != 0).then_some(handle)
    }

    pub fn stream_write(&self, handle: u32, samples: &[f32]) -> usize {
        unsafe { (self.api.stream_write)(self.api.ctx, handle, samples.as_ptr(), samples.len()) }
    }

    pub fn stream_queued(&self, handle: u32) -> usize {
        unsafe { (self.api.stream_queued)(self.api.ctx, handle) }
    }

    pub fn stream_set_volume(&self, handle: u32, gain: f32) {
        unsafe { (self.api.stream_set_volume)(self.api.ctx, handle, gain) };
    }

    pub fn stream_set_paused(&self, handle: u32, paused: bool) -> bool {
        unsafe { (self.api.stream_set_paused)(self.api.ctx, handle, paused) }
    }

    pub fn stream_flush(&self, handle: u32) -> bool {
        unsafe { (self.api.stream_flush)(self.api.ctx, handle) }
    }

    pub fn stream_close(&self, handle: u32) {
        unsafe { (self.api.stream_close)(self.api.ctx, handle) };
    }

    pub fn spatial_set_listener(&self, x: f32, y: f32, z: f32, yaw_rad: f32) {
        unsafe { (self.api.spatial_set_listener)(self.api.ctx, x, y, z, yaw_rad) };
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spatial_play_at(
        &self,
        samples: &[f32],
        rate: u32,
        channels: u16,
        x: f32,
        y: f32,
        z: f32,
        near: f32,
        far: f32,
        volume: f32,
    ) -> Option<u32> {
        let id = unsafe {
            (self.api.spatial_play_at)(
                self.api.ctx,
                samples.as_ptr(),
                samples.len(),
                rate,
                channels,
                x,
                y,
                z,
                near,
                far,
                volume,
            )
        };
        (id != 0).then_some(id)
    }

    pub fn spatial_move_voice(&self, voice: u32, x: f32, y: f32, z: f32) -> bool {
        unsafe { (self.api.spatial_move_voice)(self.api.ctx, voice, x, y, z) }
    }

    pub fn spatial_set_volume(&self, voice: u32, volume: f32) -> bool {
        unsafe { (self.api.spatial_set_volume)(self.api.ctx, voice, volume) }
    }

    pub fn spatial_set_filter(&self, voice: u32, cutoff_hz: f32) -> bool {
        unsafe { (self.api.spatial_set_filter)(self.api.ctx, voice, cutoff_hz) }
    }

    pub fn spatial_stop_voice(&self, voice: u32) -> bool {
        unsafe { (self.api.spatial_stop_voice)(self.api.ctx, voice) }
    }

    pub fn spatial_is_playing(&self, voice: u32) -> bool {
        unsafe { (self.api.spatial_is_playing)(self.api.ctx, voice) }
    }

    pub fn register_apu_tap(&self, callback: PcmTapFn, user: usize) -> Option<u64> {
        let handle = unsafe { (self.api.register_apu_tap)(self.api.ctx, callback, user) };
        (handle != 0).then_some(handle)
    }

    pub fn unregister_apu_tap(&self, handle: u64) -> bool {
        unsafe { (self.api.unregister_apu_tap)(self.api.ctx, handle) }
    }
}
