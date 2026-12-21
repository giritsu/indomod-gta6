//! Host-managed typed settings persisted per mod and exposed in the Mod Menu.

use crate::Utf8;

/// Opaque setting handle returned by [`ConfigApi`] registration functions. `0` indicates failure.
pub type ConfigId = u32;

/// Change callback invoked on the script tick thread when a boolean setting changes.
pub type ConfigBoolFn = unsafe extern "C" fn(user: usize, id: ConfigId, value: bool);
/// Change callback invoked on the script tick thread when an integer setting changes.
pub type ConfigIntFn = unsafe extern "C" fn(user: usize, id: ConfigId, value: i64);
/// Change callback invoked on the script tick thread when a floating-point setting changes.
pub type ConfigFloatFn = unsafe extern "C" fn(user: usize, id: ConfigId, value: f64);
/// Change callback invoked on the script tick thread when a choice setting changes.
pub type ConfigChoiceFn = unsafe extern "C" fn(user: usize, id: ConfigId, index: u32);
/// Activation callback invoked on the script tick thread when a button setting is pressed.
pub type ConfigButtonFn = unsafe extern "C" fn(user: usize, id: ConfigId);

/// Raw C-ABI table for typed mod settings. Registration is valid during `pengvin_mod_entry` only;
/// getters and setters remain valid throughout the session.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ConfigApi {
    pub ctx: usize,
    pub register_bool: unsafe extern "C" fn(
        ctx: usize,
        key: Utf8,
        label: Utf8,
        description: Utf8,
        default_val: bool,
        on_change: Option<ConfigBoolFn>,
        user: usize,
    ) -> ConfigId,
    pub register_int: unsafe extern "C" fn(
        ctx: usize,
        key: Utf8,
        label: Utf8,
        description: Utf8,
        default_val: i64,
        min: i64,
        max: i64,
        step: i64,
        on_change: Option<ConfigIntFn>,
        user: usize,
    ) -> ConfigId,
    pub register_float: unsafe extern "C" fn(
        ctx: usize,
        key: Utf8,
        label: Utf8,
        description: Utf8,
        default_val: f64,
        min: f64,
        max: f64,
        step: f64,
        on_change: Option<ConfigFloatFn>,
        user: usize,
    ) -> ConfigId,
    pub register_choice: unsafe extern "C" fn(
        ctx: usize,
        key: Utf8,
        label: Utf8,
        description: Utf8,
        options: *const Utf8,
        option_count: usize,
        default_index: u32,
        on_change: Option<ConfigChoiceFn>,
        user: usize,
    ) -> ConfigId,
    pub register_button: unsafe extern "C" fn(
        ctx: usize,
        key: Utf8,
        label: Utf8,
        description: Utf8,
        on_press: Option<ConfigButtonFn>,
        user: usize,
    ) -> ConfigId,
    pub get_bool: extern "C" fn(ctx: usize, id: ConfigId) -> bool,
    pub set_bool: extern "C" fn(ctx: usize, id: ConfigId, value: bool) -> bool,
    pub get_int: extern "C" fn(ctx: usize, id: ConfigId) -> i64,
    pub set_int: extern "C" fn(ctx: usize, id: ConfigId, value: i64) -> bool,
    pub get_float: extern "C" fn(ctx: usize, id: ConfigId) -> f64,
    pub set_float: extern "C" fn(ctx: usize, id: ConfigId, value: f64) -> bool,
    pub get_choice: extern "C" fn(ctx: usize, id: ConfigId) -> u32,
    pub set_choice: extern "C" fn(ctx: usize, id: ConfigId, index: u32) -> bool,
}

/// Safe Rust wrapper around [`ConfigApi`].
#[derive(Clone, Copy)]
pub struct Config {
    api: ConfigApi,
}

impl Config {
    pub const fn new(api: ConfigApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &ConfigApi {
        &self.api
    }

    pub fn register_bool(
        &self,
        key: &str,
        label: &str,
        description: &str,
        default_val: bool,
        on_change: Option<ConfigBoolFn>,
        user: usize,
    ) -> Option<ConfigId> {
        // SAFETY: strings are borrowed only for the synchronous registration call.
        let id = unsafe {
            (self.api.register_bool)(
                self.api.ctx,
                Utf8::new(key),
                Utf8::new(label),
                Utf8::new(description),
                default_val,
                on_change,
                user,
            )
        };
        (id != 0).then_some(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_int(
        &self,
        key: &str,
        label: &str,
        description: &str,
        default_val: i64,
        min: i64,
        max: i64,
        step: i64,
        on_change: Option<ConfigIntFn>,
        user: usize,
    ) -> Option<ConfigId> {
        // SAFETY: strings are borrowed only for the synchronous registration call.
        let id = unsafe {
            (self.api.register_int)(
                self.api.ctx,
                Utf8::new(key),
                Utf8::new(label),
                Utf8::new(description),
                default_val,
                min,
                max,
                step,
                on_change,
                user,
            )
        };
        (id != 0).then_some(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_float(
        &self,
        key: &str,
        label: &str,
        description: &str,
        default_val: f64,
        min: f64,
        max: f64,
        step: f64,
        on_change: Option<ConfigFloatFn>,
        user: usize,
    ) -> Option<ConfigId> {
        // SAFETY: strings are borrowed only for the synchronous registration call.
        let id = unsafe {
            (self.api.register_float)(
                self.api.ctx,
                Utf8::new(key),
                Utf8::new(label),
                Utf8::new(description),
                default_val,
                min,
                max,
                step,
                on_change,
                user,
            )
        };
        (id != 0).then_some(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_choice(
        &self,
        key: &str,
        label: &str,
        description: &str,
        options: &[&str],
        default_index: u32,
        on_change: Option<ConfigChoiceFn>,
        user: usize,
    ) -> Option<ConfigId> {
        let views: Vec<Utf8> = options.iter().map(|opt| Utf8::new(opt)).collect();
        // SAFETY: `views` and all referenced strings remain live for the synchronous call.
        let id = unsafe {
            (self.api.register_choice)(
                self.api.ctx,
                Utf8::new(key),
                Utf8::new(label),
                Utf8::new(description),
                views.as_ptr(),
                views.len(),
                default_index,
                on_change,
                user,
            )
        };
        (id != 0).then_some(id)
    }

    pub fn register_button(
        &self,
        key: &str,
        label: &str,
        description: &str,
        on_press: ConfigButtonFn,
        user: usize,
    ) -> Option<ConfigId> {
        // SAFETY: strings are borrowed only for the synchronous registration call.
        let id = unsafe {
            (self.api.register_button)(
                self.api.ctx,
                Utf8::new(key),
                Utf8::new(label),
                Utf8::new(description),
                Some(on_press),
                user,
            )
        };
        (id != 0).then_some(id)
    }

    pub fn get_bool(&self, id: ConfigId) -> bool {
        (self.api.get_bool)(self.api.ctx, id)
    }

    pub fn set_bool(&self, id: ConfigId, value: bool) -> bool {
        (self.api.set_bool)(self.api.ctx, id, value)
    }

    pub fn get_int(&self, id: ConfigId) -> i64 {
        (self.api.get_int)(self.api.ctx, id)
    }

    pub fn set_int(&self, id: ConfigId, value: i64) -> bool {
        (self.api.set_int)(self.api.ctx, id, value)
    }

    pub fn get_float(&self, id: ConfigId) -> f64 {
        (self.api.get_float)(self.api.ctx, id)
    }

    pub fn set_float(&self, id: ConfigId, value: f64) -> bool {
        (self.api.set_float)(self.api.ctx, id, value)
    }

    pub fn get_choice(&self, id: ConfigId) -> u32 {
        (self.api.get_choice)(self.api.ctx, id)
    }

    pub fn set_choice(&self, id: ConfigId, index: u32) -> bool {
        (self.api.set_choice)(self.api.ctx, id, index)
    }
}
