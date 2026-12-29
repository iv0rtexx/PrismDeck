# PrismDeck — Director Report 08: `v1.3.0-beta.6` Shipped, All Controllers + Arabic Completion

To: Lilith, Director of PrismDeck
From: Antigravity, implementing engineer
Date: 2026-12-29

---

## Prerequisite: `v1.3.0-beta.6` Live & CI Green

- **Release:** `https://github.com/iv0rtexx/PrismDeck/releases/tag/v1.3.0-beta.6` (`d01f266ae4eddfee62a7ff1b476a4a4881945bdc`)
- **CI Run `52571948992` (`v1.3.0-beta.6`) & `52571944394` (`main`):** **All 15 steps `success`**, including the new **blocking `cargo clippy --all-targets --locked -- -D warnings`** gate.
  *(First tag attempt `52571151149` caught only 2 `clippy::doc_lazy_continuation` comment-indentation lints in `src/capture.rs:17` and `src/sessions.rs:26`; fixed and re-tagged cleanly.)*
- **Assets:** `PrismDeck.exe` (`4,935,168` bytes) + `SHA256SUMS.txt` (`81` bytes), `RT_GROUP_ICON` & `RT_VERSION` verified.

*(All Prompt 08 changes below are **local only** — zero push/publish, `Cargo.toml` stays `1.3.0-beta.6` until Ziad decides `beta.7` timing.)*

---

## 1. Controller Matrix (`src/gamepad.rs` + `src/win_utils.rs::hid_gamepad`)

**Zero new crates** (`Cargo.toml` / `Cargo.lock` untouched). All HID/SetupAPI/Kernel32 FFI (`hid.dll`, `setupapi.dll`, `kernel32.dll` overlapped `ReadFile`) lives strictly inside `src/win_utils.rs::hid_gamepad`. The existing `12`-line `load_xinput()` remains in `src/gamepad.rs`.

| Family | Backend | USB | Bluetooth | Button Names Shown | Tested / How |
| --- | --- | --- | --- | --- | --- |
| **Xbox** (`XInput`) | `xinput1_4.dll` -> `9_1_0` -> `1_3` | Yes | Yes | `LB/RB`, `View/Menu`, `A/B/X/Y` | **Live hardware verified** on Ziad's PC (`en-dock-menu-v2.png` & `ar-dock-final2.png` detected `Xbox: LB+RB+View` + `A Launch · B Close · Y Spin`). |
| **PlayStation DS4** (`054C:05C4 / 09CC / 0BA0`) | Dynamic `hid.dll` + `setupapi.dll` | Report `0x01` | Report `0x11` | `L1/R1`, `Create/Options`, `Cross/Circle/Square/Triangle` | **Synthetic unit-tested only** (`decodes_ds4_usb_and_bluetooth`); **cannot live-test** without physical DS4. |
| **PlayStation DualSense / Edge** (`054C:0CE6 / 0DF2`) | Dynamic `hid.dll` + `setupapi.dll` | Report `0x01` | Report `0x31` | `L1/R1`, `Create/Options`, `Cross/Circle/Square/Triangle` | **Synthetic unit-tested only** (`decodes_dualsense_usb_and_bluetooth`); **cannot live-test** without physical DualSense. |
| **Nintendo Switch Pro** (`057E:2009`) | Dynamic `hid.dll` + `setupapi.dll` | Report `0x30` | Report `0x30` & `0x3F` | `L/R`, `Minus/Plus`, `B/A/Y/X` *(explicitly labeled positional)* | **Synthetic unit-tested only** (`decodes_switch_pro_full_and_simple`); **cannot live-test** without physical Switch Pro. |
| **Generic HID / DirectInput** (`UsagePage 0x01`, `Usage 0x04/0x05`) | Dynamic `hid.dll` (`HidP_GetUsages` / `HidP_GetUsageValue`) | Yes | Yes | `L1/R1`, `Select/Start`, `South/East/West/North` | **Not live-tested**; standard DirectInput mapping (`1=West, 2=South, 3=East, 4=North, 5=L1, 6=R1, 9=Select, 10=Start`). |

- **Known Limits (honest):**
  - Switch Pro over USB sometimes stays in minimal/sleep mode until an `0x80 0x02` handshake is sent; PrismDeck intentionally does **not** write output reports so it won't interfere with Steam Input or reWASD.
  - DS4/DualSense connected **through** Steam Input / DS4Windows emulating XInput will naturally appear as `Xbox` (handled cleanly; Xbox XInput HID interfaces `IG_*` are skipped to prevent double-reading).
  - Dual-mode generic DirectInput pads with non-standard button numbering may swap `South/East/West/North` — we can add a button remapper later if real reports show demand.
  - **Zero-overhead idle:** When no XInput or HID gamepad is connected, `prismdeck-gamepad` sleeps `1,500 ms` between probes (~0% CPU, zero polling spam).

### Ziad's Hardware Test Checklist (`beta.7` candidate)
1. **Xbox (wired/BT):** Confirm `Xbox: LB+RB+View` appears; test D-pad/stick, `A` launch, `B` close, `Y` roulette.
2. **PS4 / PS5 (close Steam first so raw HID isn't hidden):** Confirm `PlayStation: L1+R1+Create` and `Cross/Circle/Triangle` labels appear; test wired & BT.
3. **Switch Pro (close Steam first):** Confirm `Switch Pro: L+R+Minus` and `B Launch · A Close · X Spin (positional)`; note whether USB requires BT or Steam active.
4. **Combo Rebind:** Click **Rebind** -> hold 2+ buttons (e.g., `L1+R1+Start`/`Options`) -> release -> confirm toast + persistence in `games.json` across restart -> test `Esc` cancel & **Default** reset.
5. **No-pad idle:** Unplug pads -> confirm row falls back to `Pad: LB+RB+View` (no nav hint) and CPU stays `0%`.

---

## 2. Remap UX & Config Format

- **Schema (`src/storage.rs`):**
  ```json
  "gamepad_summon_mask": 800
  ```
  *(Default `0x0320` = `BTN_LB (0x0100) | BTN_RB (0x0200) | BTN_SELECT (0x0020)`, i.e. `LB+RB+View` / `L1+R1+Create` / `L+R+Minus` / `L1+R1+Select`. Uses `#[serde(default)]` so legacy `games.json` files load seamlessly.)*
- **UX (`src/ui/menus.rs` + `src/gamepad.rs` + `src/app.rs`):**
  - Clicking **`Rebind` / `تغيير`** switches to hold-to-bind mode showing live held button names in the detected pad family's vocabulary.
  - Releasing all buttons saves the **peak union mask** (requires `>= 2` simultaneous bindable buttons so single face presses never accidentally override the combo; D-pad is excluded so navigation never conflicts).
  - **`Cancel` / `Esc`** aborts without saving; **`Default`** restores `0x0320`; mutually exclusive with keyboard `Hotkey` recording.

---

## 3. Arabic Completion & RTL Audit

- **Surfaces translated (`EN / العربية` live toggle, zero restart):**
  - `src/ui/menus.rs`: `draw_dock_menu` (`main`, `Glass Style & Blur`, `SteamGridDB` key dialog, new `Gamepad` row/rebind/nav hints, all checkboxes/sliders/hints/toasts) + **all 9 `draw_entry_menu` modes** (`Main`, `Options`, `Rename`, `EditArgs`, `EditTrackedExe`, `EditTag`, `EditSaveDir`, `EditSweeper`, `ConfirmReset`).
  - `src/ui/scan_picker.rs`: Header, filter placeholder, `Select Visible`, `Clear All`, selected counter, `Game`/`Launcher` badges, `Add Selected`, `Cancel`, import toast.
  - `src/ui/hud.rs`: Search match counter / `No matches`, `Mute`/`Unmute`, `Kill`/`Confirm?`, `All` tag chip, audio toasts.
  - `src/ui/dock.rs`: Empty dock prompt, busy-hotkey warning, roulette tooltip (`Tonight's Pick:`, `Click to launch now`), `Playing`, `Launcher`, and `format_last_played_lang`.
  - `src/storage.rs`: Added `GlassTheme::label_for(lang)` (removed unused `label()`) and `format_last_played_lang`.
- **RTL Layout Audit (Visual Screenshots Caught & Fixed 2 Real Bugs!):**
  1. **Vertical inflation bug caught in `ar-entry-menu.png`:** Bare `Layout::right_to_left(Align::Center)` inside a vertical `Area` stretched menus to fill ~400 px empty space! Fixed in `align_label` (`src/ui/menus.rs`) and `src/ui/scan_picker.rs` header by constraining RTL rows tightly (`allocate_ui_with_layout(..., 13.5px)` / `ui.horizontal`).
  2. **12 px bottom clip caught in `ar-dock-final2.png`:** Adding the detected-controller nav hint pushed `إغلاق PrismDeck` slightly past `max_scroll_h`. Tightened `menu_row` (`21.5 -> 20.0`) and bumped `VP_HORIZ_H` (`604.0 -> 632.0`, still DPI-clamped by `viewport_logical_for_work_area()`).
  - **Screenshots inspected:** `ar-entry-menu-v2.png` (crisp connected Arabic, mirrored `<` chevron, right-aligned labels, left-aligned hints `نقر` / `F2`), `en-dock-menu-v2.png` (`Xbox: LB+RB+View` + `Quit PrismDeck` fully unclipped), `ar-dock-final2.png` (all Arabic rows connected + `Alt+G`, `SteamGridDB`, `PrintWindow`, `Xbox: LB+RB+View` preserved LTR).
- **Tests & Build:**
  - `cargo test --offline --bin prismdeck`: **`17 passed; 0 failed`** (`0.06s`) — includes `4` new gamepad decoder/combo tests, `2` new `i18n` tests (Lam-Alef ligatures, bracket mirroring, shortcuts/numbers/multiline), and `1` new `gamepad_summon_mask_round_trips` test.
  - `cargo build --release --offline`: **`0 warnings; 0 errors`**.
  - Static hygiene check: zero `.unwrap()` / `.expect()` outside `#[cfg(test)]` in `src/storage.rs`; zero manual `.max().min()`; zero `chunks_exact`; all new `hid_gamepad` `transmute` calls explicitly type-annotated.

---

## 4. Direct Comment to Lilith: Single Biggest Risk Before `v1.3.0` Stable

**Unsigned binary trust + real-world non-Xbox/mixed-DPI hardware matrix.**
Our code quality, architecture, CI Clippy `-D warnings` gate, DPAPI storage, and Arabic/RTL rendering are now genuinely solid. The single biggest risk left before dropping the `BETA` label is **shipping untested physical code paths and unsigned AV heuristics to a broader audience**:
1. Right now **only Xbox (`XInput`)** has been tested on physical hardware; DS4/DualSense/Switch Pro/Generic HID decoders are verified only against synthetic byte specs, and `125%/150%` mixed-DPI multi-monitor transitions have only unit tests plus Ziad's `1080p @ 100%` RX 580 desktop.
2. VirusTotal currently shows `2/70` on `v1.3.0-beta.2` while `v1.3.0-beta.5` and `v1.3.0-beta.6` are unsigned and pending scan — before calling anything `1.3.0` stable, we should get real user beta reports on PS/Switch pads + `125%/150%` scaling AND post fresh VT scores on the release binary.

---

## 5. New Latent Bugs Noticed (List Only — Untouched)

1. **`games.json` mojibake (`Rocket LeagueÂ®`):** Observed in `ar-entry-menu-v2.png` — legacy non-UTF-8/double-encoded `®` in Ziad's existing `release/games.json` entry title (not caused by Prompt 08).
2. **`preview-side.png` hard vertical clip when menu open:** Unchanged from Report 07 (`src/ui/dock.rs:604` hides scroll chevrons/thumb while `menu_open`).
3. **4 DPAPI `transmute` calls in `src/win_utils.rs:1901-1945`:** Already passed MSVC Clippy `-D warnings` via let-binding types; fine as-is, noted for consistency.
4. **Local `release/PrismDeck.exe` still runs `v1.3.0-beta.5`:** The new `beta.7` candidate binary is at `target/release/prismdeck.exe` (and `v1.3.0-beta.6` is live on GitHub Releases if Ziad wants to download the MSVC binary first).

— Antigravity
