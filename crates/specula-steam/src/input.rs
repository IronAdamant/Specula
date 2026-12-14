//! Steam Input (`ISteamInput`) bridge translating controller digital & analog actions into
//! [`specula_platform::GamepadState`] and [`specula_input::ActionState`], yielding cleanly
//! to XInput when Steam is absent or inactive.

use std::collections::BTreeMap;

use specula_core::trace_event;
use specula_input::{ActionKind, ActionState};
use specula_platform::gamepad::diff_events;
use specula_platform::{DeadZones, GamepadEvent, GamepadState, MAX_GAMEPADS};

use crate::client::SteamHandle;
use crate::error::{validate_api_name, SteamError, MAX_CONTROLLERS};
use crate::TRACE_SUB;

pub use crate::input_types::{
    analog_to_action_state, build_gamepad_state, digital_to_action_state, ActionSetHandle,
    AnalogActionHandle, ControllerHandle, DigitalActionHandle, InputSource, InputSourceMode,
    SteamAnalogData, SteamDigitalData, SteamGamepadBindings, ZERO_DEAD_ZONES,
};

/// Steam Input bridge with automatic XInput yield when Steam is absent or inactive.
pub struct SteamInput {
    steam: SteamHandle,
    action_sets: BTreeMap<String, ActionSetHandle>,
    digital_handles: BTreeMap<String, DigitalActionHandle>,
    analog_handles: BTreeMap<String, AnalogActionHandle>,
    prev_digital: BTreeMap<(u64, u64), bool>,
    prev_analog_held: BTreeMap<(u64, u64), bool>,
    prev_gamepads: [GamepadState; MAX_GAMEPADS],
}

impl SteamInput {
    pub fn new(steam: SteamHandle) -> Self {
        Self {
            steam,
            action_sets: BTreeMap::new(),
            digital_handles: BTreeMap::new(),
            analog_handles: BTreeMap::new(),
            prev_digital: BTreeMap::new(),
            prev_analog_held: BTreeMap::new(),
            prev_gamepads: [GamepadState::default(); MAX_GAMEPADS],
        }
    }

    /// Creates an offline `SteamInput` that always yields cleanly to XInput.
    pub fn offline() -> Self {
        Self::new(SteamHandle::offline())
    }

    /// Initializes `ISteamInput` with explicit `RunFrame` polling.
    ///
    /// Returns `Ok(true)` if Steam Input is now active, or `Ok(false)` when Steam is absent
    /// or unsupported (cleanly yielding to XInput).
    pub fn init(&mut self) -> Result<bool, SteamError> {
        let mut guard = self.steam.lock();
        if !guard.is_ready() {
            return Ok(false);
        }
        if guard.input_initialized() {
            return Ok(true);
        }
        match guard.ready_api().and_then(|api| api.input_init(true)) {
            Ok(()) => {
                guard.set_input_initialized(true);
                trace_event!(&TRACE_SUB, Info, "steam.input.init_ok");
                Ok(true)
            }
            Err(err) => {
                trace_event!(
                    &TRACE_SUB,
                    Warn,
                    "steam.input.init_fallback",
                    code = err.code.as_str(),
                    detail = err.message.as_str()
                );
                Ok(false)
            }
        }
    }

    /// Shuts down `ISteamInput` if active and clears cached handles.
    pub fn shutdown(&mut self) {
        let mut guard = self.steam.lock();
        if guard.input_initialized() {
            if let Ok(api) = guard.ready_api() {
                let _ = api.input_shutdown();
            }
            guard.set_input_initialized(false);
        }
        drop(guard);
        self.action_sets.clear();
        self.digital_handles.clear();
        self.analog_handles.clear();
        self.prev_digital.clear();
        self.prev_analog_held.clear();
        self.prev_gamepads = [GamepadState::default(); MAX_GAMEPADS];
    }

    /// `true` when Steam is ready and `ISteamInput::Init` succeeded.
    pub fn is_active(&self) -> bool {
        let guard = self.steam.lock();
        guard.is_ready() && guard.input_initialized()
    }

    /// Pumps `ISteamInput::RunFrame`. No-op when inactive.
    pub fn run_frame(&self) -> Result<(), SteamError> {
        let guard = self.steam.lock();
        if !guard.input_initialized() {
            return Ok(());
        }
        guard.ready_api()?.input_run_frame()
    }

    /// Enumerates up to [`MAX_CONTROLLERS`] (16) connected Steam Input controllers.
    pub fn connected_controllers(&self) -> Result<Vec<ControllerHandle>, SteamError> {
        let guard = self.steam.lock();
        if !guard.input_initialized() {
            return Ok(Vec::new());
        }
        let handles = guard.ready_api()?.get_connected_controllers()?;
        Ok(handles.into_iter().take(MAX_CONTROLLERS).map(ControllerHandle).collect())
    }

    /// Looks up (and caches) an action-set handle by manifest name.
    pub fn action_set_handle(&mut self, name: &str) -> Result<ActionSetHandle, SteamError> {
        let c_name = validate_api_name(name, "action set")?;
        if let Some(&h) = self.action_sets.get(name) {
            return Ok(h);
        }
        let guard = self.steam.lock();
        let h = ActionSetHandle(guard.ready_api()?.get_action_set_handle(&c_name)?);
        drop(guard);
        if h.0 != 0 {
            self.action_sets.insert(name.to_owned(), h);
        }
        Ok(h)
    }

    /// Activates an action set on `controller`.
    pub fn activate_action_set(&self, controller: ControllerHandle, set: ActionSetHandle) -> Result<(), SteamError> {
        self.steam.lock().ready_api()?.activate_action_set(controller.0, set.0)
    }

    /// Looks up (and caches) a digital action handle by manifest name.
    pub fn digital_action_handle(&mut self, name: &str) -> Result<DigitalActionHandle, SteamError> {
        let c_name = validate_api_name(name, "digital action")?;
        if let Some(&h) = self.digital_handles.get(name) {
            return Ok(h);
        }
        let guard = self.steam.lock();
        let h = DigitalActionHandle(guard.ready_api()?.get_digital_action_handle(&c_name)?);
        drop(guard);
        if h.0 != 0 {
            self.digital_handles.insert(name.to_owned(), h);
        }
        Ok(h)
    }

    /// Reads raw [`SteamDigitalData`] for `(controller, action)`.
    pub fn digital_action_data(&self, controller: ControllerHandle, action: DigitalActionHandle) -> Result<SteamDigitalData, SteamError> {
        let raw = self.steam.lock().ready_api()?.get_digital_action_data(controller.0, action.0)?;
        Ok(SteamDigitalData::from(raw))
    }

    /// Looks up (and caches) an analog action handle by manifest name.
    pub fn analog_action_handle(&mut self, name: &str) -> Result<AnalogActionHandle, SteamError> {
        let c_name = validate_api_name(name, "analog action")?;
        if let Some(&h) = self.analog_handles.get(name) {
            return Ok(h);
        }
        let guard = self.steam.lock();
        let h = AnalogActionHandle(guard.ready_api()?.get_analog_action_handle(&c_name)?);
        drop(guard);
        if h.0 != 0 {
            self.analog_handles.insert(name.to_owned(), h);
        }
        Ok(h)
    }

    /// Reads raw [`SteamAnalogData`] for `(controller, action)`.
    pub fn analog_action_data(&self, controller: ControllerHandle, action: AnalogActionHandle) -> Result<SteamAnalogData, SteamError> {
        let raw = self.steam.lock().ready_api()?.get_analog_action_data(controller.0, action.0)?;
        Ok(SteamAnalogData::from(raw))
    }

    /// Reads a digital action directly as an edge-triggered [`specula_input::ActionState`].
    pub fn read_digital_action_state(&mut self, controller: ControllerHandle, action_name: &str) -> Result<ActionState, SteamError> {
        let handle = self.digital_action_handle(action_name)?;
        if handle.0 == 0 {
            return Ok(ActionState::default());
        }
        let data = self.digital_action_data(controller, handle)?;
        let key = (controller.0, handle.0);
        let prev = self.prev_digital.get(&key).copied().unwrap_or(false);
        let state = digital_to_action_state(data, prev);
        self.prev_digital.insert(key, state.held);
        Ok(state)
    }

    /// Reads an analog action directly as an edge-triggered [`specula_input::ActionState`].
    pub fn read_analog_action_state(
        &mut self,
        controller: ControllerHandle,
        action_name: &str,
        kind: ActionKind,
    ) -> Result<ActionState, SteamError> {
        let handle = self.analog_action_handle(action_name)?;
        if handle.0 == 0 {
            return Ok(ActionState::default());
        }
        let data = self.analog_action_data(controller, handle)?;
        let key = (controller.0, handle.0);
        let prev = self.prev_analog_held.get(&key).copied().unwrap_or(false);
        let state = analog_to_action_state(data, kind, prev);
        self.prev_analog_held.insert(key, state.held);
        Ok(state)
    }

    fn resolve_opt_analog(&mut self, name: Option<&str>) -> Result<Option<AnalogActionHandle>, SteamError> {
        match name {
            Some(n) => Ok(Some(self.analog_action_handle(n)?).filter(|h| h.0 != 0)),
            None => Ok(None),
        }
    }

    fn sample_stick(&self, controller: ControllerHandle, handle: Option<AnalogActionHandle>) -> Result<[f32; 2], SteamError> {
        match handle {
            Some(h) => {
                let a = self.analog_action_data(controller, h)?;
                Ok(if a.active { [a.x, a.y] } else { [0.0, 0.0] })
            }
            None => Ok([0.0, 0.0]),
        }
    }

    fn sample_trigger(&self, controller: ControllerHandle, handle: Option<AnalogActionHandle>) -> Result<f32, SteamError> {
        match handle {
            Some(h) => {
                let a = self.analog_action_data(controller, h)?;
                Ok(if a.active { a.x } else { 0.0 })
            }
            None => Ok(0.0),
        }
    }

    /// Polls every connected Steam controller (up to 16) and translates each into a
    /// [`specula_platform::GamepadState`] using `bindings` and `dead_zones`.
    pub fn poll_all_gamepads(
        &mut self,
        bindings: &SteamGamepadBindings,
        dead_zones: &DeadZones,
    ) -> Result<Vec<(ControllerHandle, GamepadState)>, SteamError> {
        if !self.is_active() {
            return Ok(Vec::new());
        }
        self.run_frame()?;
        let controllers = self.connected_controllers()?;
        if controllers.is_empty() {
            return Ok(Vec::new());
        }
        let set_handle = if bindings.action_set.is_empty() {
            ActionSetHandle(0)
        } else {
            self.action_set_handle(&bindings.action_set)?
        };
        let mut button_handles = Vec::with_capacity(bindings.buttons.len());
        for (name, btn) in &bindings.buttons {
            let h = self.digital_action_handle(name)?;
            if h.0 != 0 {
                button_handles.push((h, *btn));
            }
        }
        let left_stick_h = self.resolve_opt_analog(bindings.left_stick.as_deref())?;
        let right_stick_h = self.resolve_opt_analog(bindings.right_stick.as_deref())?;
        let left_trig_h = self.resolve_opt_analog(bindings.left_trigger.as_deref())?;
        let right_trig_h = self.resolve_opt_analog(bindings.right_trigger.as_deref())?;

        let mut out = Vec::with_capacity(controllers.len());
        for controller in controllers {
            if set_handle.0 != 0 {
                self.activate_action_set(controller, set_handle)?;
            }
            let mut buttons = 0u32;
            for &(h, btn) in &button_handles {
                let d = self.digital_action_data(controller, h)?;
                if d.active && d.state {
                    buttons |= btn.bit();
                }
            }
            let state = build_gamepad_state(
                buttons,
                self.sample_stick(controller, left_stick_h)?,
                self.sample_stick(controller, right_stick_h)?,
                self.sample_trigger(controller, left_trig_h)?,
                self.sample_trigger(controller, right_trig_h)?,
                dead_zones,
            );
            out.push((controller, state));
        }
        Ok(out)
    }

    /// Produces the 4-pad [`GamepadState`] array and edge [`GamepadEvent`]s for `specula-input`,
    /// **yielding cleanly to `xinput_fallback`** whenever Steam Input is absent, inactive, or
    /// sees zero connected controllers.
    pub fn resolve_gamepads(
        &mut self,
        bindings: &SteamGamepadBindings,
        dead_zones: &DeadZones,
        xinput_fallback: &[GamepadState; MAX_GAMEPADS],
    ) -> ([GamepadState; MAX_GAMEPADS], Vec<GamepadEvent>, InputSource) {
        let (next, source) = if self.is_active() {
            match self.poll_all_gamepads(bindings, dead_zones) {
                Ok(pads) if !pads.is_empty() => {
                    let mut arr = [GamepadState::default(); MAX_GAMEPADS];
                    for (slot, (_, state)) in pads.into_iter().take(MAX_GAMEPADS).enumerate() {
                        arr[slot] = state;
                    }
                    (arr, InputSource::SteamInput)
                }
                _ => (*xinput_fallback, InputSource::XInputFallback),
            }
        } else {
            (*xinput_fallback, InputSource::XInputFallback)
        };
        let mut events = Vec::new();
        for (pad, (prev, curr)) in self.prev_gamepads.iter().zip(&next).enumerate() {
            events.extend(diff_events(pad, prev, curr));
        }
        self.prev_gamepads = next;
        (next, events, source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::RawAnalogActionData;
    use specula_platform::GamepadButton;

    #[test]
    fn offline_steam_input_yields_cleanly_to_xinput() {
        let mut si = SteamInput::offline();
        assert!(!si.init().unwrap());
        assert!(!si.is_active());
        assert!(si.connected_controllers().unwrap().is_empty());

        let mut xinput = [GamepadState::default(); MAX_GAMEPADS];
        xinput[0] = build_gamepad_state(GamepadButton::South.bit(), [0.5, -0.5], [0.0, 0.0], 0.8, 0.0, &ZERO_DEAD_ZONES);
        let (states, events, source) =
            si.resolve_gamepads(&SteamGamepadBindings::standard(), &ZERO_DEAD_ZONES, &xinput);
        assert_eq!(source, InputSource::XInputFallback);
        assert_eq!(states[0], xinput[0]);
        assert_eq!(
            events,
            vec![
                GamepadEvent::Connected { pad: 0 },
                GamepadEvent::ButtonDown { pad: 0, button: GamepadButton::South },
            ]
        );
    }

    #[test]
    fn digital_and_analog_translations_produce_exact_action_states() {
        let down = SteamDigitalData { state: true, active: true };
        let up = SteamDigitalData { state: false, active: true };
        let s1 = digital_to_action_state(down, false);
        assert!(s1.held && s1.pressed && !s1.released && s1.value == [1.0, 0.0]);
        let s2 = digital_to_action_state(down, s1.held);
        assert!(s2.held && !s2.pressed && !s2.released);
        let s3 = digital_to_action_state(up, s2.held);
        assert!(!s3.held && !s3.pressed && s3.released && s3.value == [0.0, 0.0]);

        let stick = SteamAnalogData { mode: InputSourceMode::JoystickMove, x: 0.75, y: -0.25, active: true };
        let a1 = analog_to_action_state(stick, ActionKind::Axis2, false);
        assert!(a1.held && a1.pressed && a1.value == [0.75, -0.25]);
        let a2 = analog_to_action_state(SteamAnalogData { active: false, ..stick }, ActionKind::Axis2, a1.held);
        assert!(!a2.held && a2.released && a2.value == [0.0, 0.0]);
    }

    #[test]
    fn non_finite_analog_inputs_sanitize_to_zero() {
        let raw = RawAnalogActionData { mode: 6, x: f32::NAN, y: f32::INFINITY, active: 1 };
        let decoded = SteamAnalogData::from(raw);
        assert_eq!(decoded.mode, InputSourceMode::JoystickMove);
        assert_eq!((decoded.x, decoded.y), (0.0, 0.0));
        let gp = build_gamepad_state(0, [f32::NAN, f32::NEG_INFINITY], [0.0, 0.0], f32::NAN, 1.0, &ZERO_DEAD_ZONES);
        assert_eq!(gp.left_stick, [0.0, 0.0]);
        assert_eq!((gp.left_trigger, gp.right_trigger), (0.0, 1.0));
    }
}
