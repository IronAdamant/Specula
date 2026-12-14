//! Typed Steam Input handles, decoded action data, bindings, and pure translation helpers
//! into [`specula_platform::GamepadState`] and [`specula_input::ActionState`].

use specula_input::{ActionKind, ActionState};
use specula_platform::{DeadZones, GamepadButton, GamepadState, RawGamepad};

use crate::ffi::{RawAnalogActionData, RawDigitalActionData};

/// Zero dead zones for callers that let Steam Input handle dead zones natively.
pub const ZERO_DEAD_ZONES: DeadZones = DeadZones {
    left_stick: 0.0,
    right_stick: 0.0,
    trigger: 0.0,
};

/// Opaque Steam Input controller handle (`InputHandle_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ControllerHandle(pub u64);

/// Opaque Steam Input action-set handle (`InputActionSetHandle_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ActionSetHandle(pub u64);

/// Opaque Steam Input digital-action handle (`InputDigitalActionHandle_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DigitalActionHandle(pub u64);

/// Opaque Steam Input analog-action handle (`InputAnalogActionHandle_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AnalogActionHandle(pub u64);

/// Decoded Valve `EInputSourceMode` for an analog action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputSourceMode {
    #[default]
    None,
    Dpad,
    Buttons,
    FourButtons,
    AbsoluteMouse,
    RelativeMouse,
    JoystickMove,
    JoystickMouse,
    JoystickCamera,
    ScrollWheel,
    Trigger,
    TouchMenu,
    MouseJoystick,
    MouseRegion,
    RadialMenu,
    SingleButton,
    Switches,
    Unknown(i32),
}

impl InputSourceMode {
    pub fn from_raw(mode: i32) -> Self {
        match mode {
            0 => Self::None,
            1 => Self::Dpad,
            2 => Self::Buttons,
            3 => Self::FourButtons,
            4 => Self::AbsoluteMouse,
            5 => Self::RelativeMouse,
            6 => Self::JoystickMove,
            7 => Self::JoystickMouse,
            8 => Self::JoystickCamera,
            9 => Self::ScrollWheel,
            10 => Self::Trigger,
            11 => Self::TouchMenu,
            12 => Self::MouseJoystick,
            13 => Self::MouseRegion,
            14 => Self::RadialMenu,
            15 => Self::SingleButton,
            16 => Self::Switches,
            other => Self::Unknown(other),
        }
    }
}

/// Decoded digital action reading from `ISteamInput::GetDigitalActionData`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SteamDigitalData {
    pub state: bool,
    pub active: bool,
}

impl From<RawDigitalActionData> for SteamDigitalData {
    fn from(raw: RawDigitalActionData) -> Self {
        Self { state: raw.state != 0, active: raw.active != 0 }
    }
}

/// Decoded analog action reading from `ISteamInput::GetAnalogActionData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SteamAnalogData {
    pub mode: InputSourceMode,
    pub x: f32,
    pub y: f32,
    pub active: bool,
}

impl From<RawAnalogActionData> for SteamAnalogData {
    fn from(raw: RawAnalogActionData) -> Self {
        Self {
            mode: InputSourceMode::from_raw(raw.mode),
            x: if raw.x.is_finite() { raw.x } else { 0.0 },
            y: if raw.y.is_finite() { raw.y } else { 0.0 },
            active: raw.active != 0,
        }
    }
}

/// Which gamepad backend supplied the current frame's [`GamepadState`] array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSource {
    /// Active Steam Input controllers supplied the pad states.
    SteamInput,
    /// Steam Input was absent, inactive, or had no connected pads; yielded cleanly to XInput.
    XInputFallback,
}

/// Maps Steam Input action-manifest names onto [`GamepadState`] buttons, sticks, and triggers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamGamepadBindings {
    pub action_set: String,
    pub buttons: Vec<(String, GamepadButton)>,
    pub left_stick: Option<String>,
    pub right_stick: Option<String>,
    pub left_trigger: Option<String>,
    pub right_trigger: Option<String>,
}

impl SteamGamepadBindings {
    /// Canonical bindings matching Specula's device-neutral [`GamepadButton::name`] labels.
    pub fn standard() -> Self {
        Self {
            action_set: "Gameplay".into(),
            buttons: GamepadButton::ALL.iter().map(|&b| (b.name().to_owned(), b)).collect(),
            left_stick: Some("LeftStick".into()),
            right_stick: Some("RightStick".into()),
            left_trigger: Some("LeftTrigger".into()),
            right_trigger: Some("RightTrigger".into()),
        }
    }

    pub fn with_action_set(mut self, name: impl Into<String>) -> Self {
        self.action_set = name.into();
        self
    }

    pub fn with_left_stick(mut self, name: impl Into<String>) -> Self {
        self.left_stick = Some(name.into());
        self
    }

    pub fn with_right_stick(mut self, name: impl Into<String>) -> Self {
        self.right_stick = Some(name.into());
        self
    }
}

impl Default for SteamGamepadBindings {
    fn default() -> Self {
        Self::standard()
    }
}

/// Converts normalized Steam digital/analog readings into a [`GamepadState`].
pub fn build_gamepad_state(
    buttons: u32,
    left_stick: [f32; 2],
    right_stick: [f32; 2],
    left_trigger: f32,
    right_trigger: f32,
    dead_zones: &DeadZones,
) -> GamepadState {
    let raw = RawGamepad {
        buttons,
        left_trigger: float_to_trigger_u8(left_trigger),
        right_trigger: float_to_trigger_u8(right_trigger),
        left_x: float_to_axis_i16(left_stick[0]),
        left_y: float_to_axis_i16(left_stick[1]),
        right_x: float_to_axis_i16(right_stick[0]),
        right_y: float_to_axis_i16(right_stick[1]),
    };
    GamepadState::from_raw(raw, dead_zones)
}

/// Converts a [`SteamDigitalData`] reading and previous held state into a [`specula_input::ActionState`].
pub fn digital_to_action_state(data: SteamDigitalData, prev_held: bool) -> ActionState {
    let held = data.active && data.state;
    ActionState {
        held,
        pressed: held && !prev_held,
        released: !held && prev_held,
        value: [if held { 1.0 } else { 0.0 }, 0.0],
    }
}

/// Converts a [`SteamAnalogData`] reading and previous held state into a [`specula_input::ActionState`].
pub fn analog_to_action_state(
    data: SteamAnalogData,
    kind: ActionKind,
    prev_held: bool,
) -> ActionState {
    let value = if !data.active {
        [0.0, 0.0]
    } else {
        match kind {
            ActionKind::Button => [if data.x.abs() > 0.5 || data.y.abs() > 0.5 { 1.0 } else { 0.0 }, 0.0],
            ActionKind::Axis => [data.x, 0.0],
            ActionKind::Axis2 => [data.x, data.y],
        }
    };
    let held = value != [0.0, 0.0];
    ActionState { held, pressed: held && !prev_held, released: !held && prev_held, value }
}

fn float_to_axis_i16(v: f32) -> i16 {
    if v.is_finite() { (v.clamp(-1.0, 1.0) * 32767.0).round() as i16 } else { 0 }
}

fn float_to_trigger_u8(v: f32) -> u8 {
    if v.is_finite() { (v.clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 }
}
