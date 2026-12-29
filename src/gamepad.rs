use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadAction {
    Toggle,
    Prev,
    Next,
    Launch,
    Close,
    Roulette,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

const DPAD_UP: u16 = 0x0001;
const DPAD_DOWN: u16 = 0x0002;
const DPAD_LEFT: u16 = 0x0004;
const DPAD_RIGHT: u16 = 0x0008;
const BACK: u16 = 0x0020;
const LB: u16 = 0x0100;
const RB: u16 = 0x0200;
const BTN_A: u16 = 0x1000;
const BTN_B: u16 = 0x2000;
const BTN_Y: u16 = 0x8000;

const ERROR_SUCCESS: u32 = 0;
const STICK_DEADZONE: i16 = 16_000;

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

fn load_xinput() -> Option<XInputGetStateFn> {
    unsafe {
        let lib = LoadLibraryW(w!("xinput1_4.dll"))
            .or_else(|_| LoadLibraryW(w!("xinput9_1_0.dll")))
            .or_else(|_| LoadLibraryW(w!("xinput1_3.dll")))
            .ok()?;
        let proc = GetProcAddress(lib, s!("XInputGetState"))?;
        Some(std::mem::transmute::<_, XInputGetStateFn>(proc))
    }
}

/// Spawns a zero-overhead XInput listener thread.
/// - No controller attached: sleeps 1.5s between probes (~0% CPU).
/// - Controller attached, dock closed: listens for LB + RB + Back/View every 60ms.
/// - Dock open: D-pad / Left Stick navigates, A launches, B closes, Y spins Roulette.
pub fn start_gamepad_thread(
    is_open_flag: Arc<AtomicBool>,
    is_vertical_flag: Arc<AtomicBool>,
    hwnd_raw: Arc<AtomicIsize>,
    queue: Arc<Mutex<Vec<GamepadAction>>>,
    ctx: egui::Context,
) {
    let _ = std::thread::Builder::new()
        .name("prismdeck-xinput".to_string())
        .spawn(move || {
            let Some(get_state) = load_xinput() else {
                return;
            };
            let mut prev_buttons: u16 = 0;
            let mut prev_chord = false;
            let mut last_nav = Instant::now();
            let mut active_slot: Option<u32> = None;

            loop {
                let open = is_open_flag.load(Ordering::Relaxed);
                let vertical = is_vertical_flag.load(Ordering::Relaxed);

                let mut state = XInputState::default();
                let connected = if let Some(slot) = active_slot {
                    if unsafe { get_state(slot, &mut state) } == ERROR_SUCCESS {
                        true
                    } else {
                        active_slot = None;
                        false
                    }
                } else {
                    let mut found = false;
                    for slot in 0..4u32 {
                        if unsafe { get_state(slot, &mut state) } == ERROR_SUCCESS {
                            active_slot = Some(slot);
                            found = true;
                            break;
                        }
                    }
                    found
                };

                if !connected {
                    prev_buttons = 0;
                    prev_chord = false;
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                }

                let btn = state.gamepad.buttons;
                let pressed = btn & !prev_buttons;
                prev_buttons = btn;

                let chord = (btn & (LB | RB | BACK)) == (LB | RB | BACK);
                let chord_fire = chord && !prev_chord;
                prev_chord = chord;

                let mut emit: Vec<GamepadAction> = Vec::new();
                if chord_fire {
                    emit.push(GamepadAction::Toggle);
                } else if open {
                    let nav_prev_edge = if vertical {
                        (pressed & (DPAD_UP | DPAD_LEFT)) != 0
                    } else {
                        (pressed & (DPAD_LEFT | DPAD_UP)) != 0
                    };
                    let nav_next_edge = if vertical {
                        (pressed & (DPAD_DOWN | DPAD_RIGHT)) != 0
                    } else {
                        (pressed & (DPAD_RIGHT | DPAD_DOWN)) != 0
                    };

                    let stick_axis = if vertical {
                        -i32::from(state.gamepad.thumb_ly)
                    } else {
                        i32::from(state.gamepad.thumb_lx)
                    };
                    let stick_hold_prev = stick_axis < -i32::from(STICK_DEADZONE);
                    let stick_hold_next = stick_axis > i32::from(STICK_DEADZONE);
                    let repeat_ok = last_nav.elapsed() >= Duration::from_millis(210);

                    if nav_prev_edge || (stick_hold_prev && repeat_ok) {
                        emit.push(GamepadAction::Prev);
                        last_nav = Instant::now();
                    } else if nav_next_edge || (stick_hold_next && repeat_ok) {
                        emit.push(GamepadAction::Next);
                        last_nav = Instant::now();
                    }
                    if (pressed & BTN_A) != 0 {
                        emit.push(GamepadAction::Launch);
                    }
                    if (pressed & BTN_B) != 0 {
                        emit.push(GamepadAction::Close);
                    }
                    if (pressed & BTN_Y) != 0 {
                        emit.push(GamepadAction::Roulette);
                    }
                }

                if !emit.is_empty() {
                    let has_toggle = emit.contains(&GamepadAction::Toggle);
                    if let Ok(mut q) = queue.lock() {
                        q.extend(emit);
                    }
                    if has_toggle {
                        let hw = hwnd_raw.load(Ordering::Relaxed);
                        if hw != 0 {
                            crate::win_utils::show_window_after_capture(hw);
                        }
                    }
                    ctx.request_repaint();
                }

                std::thread::sleep(Duration::from_millis(if open { 25 } else { 60 }));
            }
        });
}
