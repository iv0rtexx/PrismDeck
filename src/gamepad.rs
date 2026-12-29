use std::time::{Duration, Instant};
use windows::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN,
    XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP,
    XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_STATE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadEvent {
    PrevGame,
    NextGame,
    PrevTab,
    NextTab,
    Launch,
    Back,
}

const STICK_DEADZONE: i16 = 16000;
const REPEAT_DELAY: Duration = Duration::from_millis(185);

pub struct GamepadPoller {
    prev_buttons: u16,
    last_nav_dir: i8,
    last_nav_at: Instant,
}

impl Default for GamepadPoller {
    fn default() -> Self {
        Self {
            prev_buttons: 0,
            last_nav_dir: 0,
            last_nav_at: Instant::now() - REPEAT_DELAY,
        }
    }
}

impl GamepadPoller {
    pub fn reset(&mut self) {
        self.prev_buttons = 0;
        self.last_nav_dir = 0;
    }

    /// Polls XInput controllers 0..4. Caller MUST only invoke this while PrismDeck is visible
    /// (zero polling while `SW_HIDE` to preserve 0% CPU/GPU idle).
    pub fn poll(&mut self) -> Vec<GamepadEvent> {
        let mut events = Vec::new();
        let mut active_state: Option<XINPUT_STATE> = None;

        unsafe {
            for user_idx in 0..4u32 {
                let mut state = XINPUT_STATE::default();
                if XInputGetState(user_idx, &mut state) == 0 {
                    active_state = Some(state);
                    break;
                }
            }
        }

        let Some(state) = active_state else {
            self.reset();
            return events;
        };

        let gp = state.Gamepad;
        let buttons = gp.wButtons.0;
        let newly_pressed = buttons & !self.prev_buttons;
        self.prev_buttons = buttons;

        if (newly_pressed & XINPUT_GAMEPAD_A.0) != 0 {
            events.push(GamepadEvent::Launch);
        }
        if (newly_pressed & XINPUT_GAMEPAD_B.0) != 0 {
            events.push(GamepadEvent::Back);
        }
        if (newly_pressed & XINPUT_GAMEPAD_LEFT_SHOULDER.0) != 0 {
            events.push(GamepadEvent::PrevTab);
        }
        if (newly_pressed & XINPUT_GAMEPAD_RIGHT_SHOULDER.0) != 0 {
            events.push(GamepadEvent::NextTab);
        }

        // Combine D-Pad and Left Stick into a unified navigation direction (-1 = prev, +1 = next)
        let dpad_prev =
            (buttons & (XINPUT_GAMEPAD_DPAD_LEFT.0 | XINPUT_GAMEPAD_DPAD_UP.0)) != 0;
        let dpad_next =
            (buttons & (XINPUT_GAMEPAD_DPAD_RIGHT.0 | XINPUT_GAMEPAD_DPAD_DOWN.0)) != 0;
        let stick_prev = gp.sThumbLX < -STICK_DEADZONE || gp.sThumbLY > STICK_DEADZONE;
        let stick_next = gp.sThumbLX > STICK_DEADZONE || gp.sThumbLY < -STICK_DEADZONE;

        let nav_dir: i8 = if dpad_prev || stick_prev {
            -1
        } else if dpad_next || stick_next {
            1
        } else {
            0
        };

        if nav_dir != 0 {
            let now = Instant::now();
            if nav_dir != self.last_nav_dir || now.duration_since(self.last_nav_at) >= REPEAT_DELAY {
                self.last_nav_dir = nav_dir;
                self.last_nav_at = now;
                if nav_dir < 0 {
                    events.push(GamepadEvent::PrevGame);
                } else {
                    events.push(GamepadEvent::NextGame);
                }
            }
        } else {
            self.last_nav_dir = 0;
        }

        events
    }
}
