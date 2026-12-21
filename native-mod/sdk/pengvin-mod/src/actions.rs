//! Host-managed hotkey actions and chords for native mods.

use crate::Utf8;
use crate::input::{MOD_ALT, MOD_CTRL, MOD_SHIFT};

const MOD_MASK: u8 = MOD_CTRL | MOD_SHIFT | MOD_ALT;

/// Opaque action handle returned by [`ActionsApi::register`]. `0` indicates failure.
pub type ActionId = u32;

/// Action callback invoked on the script tick thread when its bound chord fires.
pub type ActionFn = unsafe extern "C" fn(user: usize, id: ActionId);

/// Keyboard hotkey chord (`vk == 0` means unbound).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Windows virtual-key code (`VK_*`), or `0` when unbound.
    pub vk: u8,
    /// Modifier bitmask (`MOD_CTRL | MOD_SHIFT | MOD_ALT`).
    pub modifiers: u8,
}

impl KeyChord {
    pub const UNBOUND: Self = Self {
        vk: 0,
        modifiers: 0,
    };

    /// Creates a normalized chord. If `vk == 0`, returns [`Self::UNBOUND`]; otherwise masks
    /// `modifiers` to valid modifier bits.
    pub const fn new(vk: u8, modifiers: u8) -> Self {
        if vk == 0 {
            Self::UNBOUND
        } else {
            Self {
                vk,
                modifiers: modifiers & MOD_MASK,
            }
        }
    }

    /// Creates a chord with a single key and no modifiers.
    pub const fn key(vk: u8) -> Self {
        Self::new(vk, 0)
    }

    pub const fn is_bound(self) -> bool {
        self.vk != 0
    }

    pub const fn normalized(self) -> Self {
        Self::new(self.vk, self.modifiers)
    }
}

/// Gamepad button chord (`buttons == 0` means unbound).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PadChord {
    /// Bitmask of `PAD_*` buttons that must be held together.
    pub buttons: u32,
}

impl PadChord {
    pub const UNBOUND: Self = Self { buttons: 0 };

    pub const fn new(buttons: u32) -> Self {
        Self { buttons }
    }

    pub const fn is_bound(self) -> bool {
        self.buttons != 0
    }
}

/// C-ABI descriptor passed to [`ActionsApi::register`] during `pengvin_mod_entry`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActionDesc {
    /// `size_of::<ActionDesc>() as u32`.
    pub size: u32,
    /// Stable mod-local identifier used for persisting hotkey overrides.
    pub id: Utf8,
    /// Short human-readable label displayed in the Hotkeys tab.
    pub label: Utf8,
    /// Optional one-sentence description shown in the Hotkeys tab.
    pub description: Utf8,
    /// Default keyboard binding.
    pub default_key: KeyChord,
    /// When `true`, the host consumes the triggering key or pad buttons from the title until release.
    pub consume: bool,
    /// Default gamepad binding.
    pub default_pad: PadChord,
    /// Callback invoked on the script tick thread when the action fires.
    pub callback: Option<ActionFn>,
    /// Opaque mod-owned pointer passed back to `callback`.
    pub user: usize,
}

impl Default for ActionDesc {
    fn default() -> Self {
        Self {
            size: size_of::<Self>() as u32,
            id: Utf8::empty(),
            label: Utf8::empty(),
            description: Utf8::empty(),
            default_key: KeyChord::UNBOUND,
            consume: true,
            default_pad: PadChord::UNBOUND,
            callback: None,
            user: 0,
        }
    }
}

/// Raw C-ABI table for registering named hotkey actions during mod initialization.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActionsApi {
    pub ctx: usize,
    /// Registers an action during `pengvin_mod_entry`. Returns `0` after init or on invalid/duplicate id.
    pub register: unsafe extern "C" fn(ctx: usize, desc: *const ActionDesc) -> ActionId,
}

/// Raw C-ABI v1.1 extension table for querying live action state and formatted bindings.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ActionsExtApi {
    pub ctx: usize,
    /// Returns whether the bound keyboard or gamepad chord for `id` is currently held down.
    pub is_down: unsafe extern "C" fn(ctx: usize, id: ActionId) -> bool,
    /// Reads the current keyboard and/or gamepad chord bound to `id`. Either out pointer may be null.
    pub get_binding: unsafe extern "C" fn(
        ctx: usize,
        id: ActionId,
        out_key: *mut KeyChord,
        out_pad: *mut PadChord,
    ) -> bool,
    /// Formats the current human-readable binding for `id` into `buf[..cap]` (UTF-8, no NUL).
    /// Returns the full byte length (0 if `id` is unknown); writes `min(full_len, cap)` bytes.
    pub format_binding:
        unsafe extern "C" fn(ctx: usize, id: ActionId, buf: *mut u8, cap: usize) -> usize,
}

/// Safe Rust wrapper around [`ActionsExtApi`].
#[derive(Clone, Copy)]
pub struct ActionsExt {
    api: ActionsExtApi,
}

impl ActionsExt {
    pub const fn new(api: ActionsExtApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &ActionsExtApi {
        &self.api
    }

    pub fn is_down(&self, id: ActionId) -> bool {
        unsafe { (self.api.is_down)(self.api.ctx, id) }
    }

    pub fn get_binding(&self, id: ActionId) -> Option<(KeyChord, PadChord)> {
        let mut key = KeyChord::UNBOUND;
        let mut pad = PadChord::UNBOUND;
        let ok = unsafe {
            (self.api.get_binding)(self.api.ctx, id, &raw mut key, &raw mut pad)
        };
        ok.then_some((key, pad))
    }

    pub fn format_binding(&self, id: ActionId) -> Option<String> {
        let mut stack = [0u8; 128];
        let full = unsafe {
            (self.api.format_binding)(self.api.ctx, id, stack.as_mut_ptr(), stack.len())
        };
        if full == 0 {
            return None;
        }
        if full <= stack.len() {
            return std::str::from_utf8(&stack[..full]).ok().map(str::to_owned);
        }
        let mut heap = vec![0u8; full];
        let written = unsafe {
            (self.api.format_binding)(self.api.ctx, id, heap.as_mut_ptr(), heap.len())
        };
        let len = written.min(heap.len());
        heap.truncate(len);
        String::from_utf8(heap).ok()
    }
}

/// Safe Rust wrapper around [`ActionsApi`].
#[derive(Clone, Copy)]
pub struct Actions {
    api: ActionsApi,
}

impl Actions {
    pub const fn new(api: ActionsApi) -> Self {
        Self { api }
    }

    pub const fn raw(&self) -> &ActionsApi {
        &self.api
    }

    /// Starts building a named action with `consume = true` by default.
    pub fn action<'a>(&self, id: &'a str, label: &'a str) -> ActionBuilder<'a> {
        ActionBuilder {
            actions: *self,
            id,
            label,
            description: "",
            default_key: KeyChord::UNBOUND,
            default_pad: PadChord::UNBOUND,
            consume: true,
        }
    }

    /// Registers a pre-built raw [`ActionDesc`].
    ///
    /// # Safety
    /// All [`Utf8`] pointers inside `desc` must remain readable for the duration of this call.
    pub unsafe fn register_raw(&self, desc: &ActionDesc) -> Option<ActionId> {
        let id = unsafe { (self.api.register)(self.api.ctx, desc) };
        (id != 0).then_some(id)
    }
}

/// Ergonomic lifetime-checked builder for registering an action through [`Actions`].
pub struct ActionBuilder<'a> {
    actions: Actions,
    id: &'a str,
    label: &'a str,
    description: &'a str,
    default_key: KeyChord,
    default_pad: PadChord,
    consume: bool,
}

impl<'a> ActionBuilder<'a> {
    pub fn description(mut self, description: &'a str) -> Self {
        self.description = description;
        self
    }

    pub fn default_key(mut self, chord: KeyChord) -> Self {
        self.default_key = chord.normalized();
        self
    }

    pub fn default_pad(mut self, chord: PadChord) -> Self {
        self.default_pad = chord;
        self
    }

    pub fn consume(mut self, consume: bool) -> Self {
        self.consume = consume;
        self
    }

    /// Completes registration with the script-thread callback and opaque `user` pointer.
    pub fn on_trigger(self, callback: ActionFn, user: usize) -> Option<ActionId> {
        let desc = ActionDesc {
            size: size_of::<ActionDesc>() as u32,
            id: Utf8::new(self.id),
            label: Utf8::new(self.label),
            description: Utf8::new(self.description),
            default_key: self.default_key,
            consume: self.consume,
            default_pad: self.default_pad,
            callback: Some(callback),
            user,
        };
        // SAFETY: `desc` borrows `self.id`, `self.label`, and `self.description` synchronously.
        unsafe { self.actions.register_raw(&desc) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{PAD_LEFT_SHOULDER, PAD_Y, VK_F8};

    #[test]
    fn key_and_pad_chords_normalize_unbound_and_modifier_bits() {
        let cases = [
            ("unbound_zero", KeyChord::new(0, 0), KeyChord::UNBOUND, false),
            (
                "unbound_strips_mods",
                KeyChord::new(0, MOD_CTRL | MOD_SHIFT | 0xF0),
                KeyChord::UNBOUND,
                false,
            ),
            (
                "single_key",
                KeyChord::key(VK_F8),
                KeyChord {
                    vk: VK_F8,
                    modifiers: 0,
                },
                true,
            ),
            (
                "masks_unknown_modifier_bits",
                KeyChord::new(VK_F8, MOD_CTRL | MOD_ALT | 0x80),
                KeyChord {
                    vk: VK_F8,
                    modifiers: MOD_CTRL | MOD_ALT,
                },
                true,
            ),
        ];
        for (name, got, want, bound) in cases {
            assert_eq!(got, want, "case {name}");
            assert_eq!(got.is_bound(), bound, "case {name} bound");
        }

        assert!(!PadChord::UNBOUND.is_bound());
        let combo = PadChord::new(PAD_LEFT_SHOULDER | PAD_Y);
        assert!(combo.is_bound());
        assert_eq!(combo.buttons, PAD_LEFT_SHOULDER | PAD_Y);
    }
}
