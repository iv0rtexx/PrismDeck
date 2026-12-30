use crate::i18n::{tr, Language};
use crate::win_utils::hid_gamepad::{self, HidApi, HidDevice, HidKind};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{s, w};
use windows::Win32::System::LibraryLoader::GetProcAddress;

// Canonical XInput-compatible button bitmask shared across Xbox, PlayStation, Switch Pro, and generic HID.
pub(crate) const BTN_DPAD_UP: u16 = 0x0001;
pub(crate) const BTN_DPAD_DOWN: u16 = 0x0002;
pub(crate) const BTN_DPAD_LEFT: u16 = 0x0004;
pub(crate) const BTN_DPAD_RIGHT: u16 = 0x0008;
pub(crate) const BTN_START: u16 = 0x0010;
pub(crate) const BTN_SELECT: u16 = 0x0020;
pub(crate) const BTN_LS: u16 = 0x0040;
pub(crate) const BTN_RS: u16 = 0x0080;
pub(crate) const BTN_LB: u16 = 0x0100;
pub(crate) const BTN_RB: u16 = 0x0200;
pub(crate) const BTN_SOUTH: u16 = 0x1000;
pub(crate) const BTN_EAST: u16 = 0x2000;
pub(crate) const BTN_WEST: u16 = 0x4000;
pub(crate) const BTN_NORTH: u16 = 0x8000;

/// Buttons eligible for custom summon combos (excludes D-pad directions so navigation never conflicts).
const BINDABLE_BUTTONS: &[u16] = &[
    BTN_LB, BTN_RB, BTN_SELECT, BTN_START, BTN_LS, BTN_RS, BTN_SOUTH, BTN_EAST, BTN_WEST, BTN_NORTH,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadAction {
    Toggle,
    Prev,
    Next,
    Launch,
    Close,
    Roulette,
    PrevProfile,
    NextProfile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ControllerFamily {
    Xbox,
    PlayStation,
    SwitchPro,
    Generic,
}

impl ControllerFamily {
    pub(crate) fn display_name(self, lang: Language) -> String {
        match self {
            ControllerFamily::Xbox => tr(lang, "Xbox", "Xbox"),
            ControllerFamily::PlayStation => tr(lang, "PlayStation", "PlayStation"),
            ControllerFamily::SwitchPro => tr(lang, "Switch Pro", "Switch Pro"),
            ControllerFamily::Generic => tr(lang, "Generic HID", "يد تحكم عامة"),
        }
    }

    pub(crate) fn button_name(self, bit: u16) -> &'static str {
        match (self, bit) {
            (ControllerFamily::Xbox, BTN_LB) => "LB",
            (ControllerFamily::Xbox, BTN_RB) => "RB",
            (ControllerFamily::Xbox, BTN_SELECT) => "View",
            (ControllerFamily::Xbox, BTN_START) => "Menu",
            (ControllerFamily::Xbox, BTN_LS) => "LS",
            (ControllerFamily::Xbox, BTN_RS) => "RS",
            (ControllerFamily::Xbox, BTN_SOUTH) => "A",
            (ControllerFamily::Xbox, BTN_EAST) => "B",
            (ControllerFamily::Xbox, BTN_WEST) => "X",
            (ControllerFamily::Xbox, BTN_NORTH) => "Y",

            (ControllerFamily::PlayStation, BTN_LB) => "L1",
            (ControllerFamily::PlayStation, BTN_RB) => "R1",
            (ControllerFamily::PlayStation, BTN_SELECT) => "Create",
            (ControllerFamily::PlayStation, BTN_START) => "Options",
            (ControllerFamily::PlayStation, BTN_LS) => "L3",
            (ControllerFamily::PlayStation, BTN_RS) => "R3",
            (ControllerFamily::PlayStation, BTN_SOUTH) => "Cross",
            (ControllerFamily::PlayStation, BTN_EAST) => "Circle",
            (ControllerFamily::PlayStation, BTN_WEST) => "Square",
            (ControllerFamily::PlayStation, BTN_NORTH) => "Triangle",

            (ControllerFamily::SwitchPro, BTN_LB) => "L",
            (ControllerFamily::SwitchPro, BTN_RB) => "R",
            (ControllerFamily::SwitchPro, BTN_SELECT) => "Minus",
            (ControllerFamily::SwitchPro, BTN_START) => "Plus",
            (ControllerFamily::SwitchPro, BTN_LS) => "L3",
            (ControllerFamily::SwitchPro, BTN_RS) => "R3",
            // Positional parity with Xbox/PS (bottom = confirm, right = back, top = roulette).
            (ControllerFamily::SwitchPro, BTN_SOUTH) => "B",
            (ControllerFamily::SwitchPro, BTN_EAST) => "A",
            (ControllerFamily::SwitchPro, BTN_WEST) => "Y",
            (ControllerFamily::SwitchPro, BTN_NORTH) => "X",

            (ControllerFamily::Generic, BTN_LB) => "L1",
            (ControllerFamily::Generic, BTN_RB) => "R1",
            (ControllerFamily::Generic, BTN_SELECT) => "Select",
            (ControllerFamily::Generic, BTN_START) => "Start",
            (ControllerFamily::Generic, BTN_LS) => "L3",
            (ControllerFamily::Generic, BTN_RS) => "R3",
            (ControllerFamily::Generic, BTN_SOUTH) => "South",
            (ControllerFamily::Generic, BTN_EAST) => "East",
            (ControllerFamily::Generic, BTN_WEST) => "West",
            (ControllerFamily::Generic, BTN_NORTH) => "North",
            _ => "?",
        }
    }

    pub(crate) fn format_combo(self, mask: u16) -> String {
        let mut parts = Vec::new();
        for &bit in BINDABLE_BUTTONS {
            if (mask & bit) != 0 {
                parts.push(self.button_name(bit));
            }
        }
        if parts.is_empty() {
            "LB+RB+View".to_string()
        } else {
            parts.join("+")
        }
    }

    pub(crate) fn nav_hint(self, lang: Language) -> String {
        match self {
            ControllerFamily::Xbox => {
                tr(lang, "A Launch  ·  B Close  ·  Y Spin", "A تشغيل  ·  B إغلاق  ·  Y عشوائي")
            }
            ControllerFamily::PlayStation => tr(
                lang,
                "Cross Launch  ·  Circle Close  ·  Triangle Spin",
                "Cross تشغيل  ·  Circle إغلاق  ·  Triangle عشوائي",
            ),
            ControllerFamily::SwitchPro => tr(
                lang,
                "B Launch  ·  A Close  ·  X Spin (positional)",
                "B تشغيل  ·  A إغلاق  ·  X عشوائي (حسب الموضع)",
            ),
            ControllerFamily::Generic => tr(
                lang,
                "South Launch  ·  East Close  ·  North Spin",
                "South تشغيل  ·  East إغلاق  ·  North عشوائي",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PadSnapshot {
    pub(crate) buttons: u16,
    pub(crate) lx: i16,
    pub(crate) ly: i16,
}

/// Shared live state between the controller background thread and the UI.
#[derive(Clone)]
pub(crate) struct GamepadBridge {
    pub(crate) queue: Arc<Mutex<Vec<GamepadAction>>>,
    pub(crate) connected_family: Arc<Mutex<Option<ControllerFamily>>>,
    pub(crate) summon_mask: Arc<AtomicU16>,
    pub(crate) recording_combo: Arc<AtomicBool>,
    pub(crate) preview_combo: Arc<AtomicU16>,
    pub(crate) captured_combo: Arc<Mutex<Option<u16>>>,
}

impl GamepadBridge {
    pub(crate) fn new(initial_summon_mask: u16) -> Self {
        Self {
            queue: Arc::new(Mutex::new(Vec::new())),
            connected_family: Arc::new(Mutex::new(None)),
            summon_mask: Arc::new(AtomicU16::new(sanitize_combo_mask(initial_summon_mask))),
            recording_combo: Arc::new(AtomicBool::new(false)),
            preview_combo: Arc::new(AtomicU16::new(0)),
            captured_combo: Arc::new(Mutex::new(None)),
        }
    }
}

pub(crate) fn sanitize_combo_mask(mask: u16) -> u16 {
    let bindable: u16 = BINDABLE_BUTTONS.iter().copied().fold(0u16, |a, b| a | b);
    let filtered = mask & bindable;
    if filtered.count_ones() >= 2 {
        filtered
    } else {
        crate::storage::DEFAULT_GAMEPAD_SUMMON_MASK
    }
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

const ERROR_SUCCESS: u32 = 0;
const STICK_DEADZONE: i16 = 16_000;

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

fn load_xinput() -> Option<XInputGetStateFn> {
    unsafe {
        let lib = crate::win_utils::load_system_library(w!("xinput1_4.dll"))
            .or_else(|| crate::win_utils::load_system_library(w!("xinput9_1_0.dll")))
            .or_else(|| crate::win_utils::load_system_library(w!("xinput1_3.dll")))?;
        let proc = GetProcAddress(lib, s!("XInputGetState"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            XInputGetStateFn,
        >(proc))
    }
}

fn hat_to_dpad(hat: u8) -> u16 {
    match hat {
        0 => BTN_DPAD_UP,
        1 => BTN_DPAD_UP | BTN_DPAD_RIGHT,
        2 => BTN_DPAD_RIGHT,
        3 => BTN_DPAD_DOWN | BTN_DPAD_RIGHT,
        4 => BTN_DPAD_DOWN,
        5 => BTN_DPAD_DOWN | BTN_DPAD_LEFT,
        6 => BTN_DPAD_LEFT,
        7 => BTN_DPAD_UP | BTN_DPAD_LEFT,
        _ => 0,
    }
}

fn axis_u8_to_i16(v: u8, invert: bool) -> i16 {
    let raw = ((i32::from(v) - 128) * 256).clamp(-32768, 32767);
    if invert {
        (-raw).clamp(-32768, 32767) as i16
    } else {
        raw as i16
    }
}

/// Decodes Sony DualShock 4 USB (`0x01`) and Bluetooth (`0x11`) input reports.
pub(crate) fn decode_ds4_report(buf: &[u8]) -> Option<PadSnapshot> {
    let off = match buf.first().copied()? {
        0x01 => 0usize,
        0x11 => 2usize,
        _ => return None,
    };
    if buf.len() <= off + 6 {
        return None;
    }
    let lx = axis_u8_to_i16(buf[off + 1], false);
    let ly = axis_u8_to_i16(buf[off + 2], true);
    let b5 = buf[off + 5];
    let b6 = buf[off + 6];
    let mut buttons = hat_to_dpad(b5 & 0x0F);
    if (b5 & 0x10) != 0 { buttons |= BTN_WEST; }
    if (b5 & 0x20) != 0 { buttons |= BTN_SOUTH; }
    if (b5 & 0x40) != 0 { buttons |= BTN_EAST; }
    if (b5 & 0x80) != 0 { buttons |= BTN_NORTH; }
    if (b6 & 0x01) != 0 { buttons |= BTN_LB; }
    if (b6 & 0x02) != 0 { buttons |= BTN_RB; }
    if (b6 & 0x10) != 0 { buttons |= BTN_SELECT; }
    if (b6 & 0x20) != 0 { buttons |= BTN_START; }
    if (b6 & 0x40) != 0 { buttons |= BTN_LS; }
    if (b6 & 0x80) != 0 { buttons |= BTN_RS; }
    Some(PadSnapshot { buttons, lx, ly })
}

/// Decodes Sony DualSense / DualSense Edge USB (`0x01`) and Bluetooth (`0x31`) input reports.
pub(crate) fn decode_dualsense_report(buf: &[u8]) -> Option<PadSnapshot> {
    let (stick_off, btn_off) = match buf.first().copied()? {
        0x01 => (1usize, 8usize),
        0x31 => (2usize, 9usize),
        _ => return None,
    };
    if buf.len() <= btn_off + 1 {
        return None;
    }
    let lx = axis_u8_to_i16(buf[stick_off], false);
    let ly = axis_u8_to_i16(buf[stick_off + 1], true);
    let b0 = buf[btn_off];
    let b1 = buf[btn_off + 1];
    let mut buttons = hat_to_dpad(b0 & 0x0F);
    if (b0 & 0x10) != 0 { buttons |= BTN_WEST; }
    if (b0 & 0x20) != 0 { buttons |= BTN_SOUTH; }
    if (b0 & 0x40) != 0 { buttons |= BTN_EAST; }
    if (b0 & 0x80) != 0 { buttons |= BTN_NORTH; }
    if (b1 & 0x01) != 0 { buttons |= BTN_LB; }
    if (b1 & 0x02) != 0 { buttons |= BTN_RB; }
    if (b1 & 0x10) != 0 { buttons |= BTN_SELECT; }
    if (b1 & 0x20) != 0 { buttons |= BTN_START; }
    if (b1 & 0x40) != 0 { buttons |= BTN_LS; }
    if (b1 & 0x80) != 0 { buttons |= BTN_RS; }
    Some(PadSnapshot { buttons, lx, ly })
}

/// Decodes Nintendo Switch Pro Controller full report (`0x30`, USB/BT) and simple BT report (`0x3F`).
/// Maps buttons positionally so bottom `B` confirms, right `A` closes, and top `X` spins Roulette.
pub(crate) fn decode_switch_pro_report(buf: &[u8]) -> Option<PadSnapshot> {
    match buf.first().copied()? {
        0x30 => {
            if buf.len() < 9 {
                return None;
            }
            let r = buf[3];
            let s = buf[4];
            let l = buf[5];
            let mut buttons: u16 = 0;
            // Right cluster (positional: B=bottom/South, A=right/East, Y=left/West, X=top/North)
            if (r & 0x01) != 0 { buttons |= BTN_WEST; }  // Y
            if (r & 0x02) != 0 { buttons |= BTN_NORTH; } // X
            if (r & 0x04) != 0 { buttons |= BTN_SOUTH; } // B
            if (r & 0x08) != 0 { buttons |= BTN_EAST; }  // A
            if (r & 0x40) != 0 { buttons |= BTN_RB; }    // R
            // Shared cluster
            if (s & 0x01) != 0 { buttons |= BTN_SELECT; } // Minus
            if (s & 0x02) != 0 { buttons |= BTN_START; }  // Plus
            if (s & 0x04) != 0 { buttons |= BTN_RS; }
            if (s & 0x08) != 0 { buttons |= BTN_LS; }
            // Left cluster
            if (l & 0x01) != 0 { buttons |= BTN_DPAD_DOWN; }
            if (l & 0x02) != 0 { buttons |= BTN_DPAD_UP; }
            if (l & 0x04) != 0 { buttons |= BTN_DPAD_RIGHT; }
            if (l & 0x08) != 0 { buttons |= BTN_DPAD_LEFT; }
            if (l & 0x40) != 0 { buttons |= BTN_LB; }    // L
            // 12-bit packed left stick: [0..=4095], center ~2048
            let lx_raw = u16::from(buf[6]) | ((u16::from(buf[7]) & 0x0F) << 8);
            let ly_raw = (u16::from(buf[7]) >> 4) | (u16::from(buf[8]) << 4);
            let lx = ((i32::from(lx_raw) - 2048) * 16).clamp(-32768, 32767) as i16;
            let ly = ((i32::from(ly_raw) - 2048) * 16).clamp(-32768, 32767) as i16;
            Some(PadSnapshot { buttons, lx, ly })
        }
        0x3F => {
            if buf.len() < 4 {
                return None;
            }
            let b1 = buf[1];
            let b2 = buf[2];
            let mut buttons = hat_to_dpad(buf[3] & 0x0F);
            if (b1 & 0x01) != 0 { buttons |= BTN_SOUTH; }  // B
            if (b1 & 0x02) != 0 { buttons |= BTN_EAST; }   // A
            if (b1 & 0x04) != 0 { buttons |= BTN_WEST; }   // Y
            if (b1 & 0x08) != 0 { buttons |= BTN_NORTH; }  // X
            if (b1 & 0x10) != 0 { buttons |= BTN_LB; }     // L
            if (b1 & 0x20) != 0 { buttons |= BTN_RB; }     // R
            if (b2 & 0x01) != 0 { buttons |= BTN_SELECT; } // Minus
            if (b2 & 0x02) != 0 { buttons |= BTN_START; }  // Plus
            if (b2 & 0x04) != 0 { buttons |= BTN_LS; }
            if (b2 & 0x08) != 0 { buttons |= BTN_RS; }
            Some(PadSnapshot { buttons, lx: 0, ly: 0 })
        }
        _ => None,
    }
}

fn family_from_hid(kind: HidKind) -> ControllerFamily {
    match kind {
        HidKind::DualShock4 | HidKind::DualSense => ControllerFamily::PlayStation,
        HidKind::SwitchPro => ControllerFamily::SwitchPro,
        HidKind::Generic => ControllerFamily::Generic,
    }
}

fn decode_hid_snapshot(dev: &HidDevice, api: &HidApi, report: &[u8]) -> Option<PadSnapshot> {
    match dev.kind() {
        HidKind::DualShock4 => decode_ds4_report(report),
        HidKind::DualSense => decode_dualsense_report(report),
        HidKind::SwitchPro => decode_switch_pro_report(report),
        HidKind::Generic => dev
            .parse_generic_report(api, report)
            .map(|(buttons, lx, ly)| PadSnapshot { buttons, lx, ly }),
    }
}

fn set_connected_family(
    bridge: &GamepadBridge,
    family: Option<ControllerFamily>,
    should_repaint: bool,
    ctx: &egui::Context,
) {
    let changed = match bridge.connected_family.lock() {
        Ok(mut g) => {
            if *g != family {
                *g = family;
                true
            } else {
                false
            }
        }
        Err(_) => false,
    };
    if changed && should_repaint {
        ctx.request_repaint();
    }
}

/// Spawns a zero-overhead multi-controller listener thread (XInput + Windows HID).
/// - No controller attached: sleeps `1.5 s` between probes (`~0%` CPU).
/// - Xbox pads use `xinput1_4.dll`; PlayStation DS4/DualSense, Switch Pro, and generic
///   USB/BT pads use dynamic `hid.dll` + `setupapi.dll` overlapped reads.
/// - Supports live remappable summon combo (`bridge.summon_mask`) and combo recording.
pub(crate) fn start_gamepad_thread(
    is_open_flag: Arc<AtomicBool>,
    is_vertical_flag: Arc<AtomicBool>,
    hwnd_raw: Arc<AtomicIsize>,
    bridge: GamepadBridge,
    ctx: egui::Context,
) {
    let _ = std::thread::Builder::new()
        .name("prismdeck-gamepad".to_string())
        .spawn(move || {
            let xinput = load_xinput();
            let hid_api = HidApi::load();
            if xinput.is_none() && hid_api.is_none() {
                return;
            }

            let mut prev_buttons: u16 = 0;
            let mut prev_chord = false;
            let mut peak_record_mask: u16 = 0;
            let mut last_nav = Instant::now();
            let mut active_xinput_slot: Option<u32> = None;
            let mut active_hid: Option<HidDevice> = None;
            let mut last_hid_snap = PadSnapshot::default();
            let mut was_recording = false;

            loop {
                if crate::win_utils::is_app_shutting_down() {
                    break;
                }
                let open = is_open_flag.load(Ordering::Relaxed);
                let vertical = is_vertical_flag.load(Ordering::Relaxed);
                let recording = bridge.recording_combo.load(Ordering::Relaxed);
                if recording && !was_recording {
                    peak_record_mask = 0;
                    bridge.preview_combo.store(0, Ordering::Relaxed);
                }
                was_recording = recording;

                let mut snap_opt: Option<(ControllerFamily, PadSnapshot)> = None;

                // 1. Prefer XInput for Xbox controllers (zero double-read).
                if let Some(get_state) = xinput {
                    let mut state = XInputState::default();
                    if let Some(slot) = active_xinput_slot {
                        if unsafe { get_state(slot, &mut state) } == ERROR_SUCCESS {
                            snap_opt = Some((
                                ControllerFamily::Xbox,
                                PadSnapshot {
                                    buttons: state.gamepad.buttons,
                                    lx: state.gamepad.thumb_lx,
                                    ly: state.gamepad.thumb_ly,
                                },
                            ));
                        } else {
                            active_xinput_slot = None;
                        }
                    } else if active_hid.is_none() {
                        for slot in 0..4u32 {
                            if unsafe { get_state(slot, &mut state) } == ERROR_SUCCESS {
                                active_xinput_slot = Some(slot);
                                snap_opt = Some((
                                    ControllerFamily::Xbox,
                                    PadSnapshot {
                                        buttons: state.gamepad.buttons,
                                        lx: state.gamepad.thumb_lx,
                                        ly: state.gamepad.thumb_ly,
                                    },
                                ));
                                break;
                            }
                        }
                    }
                }

                // 2. Otherwise probe PlayStation / Switch Pro / Generic HID via hid.dll.
                if snap_opt.is_none() {
                    if let Some(ref api) = hid_api {
                        if active_hid.is_none() {
                            active_hid = hid_gamepad::open_first_gamepad(api);
                            last_hid_snap = PadSnapshot::default();
                        }
                        if let Some(ref mut dev) = active_hid {
                            let wait_ms = if open || recording { 20 } else { 45 };
                            match dev.poll_report(api, wait_ms) {
                                Ok(Some(report)) => {
                                    if let Some(decoded) = decode_hid_snapshot(dev, api, &report) {
                                        last_hid_snap = decoded;
                                    }
                                    snap_opt = Some((family_from_hid(dev.kind()), last_hid_snap));
                                }
                                Ok(None) => {
                                    snap_opt = Some((family_from_hid(dev.kind()), last_hid_snap));
                                }
                                Err(()) => {
                                    active_hid = None;
                                    last_hid_snap = PadSnapshot::default();
                                }
                            }
                        }
                    }
                }

                let visible = open && crate::win_utils::is_window_visible(hwnd_raw.load(Ordering::Relaxed));
                let Some((family, snap)) = snap_opt else {
                    set_connected_family(&bridge, None, visible, &ctx);
                    prev_buttons = 0;
                    prev_chord = false;
                    peak_record_mask = 0;
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                };

                set_connected_family(&bridge, Some(family), visible, &ctx);

                let btn = snap.buttons;
                let pressed = btn & !prev_buttons;
                prev_buttons = btn;

                // Combo recorder mode: accumulate held bindable buttons; save once all are released.
                if recording {
                    let bindable: u16 = BINDABLE_BUTTONS.iter().copied().fold(0u16, |a, b| a | b);
                    let cur = btn & bindable;
                    if cur != 0 {
                        let next_peak = peak_record_mask | cur;
                        if next_peak != peak_record_mask {
                            peak_record_mask = next_peak;
                            bridge.preview_combo.store(peak_record_mask, Ordering::Relaxed);
                            if crate::win_utils::is_window_visible(hwnd_raw.load(Ordering::Relaxed)) {
                                ctx.request_repaint();
                            }
                        }
                    } else if peak_record_mask.count_ones() >= 2 {
                        let final_mask = sanitize_combo_mask(peak_record_mask);
                        bridge.summon_mask.store(final_mask, Ordering::Relaxed);
                        bridge.recording_combo.store(false, Ordering::Relaxed);
                        bridge.preview_combo.store(0, Ordering::Relaxed);
                        if let Ok(mut g) = bridge.captured_combo.lock() {
                            *g = Some(final_mask);
                        }
                        peak_record_mask = 0;
                        if crate::win_utils::is_window_visible(hwnd_raw.load(Ordering::Relaxed)) {
                            ctx.request_repaint();
                        }
                    }
                    prev_chord = false;
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }

                let target_mask = sanitize_combo_mask(bridge.summon_mask.load(Ordering::Relaxed));
                let chord = (btn & target_mask) == target_mask;
                let chord_fire = chord && !prev_chord;
                prev_chord = chord;

                let mut emit: Vec<GamepadAction> = Vec::new();
                if chord_fire {
                    emit.push(GamepadAction::Toggle);
                } else if open {
                    let nav_prev_edge = (pressed & (BTN_DPAD_UP | BTN_DPAD_LEFT)) != 0;
                    let nav_next_edge = (pressed & (BTN_DPAD_DOWN | BTN_DPAD_RIGHT)) != 0;

                    let stick_axis = if vertical {
                        -i32::from(snap.ly)
                    } else {
                        i32::from(snap.lx)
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
                    if (pressed & BTN_SOUTH) != 0 {
                        emit.push(GamepadAction::Launch);
                    }
                    if (pressed & BTN_EAST) != 0 {
                        emit.push(GamepadAction::Close);
                    }
                    if (pressed & BTN_NORTH) != 0 {
                        emit.push(GamepadAction::Roulette);
                    }
                    // LB / RB switch Dock Profiles while open (only when not part of summon chord)
                    if !chord {
                        if (pressed & BTN_LB) != 0 && (btn & BTN_RB) == 0 {
                            emit.push(GamepadAction::PrevProfile);
                        } else if (pressed & BTN_RB) != 0 && (btn & BTN_LB) == 0 {
                            emit.push(GamepadAction::NextProfile);
                        }
                    }
                }

                if !emit.is_empty() {
                    let has_toggle = emit.contains(&GamepadAction::Toggle);
                    if let Ok(mut q) = bridge.queue.lock() {
                        q.extend(emit);
                    }
                    let hw = hwnd_raw.load(Ordering::Relaxed);
                    if has_toggle {
                        if hw != 0 {
                            crate::win_utils::show_window_after_capture(hw);
                        }
                        ctx.request_repaint();
                    } else if open && crate::win_utils::is_window_visible(hw) {
                        ctx.request_repaint();
                    }
                }

                if active_xinput_slot.is_some() {
                    std::thread::sleep(Duration::from_millis(if open { 25 } else { 60 }));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ds4_usb_and_bluetooth() {
        let mut usb = [0u8; 10];
        usb[0] = 0x01;
        usb[1] = 255; // right
        usb[2] = 0;   // up
        usb[5] = 0x20 | 0x02; // Cross + dpad right
        usb[6] = 0x01 | 0x02 | 0x10; // L1 + R1 + Share
        let s = decode_ds4_report(&usb);
        assert!(s.is_some());
        if let Some(st) = s {
            assert_eq!(st.buttons & (BTN_SOUTH | BTN_DPAD_RIGHT | BTN_LB | BTN_RB | BTN_SELECT), BTN_SOUTH | BTN_DPAD_RIGHT | BTN_LB | BTN_RB | BTN_SELECT);
            assert!(st.lx > 20_000);
            assert!(st.ly > 20_000);
        }

        let mut bt = [0u8; 12];
        bt[0] = 0x11;
        bt[7] = 0x40; // Circle
        bt[8] = 0x20; // Options
        let sb = decode_ds4_report(&bt);
        assert!(sb.is_some());
        if let Some(st) = sb {
            assert_eq!(st.buttons & (BTN_EAST | BTN_START), BTN_EAST | BTN_START);
        }
    }

    #[test]
    fn decodes_dualsense_usb_and_bluetooth() {
        let mut usb = [0u8; 12];
        usb[0] = 0x01;
        usb[8] = 0x80 | 0x04; // Triangle + dpad down
        usb[9] = 0x01 | 0x02 | 0x10; // L1 + R1 + Create
        let su = decode_dualsense_report(&usb);
        assert!(su.is_some());
        if let Some(st) = su {
            assert_eq!(st.buttons & (BTN_NORTH | BTN_DPAD_DOWN | BTN_LB | BTN_RB | BTN_SELECT), BTN_NORTH | BTN_DPAD_DOWN | BTN_LB | BTN_RB | BTN_SELECT);
        }

        let mut bt = [0u8; 14];
        bt[0] = 0x31;
        bt[9] = 0x20; // Cross
        bt[10] = 0x02 | 0x20; // R1 + Options
        let sb = decode_dualsense_report(&bt);
        assert!(sb.is_some());
        if let Some(st) = sb {
            assert_eq!(st.buttons & (BTN_SOUTH | BTN_RB | BTN_START), BTN_SOUTH | BTN_RB | BTN_START);
        }
    }

    #[test]
    fn decodes_switch_pro_full_and_simple() {
        let mut full = [0u8; 12];
        full[0] = 0x30;
        full[3] = 0x04 | 0x40; // B (confirm) + R
        full[4] = 0x01;        // Minus
        full[5] = 0x02 | 0x40; // D-pad Up + L
        full[6] = 0x00;        // stick centered-ish
        full[7] = 0x08;
        full[8] = 0x80;
        let sf = decode_switch_pro_report(&full);
        assert!(sf.is_some());
        if let Some(st) = sf {
            assert_eq!(st.buttons & (BTN_SOUTH | BTN_LB | BTN_RB | BTN_SELECT | BTN_DPAD_UP), BTN_SOUTH | BTN_LB | BTN_RB | BTN_SELECT | BTN_DPAD_UP);
        }

        let simple = [0x3F, 0x02 | 0x10, 0x02, 0x06]; // A (close) + L + Plus + dpad left
        let ss = decode_switch_pro_report(&simple);
        assert!(ss.is_some());
        if let Some(st) = ss {
            assert_eq!(st.buttons & (BTN_EAST | BTN_LB | BTN_START | BTN_DPAD_LEFT), BTN_EAST | BTN_LB | BTN_START | BTN_DPAD_LEFT);
        }
    }

    #[test]
    fn formats_combos_per_family_and_sanitizes() {
        let def = crate::storage::DEFAULT_GAMEPAD_SUMMON_MASK;
        assert_eq!(ControllerFamily::Xbox.format_combo(def), "LB+RB+View");
        assert_eq!(ControllerFamily::PlayStation.format_combo(def), "L1+R1+Create");
        assert_eq!(ControllerFamily::SwitchPro.format_combo(def), "L+R+Minus");
        assert_eq!(ControllerFamily::Generic.format_combo(def), "L1+R1+Select");
        // Single-button mask falls back to default 3-button combo
        assert_eq!(sanitize_combo_mask(BTN_SOUTH), def);
        assert_eq!(sanitize_combo_mask(BTN_LB | BTN_RB), BTN_LB | BTN_RB);
    }
}
