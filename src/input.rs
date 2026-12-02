use gilrs::{Button, EventType, Gilrs};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::keyboard::{Key, NamedKey};

/// Textures skipped by PageUp/PageDown (and LB/RB on a controller).
pub const TEXTURE_PAGE: i32 = 50;

pub enum InputAction {
    NextImage,
    PrevImage,
    /// Step through the textures inside the selected `.ttpf` (signed step).
    StepTexture(i32),
    Resize(u32, u32),
    Redraw,
    Close,
    None,
}

pub struct ControllerInput {
    gilrs: Option<Gilrs>,
}

impl ControllerInput {
    pub fn new() -> Self {
        let gilrs = match Gilrs::new() {
            Ok(gilrs) => Some(gilrs),
            Err(err) => {
                eprintln!(
                    "Controller support unavailable: {err}. Keyboard controls remain enabled."
                );
                None
            }
        };

        if let Some(gilrs) = &gilrs {
            for (_id, gamepad) in gilrs.gamepads() {
                println!(
                    "Detected controller: {} ({:?})",
                    gamepad.name(),
                    gamepad.power_info()
                );
            }
        }

        Self { gilrs }
    }

    pub fn poll_action(&mut self) -> InputAction {
        let Some(gilrs) = self.gilrs.as_mut() else {
            return InputAction::None;
        };

        while let Some(ev) = gilrs.next_event() {
            match ev.event {
                EventType::Connected => {
                    let gp = gilrs.gamepad(ev.id);
                    println!("Controller connected: {}", gp.name());
                }
                EventType::Disconnected => {
                    println!("Controller disconnected (id={:?})", ev.id);
                }
                EventType::ButtonPressed(button, _) => match button {
                    Button::DPadRight | Button::South => return InputAction::NextImage,
                    Button::DPadLeft | Button::East => return InputAction::PrevImage,
                    Button::DPadDown => return InputAction::StepTexture(1),
                    Button::DPadUp => return InputAction::StepTexture(-1),
                    Button::RightTrigger => return InputAction::StepTexture(TEXTURE_PAGE),
                    Button::LeftTrigger => return InputAction::StepTexture(-TEXTURE_PAGE),
                    Button::Select => return InputAction::Close,
                    _ => {}
                },
                _ => {}
            }
        }
        InputAction::None
    }
}

pub fn handle_window_event(event: &WindowEvent) -> InputAction {
    match event {
        WindowEvent::CloseRequested => InputAction::Close,
        WindowEvent::Resized(size) => InputAction::Resize(size.width, size.height),
        WindowEvent::RedrawRequested => InputAction::Redraw,
        WindowEvent::KeyboardInput {
            event:
                KeyEvent {
                    state: ElementState::Pressed,
                    logical_key,
                    ..
                },
            ..
        } => match logical_key {
            Key::Named(NamedKey::ArrowRight) | Key::Named(NamedKey::Space) => {
                InputAction::NextImage
            }
            Key::Named(NamedKey::ArrowLeft) => InputAction::PrevImage,
            Key::Named(NamedKey::ArrowDown) => InputAction::StepTexture(1),
            Key::Named(NamedKey::ArrowUp) => InputAction::StepTexture(-1),
            Key::Named(NamedKey::PageDown) => InputAction::StepTexture(TEXTURE_PAGE),
            Key::Named(NamedKey::PageUp) => InputAction::StepTexture(-TEXTURE_PAGE),
            Key::Named(NamedKey::Escape) => InputAction::Close,
            _ => InputAction::None,
        },
        _ => InputAction::None,
    }
}
pub struct CameraDelta {
    pub yaw_delta: f32,
    pub pitch_delta: f32,
    pub zoom_delta: f32,
}

impl ControllerInput {
    pub fn poll_camera(&self, dt_sec: f32) -> CameraDelta {
        let mut yaw_delta = 0.0;
        let mut pitch_delta = 0.0;
        let mut zoom_delta = 0.0;

        let Some(gilrs) = &self.gilrs else {
            return CameraDelta {
                yaw_delta,
                pitch_delta,
                zoom_delta,
            };
        };

        for (_id, gp) in gilrs.gamepads() {
            if let Some(axis) = gp.axis_data(gilrs::Axis::LeftStickX) {
                let v = axis.value();
                if v.abs() > 0.15 {
                    yaw_delta += v * 2.0 * dt_sec;
                }
            }
            if let Some(axis) = gp.axis_data(gilrs::Axis::LeftStickY) {
                let v = axis.value();
                if v.abs() > 0.15 {
                    pitch_delta += v * 1.5 * dt_sec;
                }
            }
            if let Some(axis) = gp.axis_data(gilrs::Axis::RightStickY) {
                let v = axis.value();
                if v.abs() > 0.15 {
                    zoom_delta -= v * 3.0 * dt_sec;
                }
            }
        }

        CameraDelta {
            yaw_delta,
            pitch_delta,
            zoom_delta,
        }
    }
}
