//! Input constants, gamepad state, and host input services for native mods.

/// Blocks keyboard input from reaching the title for one frame.
pub const BLOCK_KEYBOARD: u32 = 1 << 0;
/// Blocks D-Pad Up/Down/Left/Right, A, and B from reaching the title for one frame.
pub const BLOCK_PAD_NAV: u32 = 1 << 1;
/// Blocks all gamepad buttons, triggers, and sticks from reaching the title for one frame.
pub const BLOCK_ALL_PAD: u32 = 1 << 2;
/// Blocks mouse motion, buttons, and wheel from reaching the title for one frame.
pub const BLOCK_MOUSE: u32 = 1 << 3;

/// Modifier bitmask for [`crate::actions::KeyChord`] and `ModCallbacks::on_key`.
pub const MOD_CTRL: u8 = 1 << 0;
pub const MOD_SHIFT: u8 = 1 << 1;
pub const MOD_ALT: u8 = 1 << 2;

/// GameInput-compatible gamepad button bitmask flags.
pub const PAD_MENU: u32 = 1 << 0;
pub const PAD_VIEW: u32 = 1 << 1;
pub const PAD_A: u32 = 1 << 2;
pub const PAD_B: u32 = 1 << 3;
pub const PAD_X: u32 = 1 << 4;
pub const PAD_Y: u32 = 1 << 5;
pub const PAD_DPAD_UP: u32 = 1 << 6;
pub const PAD_DPAD_DOWN: u32 = 1 << 7;
pub const PAD_DPAD_LEFT: u32 = 1 << 8;
pub const PAD_DPAD_RIGHT: u32 = 1 << 9;
pub const PAD_LEFT_SHOULDER: u32 = 1 << 10;
pub const PAD_RIGHT_SHOULDER: u32 = 1 << 11;
pub const PAD_LEFT_THUMB: u32 = 1 << 12;
pub const PAD_RIGHT_THUMB: u32 = 1 << 13;
/// Navigation button subset blocked by [`BLOCK_PAD_NAV`].
pub const PAD_NAV_MASK: u32 =
    PAD_A | PAD_B | PAD_DPAD_UP | PAD_DPAD_DOWN | PAD_DPAD_LEFT | PAD_DPAD_RIGHT;
/// Mask of all standard digital gamepad buttons.
pub const PAD_ALL_BUTTONS: u32 = PAD_MENU
    | PAD_VIEW
    | PAD_A
    | PAD_B
    | PAD_X
    | PAD_Y
    | PAD_DPAD_UP
    | PAD_DPAD_DOWN
    | PAD_DPAD_LEFT
    | PAD_DPAD_RIGHT
    | PAD_LEFT_SHOULDER
    | PAD_RIGHT_SHOULDER
    | PAD_LEFT_THUMB
    | PAD_RIGHT_THUMB;

// Standard Windows virtual-key codes (winuser.h).
pub const VK_BACK: u8 = 0x08;
pub const VK_TAB: u8 = 0x09;
pub const VK_RETURN: u8 = 0x0D;
pub const VK_SHIFT: u8 = 0x10;
pub const VK_CONTROL: u8 = 0x11;
pub const VK_MENU: u8 = 0x12;
pub const VK_PAUSE: u8 = 0x13;
pub const VK_CAPITAL: u8 = 0x14;
pub const VK_ESCAPE: u8 = 0x1B;
pub const VK_SPACE: u8 = 0x20;
pub const VK_PRIOR: u8 = 0x21;
pub const VK_NEXT: u8 = 0x22;
pub const VK_END: u8 = 0x23;
pub const VK_HOME: u8 = 0x24;
pub const VK_LEFT: u8 = 0x25;
pub const VK_UP: u8 = 0x26;
pub const VK_RIGHT: u8 = 0x27;
pub const VK_DOWN: u8 = 0x28;
pub const VK_INSERT: u8 = 0x2D;
pub const VK_DELETE: u8 = 0x2E;

pub const VK_0: u8 = 0x30;
pub const VK_1: u8 = 0x31;
pub const VK_2: u8 = 0x32;
pub const VK_3: u8 = 0x33;
pub const VK_4: u8 = 0x34;
pub const VK_5: u8 = 0x35;
pub const VK_6: u8 = 0x36;
pub const VK_7: u8 = 0x37;
pub const VK_8: u8 = 0x38;
pub const VK_9: u8 = 0x39;

pub const VK_A: u8 = 0x41;
pub const VK_B: u8 = 0x42;
pub const VK_C: u8 = 0x43;
pub const VK_D: u8 = 0x44;
pub const VK_E: u8 = 0x45;
pub const VK_F: u8 = 0x46;
pub const VK_G: u8 = 0x47;
pub const VK_H: u8 = 0x48;
pub const VK_I: u8 = 0x49;
pub const VK_J: u8 = 0x4A;
pub const VK_K: u8 = 0x4B;
pub const VK_L: u8 = 0x4C;
pub const VK_M: u8 = 0x4D;
pub const VK_N: u8 = 0x4E;
pub const VK_O: u8 = 0x4F;
pub const VK_P: u8 = 0x50;
pub const VK_Q: u8 = 0x51;
pub const VK_R: u8 = 0x52;
pub const VK_S: u8 = 0x53;
pub const VK_T: u8 = 0x54;
pub const VK_U: u8 = 0x55;
pub const VK_V: u8 = 0x56;
pub const VK_W: u8 = 0x57;
pub const VK_X: u8 = 0x58;
pub const VK_Y: u8 = 0x59;
pub const VK_Z: u8 = 0x5A;

pub const VK_NUMPAD0: u8 = 0x60;
pub const VK_NUMPAD1: u8 = 0x61;
pub const VK_NUMPAD2: u8 = 0x62;
pub const VK_NUMPAD3: u8 = 0x63;
pub const VK_NUMPAD4: u8 = 0x64;
pub const VK_NUMPAD5: u8 = 0x65;
pub const VK_NUMPAD6: u8 = 0x66;
pub const VK_NUMPAD7: u8 = 0x67;
pub const VK_NUMPAD8: u8 = 0x68;
pub const VK_NUMPAD9: u8 = 0x69;
pub const VK_MULTIPLY: u8 = 0x6A;
pub const VK_ADD: u8 = 0x6B;
pub const VK_SUBTRACT: u8 = 0x6D;
pub const VK_DECIMAL: u8 = 0x6E;
pub const VK_DIVIDE: u8 = 0x6F;

pub const VK_F1: u8 = 0x70;
pub const VK_F2: u8 = 0x71;
pub const VK_F3: u8 = 0x72;
pub const VK_F4: u8 = 0x73;
pub const VK_F5: u8 = 0x74;
pub const VK_F6: u8 = 0x75;
pub const VK_F7: u8 = 0x76;
pub const VK_F8: u8 = 0x77;
pub const VK_F9: u8 = 0x78;
pub const VK_F10: u8 = 0x79;
pub const VK_F11: u8 = 0x7A;
pub const VK_F12: u8 = 0x7B;

pub const VK_LSHIFT: u8 = 0xA0;
pub const VK_RSHIFT: u8 = 0xA1;
pub const VK_LCONTROL: u8 = 0xA2;
pub const VK_RCONTROL: u8 = 0xA3;
pub const VK_LMENU: u8 = 0xA4;
pub const VK_RMENU: u8 = 0xA5;

pub const VK_OEM_1: u8 = 0xBA;
pub const VK_OEM_PLUS: u8 = 0xBB;
pub const VK_OEM_COMMA: u8 = 0xBC;
pub const VK_OEM_MINUS: u8 = 0xBD;
pub const VK_OEM_PERIOD: u8 = 0xBE;
pub const VK_OEM_2: u8 = 0xBF;
pub const VK_OEM_3: u8 = 0xC0;
pub const VK_OEM_4: u8 = 0xDB;
pub const VK_OEM_5: u8 = 0xDC;
pub const VK_OEM_6: u8 = 0xDD;
pub const VK_OEM_7: u8 = 0xDE;

pub const VK_GAMEPAD_A: u8 = 0xC3;
pub const VK_GAMEPAD_B: u8 = 0xC4;
pub const VK_GAMEPAD_X: u8 = 0xC5;
pub const VK_GAMEPAD_Y: u8 = 0xC6;
pub const VK_GAMEPAD_RIGHT_SHOULDER: u8 = 0xC7;
pub const VK_GAMEPAD_LEFT_SHOULDER: u8 = 0xC8;
pub const VK_GAMEPAD_LEFT_TRIGGER: u8 = 0xC9;
pub const VK_GAMEPAD_RIGHT_TRIGGER: u8 = 0xCA;
pub const VK_GAMEPAD_DPAD_UP: u8 = 0xCB;
pub const VK_GAMEPAD_DPAD_DOWN: u8 = 0xCC;
pub const VK_GAMEPAD_DPAD_LEFT: u8 = 0xCD;
pub const VK_GAMEPAD_DPAD_RIGHT: u8 = 0xCE;
pub const VK_GAMEPAD_MENU: u8 = 0xCF;
pub const VK_GAMEPAD_VIEW: u8 = 0xD0;
pub const VK_GAMEPAD_LEFT_THUMBSTICK_BUTTON: u8 = 0xD1;
pub const VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON: u8 = 0xD2;

/// Gamepad snapshot for one physical controller slot.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    /// Bitmask of [`PAD_*`] flags.
    pub buttons: u32,
    /// Left trigger in `0.0..=1.0`.
    pub left_trigger: f32,
    /// Right trigger in `0.0..=1.0`.
    pub right_trigger: f32,
    /// Left stick X in `-1.0..=1.0`.
    pub left_x: f32,
    /// Left stick Y in `-1.0..=1.0`.
    pub left_y: f32,
    /// Right stick X in `-1.0..=1.0`.
    pub right_x: f32,
    /// Right stick Y in `-1.0..=1.0`.
    pub right_y: f32,
}

/// Controller vendor glyph family for button prompts.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadVendor {
    #[default]
    Generic = 0,
    Xbox = 1,
    PlayStation = 2,
    Switch = 3,
}

impl PadVendor {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Xbox,
            2 => Self::PlayStation,
            3 => Self::Switch,
            _ => Self::Generic,
        }
    }
}

/// Raw C-ABI table for host input queries, focus arbitration, and title input blocking.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputApi {
    pub ctx: usize,
    /// Acquires (`true`) or releases (`false`) exclusive input focus for a mod UI.
    pub focus: extern "C" fn(ctx: usize, active: bool) -> bool,
    /// Blocks title inputs selected by `mask` ([`BLOCK_KEYBOARD`], etc.) for one frame.
    pub block_title: extern "C" fn(ctx: usize, mask: u32),
    /// Returns whether the given Windows virtual key is currently held.
    pub is_key_down: extern "C" fn(vk: u8) -> bool,
    /// Writes the latest gamepad snapshot for `slot` into `out`; returns `false` if disconnected.
    pub pad_state: unsafe extern "C" fn(slot: u32, out: *mut Pad) -> bool,
    /// Returns the [`PadVendor`] discriminant (`u8`) for `slot`.
    pub pad_vendor: extern "C" fn(slot: u32) -> u8,
    /// Writes the window-relative cursor position in output pixels; returns `false` if unavailable.
    pub pointer_pos: unsafe extern "C" fn(out_x: *mut f32, out_y: *mut f32) -> bool,
    /// Requests the OS cursor to be shown (`true`) or restored (`false`) for this mod.
    pub set_cursor_visible: extern "C" fn(ctx: usize, visible: bool),
    /// Returns whether the title window currently has OS focus.
    pub window_focused: extern "C" fn() -> bool,
}

/// Mouse buttons held, in `on_mouse`'s bit order.
pub const MOUSE_LEFT: u32 = 1 << 0;
pub const MOUSE_RIGHT: u32 = 1 << 1;
pub const MOUSE_MIDDLE: u32 = 1 << 2;
pub const MOUSE_X1: u32 = 1 << 3;
pub const MOUSE_X2: u32 = 1 << 4;

/// Guide, PS or Home: a pad button the title never sees.
pub const PAD_EXTRA_GUIDE: u32 = 1 << 0;
/// The touchpad's click.
pub const PAD_EXTRA_TOUCHPAD: u32 = 1 << 1;
/// The pad's own Back, View, Create or Share button, before PengVIn makes the touchpad View.
pub const PAD_EXTRA_CREATE: u32 = 1 << 2;

pub const POINTER_IN_WINDOW: u32 = 1 << 0;
pub const POINTER_IN_PICTURE: u32 = 1 << 1;

/// Where the pointer is over the whole window; laid out as `pengvin_pointer_view_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerView {
    /// Set by the caller: `size_of::<PointerView>()`.
    pub size: u32,
    /// `POINTER_IN_*`.
    pub flags: u32,
    /// The pointer in the window as a fraction of its width and height, not clamped.
    pub x: f32,
    pub y: f32,
    /// The title's picture in the window: left, top, right, bottom, as fractions.
    pub picture: [f32; 4],
}

impl PointerView {
    /// The `size` of a v1.6 answer: the smallest a host accepts.
    pub const SIZE_V1_6: u32 = 32;
}

/// Raw C-ABI v1.6 table for more input: mouse buttons, pad extras, the pointer over the whole
/// window, and rumble.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct InputMoreApi {
    pub ctx: usize,
    /// `MOUSE_*` held now; 0 while the window is unfocused or the mouse is off.
    pub mouse_buttons: unsafe extern "C" fn(ctx: usize) -> u32,
    /// `PAD_EXTRA_*` held on `slot`; 0 without a pad.
    pub pad_extras: unsafe extern "C" fn(ctx: usize, slot: u32) -> u32,
    /// `false` exactly when `pointer_pos` is, or when `out.size` is below 32.
    pub pointer_view: unsafe extern "C" fn(ctx: usize, out: *mut PointerView) -> bool,
    /// Shakes `slot` for `duration_ms` (at most 10 s; 0 stops this mod's shaking).
    pub rumble: unsafe extern "C" fn(ctx: usize, slot: u32, low: u16, high: u16, duration_ms: u32) -> bool,
}

impl InputMoreApi {
    /// A table whose calls all answer nothing; hosts fill the real one.
    pub fn unsupported(ctx: usize) -> Self {
        unsafe extern "C" fn mouse_buttons(_: usize) -> u32 {
            0
        }
        unsafe extern "C" fn pad_extras(_: usize, _: u32) -> u32 {
            0
        }
        unsafe extern "C" fn pointer_view(_: usize, _: *mut PointerView) -> bool {
            false
        }
        unsafe extern "C" fn rumble(_: usize, _: u32, _: u16, _: u16, _: u32) -> bool {
            false
        }
        Self { ctx, mouse_buttons, pad_extras, pointer_view, rumble }
    }
}

/// Safe Rust wrapper around [`InputApi`].
#[derive(Clone, Copy)]
pub struct Input {
    api: InputApi,
}

impl Input {
    pub const fn new(api: InputApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &InputApi {
        &self.api
    }

    pub fn focus(&self, active: bool) -> bool {
        (self.api.focus)(self.api.ctx, active)
    }

    pub fn block_title(&self, mask: u32) {
        (self.api.block_title)(self.api.ctx, mask);
    }

    pub fn is_key_down(&self, vk: u8) -> bool {
        (self.api.is_key_down)(vk)
    }

    pub fn pad_state(&self, slot: u32) -> Option<Pad> {
        let mut pad = Pad::default();
        // SAFETY: `pad` is a live writable `Pad` for the synchronous host call.
        unsafe { (self.api.pad_state)(slot, &raw mut pad) }.then_some(pad)
    }

    pub fn pad_vendor(&self, slot: u32) -> PadVendor {
        PadVendor::from_u8((self.api.pad_vendor)(slot))
    }

    pub fn pointer_pos(&self) -> Option<(f32, f32)> {
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        // SAFETY: `x` and `y` are live writable `f32` outputs for the synchronous host call.
        unsafe { (self.api.pointer_pos)(&raw mut x, &raw mut y) }.then_some((x, y))
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        (self.api.set_cursor_visible)(self.api.ctx, visible);
    }

    pub fn window_focused(&self) -> bool {
        (self.api.window_focused)()
    }
}
