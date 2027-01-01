//! Liquid Glass system tiles (Clock/Date, CPU %, RAM %, GPU %, Network Up/Down).
//!
//! # Zero-Idle Guarantee
//! `TileMonitor::poll_if_due()` is called strictly from `PrismDeckApp::update()` while the
//! dock is visible (`is_open && opacity > 0.1`). Zero background threads or timers run when
//! the dock is hidden (`SW_HIDE`), preserving ~0.0% hidden CPU/GPU.
//!
//! # Privilege & Dependency Hygiene
//! Uses standard Win32 user-mode APIs only (`GetLocalTime`, `GetSystemTimes`,
//! `GlobalMemoryStatusEx`, `iphlpapi.dll!GetIfTable2`, and `pdh.dll` GPU Engine counters via
//! `LOAD_LIBRARY_SEARCH_SYSTEM32`). GPU temperature is intentionally omitted because reading
//! hardware thermal sensors reliably on Windows requires vendor kernel drivers or admin rights.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlassTilesConfig {
    #[serde(default = "default_true")]
    pub show_clock: bool,
    #[serde(default)]
    pub show_cpu: bool,
    #[serde(default)]
    pub show_ram: bool,
    #[serde(default)]
    pub show_gpu: bool,
    #[serde(default)]
    pub show_net: bool,
}

fn default_true() -> bool {
    true
}

impl Default for GlassTilesConfig {
    fn default() -> Self {
        Self {
            show_clock: true,
            show_cpu: false,
            show_ram: false,
            show_gpu: false,
            show_net: false,
        }
    }
}

impl GlassTilesConfig {
    pub fn any_enabled(&self) -> bool {
        self.show_clock || self.show_cpu || self.show_ram || self.show_gpu || self.show_net
    }

    pub fn any_metric_enabled(&self) -> bool {
        self.show_cpu || self.show_ram || self.show_gpu || self.show_net
    }
}

#[derive(Debug, Clone, Default)]
pub struct TileSnapshot {
    pub time_text: String,
    pub date_text: String,
    pub cpu_pct: Option<f32>,
    pub ram_pct: Option<f32>,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_pct: Option<f32>,
    pub net_down_bps: f64,
    pub net_up_bps: f64,
    pub net_ready: bool,
}

pub struct TileMonitor {
    pub snapshot: TileSnapshot,
    last_poll: Option<Instant>,
    prev_cpu: Option<(u64, u64, u64)>,
    prev_net: Option<(u64, u64, Instant)>,
    pdh_gpu: Option<PdhGpuSampler>,
    pdh_attempted: bool,
}

impl Default for TileMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl TileMonitor {
    pub fn new() -> Self {
        Self {
            snapshot: TileSnapshot::default(),
            last_poll: None,
            prev_cpu: None,
            prev_net: None,
            pdh_gpu: None,
            pdh_attempted: false,
        }
    }

    /// Clears rate-delta baselines when the dock hides so the next open starts fresh
    /// without averaging across hours of sleep.
    pub fn on_dock_hidden(&mut self) {
        self.last_poll = None;
        self.prev_cpu = None;
        self.prev_net = None;
    }

    /// Polls enabled tiles at most once per second while the dock is visible.
    /// Returns the delay until the next tile refresh is needed.
    pub fn poll_if_due(&mut self, cfg: &GlassTilesConfig, is_arabic: bool) -> Option<Duration> {
        if !cfg.any_enabled() {
            return None;
        }
        let interval = if cfg.any_metric_enabled() {
            Duration::from_secs(1)
        } else {
            // Clock-only mode updates every 5s (keeps minute transition accurate with minimal wakes)
            Duration::from_secs(5)
        };
        let now = Instant::now();
        if let Some(last) = self.last_poll {
            let elapsed = now.saturating_duration_since(last);
            if elapsed < interval {
                return Some(interval.saturating_sub(elapsed));
            }
        }
        self.last_poll = Some(now);

        if cfg.show_clock {
            let (t, d) = read_local_clock(is_arabic);
            self.snapshot.time_text = t;
            self.snapshot.date_text = d;
        }
        if cfg.show_cpu {
            if let Some(cur) = read_system_cpu_times() {
                if let Some(prev) = self.prev_cpu {
                    self.snapshot.cpu_pct = Some(compute_cpu_percent(prev, cur));
                }
                self.prev_cpu = Some(cur);
            }
        } else {
            self.prev_cpu = None;
            self.snapshot.cpu_pct = None;
        }
        if cfg.show_ram {
            if let Some((pct, used_gb, total_gb)) = read_memory_usage() {
                self.snapshot.ram_pct = Some(pct);
                self.snapshot.ram_used_gb = used_gb;
                self.snapshot.ram_total_gb = total_gb;
            }
        } else {
            self.snapshot.ram_pct = None;
        }
        if cfg.show_gpu {
            if !self.pdh_attempted {
                self.pdh_attempted = true;
                self.pdh_gpu = PdhGpuSampler::new();
            }
            self.snapshot.gpu_pct = self.pdh_gpu.as_mut().and_then(|s| s.sample());
        } else {
            self.snapshot.gpu_pct = None;
        }
        if cfg.show_net {
            if let Some((rx, tx)) = read_network_octets() {
                if let Some((prx, ptx, prev_t)) = self.prev_net {
                    let dt = now.saturating_duration_since(prev_t).as_secs_f64();
                    if dt >= 0.25 {
                        self.snapshot.net_down_bps = rx.saturating_sub(prx) as f64 / dt;
                        self.snapshot.net_up_bps = tx.saturating_sub(ptx) as f64 / dt;
                        self.snapshot.net_ready = true;
                    }
                }
                self.prev_net = Some((rx, tx, now));
            }
        } else {
            self.prev_net = None;
            self.snapshot.net_ready = false;
        }

        Some(interval)
    }
}

pub fn compute_cpu_percent(prev: (u64, u64, u64), cur: (u64, u64, u64)) -> f32 {
    let d_idle = cur.0.saturating_sub(prev.0);
    let d_kernel = cur.1.saturating_sub(prev.1);
    let d_user = cur.2.saturating_sub(prev.2);
    // Win32 GetSystemTimes kernel time includes idle time
    let total = d_kernel.saturating_add(d_user);
    if total == 0 {
        return 0.0;
    }
    let busy = total.saturating_sub(d_idle);
    ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

pub fn format_net_rate(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0K".to_string();
    }
    let kbps = bytes_per_sec / 1024.0;
    if kbps < 1000.0 {
        format!("{:.0}K", kbps.round())
    } else {
        let mbps = kbps / 1024.0;
        if mbps < 10.0 {
            format!("{mbps:.1}M")
        } else {
            format!("{:.0}M", mbps.round())
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct SystemTimeWin {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTimeWin {
    low: u32,
    high: u32,
}

impl FileTimeWin {
    fn as_u64(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
    fn GetSystemTimes(
        lp_idle_time: *mut FileTimeWin,
        lp_kernel_time: *mut FileTimeWin,
        lp_user_time: *mut FileTimeWin,
    ) -> i32;
    fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
}

pub fn read_local_clock(is_arabic: bool) -> (String, String) {
    let mut st = SystemTimeWin::default();
    unsafe {
        GetLocalTime(&mut st);
    }
    let h24 = st.hour % 24;
    let suffix = if h24 >= 12 { "PM" } else { "AM" };
    let h12 = match h24 % 12 {
        0 => 12,
        n => n,
    };
    let time = format!("{h12}:{:02} {suffix}", st.minute % 60);
    const MONTHS_EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    const MONTHS_AR: [&str; 12] = [
        "يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر",
        "أكتوبر", "نوفمبر", "ديسمبر",
    ];
    let m_idx = st.month.saturating_sub(1).min(11) as usize;
    let date = if is_arabic {
        format!("{} {}", st.day, MONTHS_AR[m_idx])
    } else {
        format!("{} {}", MONTHS_EN[m_idx], st.day)
    };
    (time, date)
}

pub fn read_system_cpu_times() -> Option<(u64, u64, u64)> {
    let mut idle = FileTimeWin::default();
    let mut kernel = FileTimeWin::default();
    let mut user = FileTimeWin::default();
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok != 0 {
        Some((idle.as_u64(), kernel.as_u64(), user.as_u64()))
    } else {
        None
    }
}

pub fn read_memory_usage() -> Option<(f32, f32, f32)> {
    let mut ms = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms) };
    if ok == 0 || ms.total_phys == 0 {
        return None;
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total_gb = (ms.total_phys as f64 / gb) as f32;
    let used_gb = (ms.total_phys.saturating_sub(ms.avail_phys) as f64 / gb) as f32;
    Some((ms.memory_load as f32, used_gb, total_gb))
}

/// Reads total received/transmitted bytes across active non-loopback network interfaces
/// via `iphlpapi.dll!GetIfTable2` (loaded strictly from System32). Zero admin rights required.
pub fn read_network_octets() -> Option<(u64, u64)> {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::GetProcAddress;

    // Minimal ABI-accurate prefix of MIB_IF_ROW2 (Windows Vista+ x64/x86).
    // Instead of risking struct-size mismatch across SDK revisions, we use the stable
    // Win32 `GetIfTable` (MIB_IFROW, fixed 860 bytes since Windows 2000) for fast,
    // zero-UB byte counters on standard interfaces.
    const MAX_INTERFACE_NAME_LEN: usize = 256;
    const MAXLEN_PHYSADDR: usize = 8;
    const MAXLEN_IFDESCR: usize = 256;
    const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
    const IF_OPER_STATUS_OPERATIONAL: u32 = 5;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MibIfRow {
        wsz_name: [u16; MAX_INTERFACE_NAME_LEN],
        dw_index: u32,
        dw_type: u32,
        dw_mtu: u32,
        dw_speed: u32,
        dw_phys_addr_len: u32,
        b_phys_addr: [u8; MAXLEN_PHYSADDR],
        dw_admin_status: u32,
        dw_oper_status: u32,
        dw_last_change: u32,
        dw_in_octets: u32,
        dw_in_ucast_pkts: u32,
        dw_in_nucast_pkts: u32,
        dw_in_discards: u32,
        dw_in_errors: u32,
        dw_in_unknown_protos: u32,
        dw_out_octets: u32,
        dw_out_ucast_pkts: u32,
        dw_out_nucast_pkts: u32,
        dw_out_discards: u32,
        dw_out_errors: u32,
        dw_out_qlen: u32,
        dw_descr_len: u32,
        b_descr: [u8; MAXLEN_IFDESCR],
    }

    type FarProc = unsafe extern "system" fn() -> isize;
    type GetIfTableFn = unsafe extern "system" fn(*mut u8, *mut u32, i32) -> u32;

    let lib = crate::win_utils::load_system_library(w!("iphlpapi.dll"))?;
    let proc = unsafe { GetProcAddress(lib, s!("GetIfTable")) }?;
    let get_if_table: GetIfTableFn = unsafe { std::mem::transmute::<FarProc, GetIfTableFn>(proc) };

    let mut size: u32 = 0;
    let rc1 = unsafe { get_if_table(std::ptr::null_mut(), &mut size, 0) };
    if size == 0 || (rc1 != 122 && rc1 != 0) {
        return None;
    }
    let mut buf = vec![0u8; size as usize + 64];
    let rc2 = unsafe { get_if_table(buf.as_mut_ptr(), &mut size, 0) };
    if rc2 != 0 || buf.len() < 4 {
        return None;
    }

    let num_entries = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let row_size = std::mem::size_of::<MibIfRow>();
    let mut rx_total: u64 = 0;
    let mut tx_total: u64 = 0;
    for i in 0..num_entries {
        let off = 4 + i * row_size;
        if off + row_size > buf.len() {
            break;
        }
        let row: MibIfRow = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off).cast()) };
        if row.dw_type == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        if row.dw_oper_status != IF_OPER_STATUS_OPERATIONAL {
            continue;
        }
        rx_total = rx_total.saturating_add(u64::from(row.dw_in_octets));
        tx_total = tx_total.saturating_add(u64::from(row.dw_out_octets));
    }
    Some((rx_total, tx_total))
}

/// Optional Windows 10/11 PDH GPU Engine utilization sampler (`pdh.dll` from System32).
/// Zero drivers, zero admin privileges; gracefully returns `None` if unavailable.
pub(crate) struct PdhGpuSampler {
    query: isize,
    counter: isize,
    collect_fn: unsafe extern "system" fn(isize) -> u32,
    get_array_fn: unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut u8) -> u32,
    close_fn: unsafe extern "system" fn(isize) -> u32,
    primed: bool,
}

#[repr(C)]
struct PdhFmtCounterValueDouble {
    c_status: u32,
    _pad: u32,
    double_value: f64,
}

#[repr(C)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValueDouble,
}

impl PdhGpuSampler {
    pub(crate) fn new() -> Option<Self> {
        use windows::core::{s, w};
        use windows::Win32::System::LibraryLoader::GetProcAddress;

        type FarProc = unsafe extern "system" fn() -> isize;
        type OpenQueryFn = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
        type AddEnglishCounterFn =
            unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
        type CollectFn = unsafe extern "system" fn(isize) -> u32;
        type GetArrayFn =
            unsafe extern "system" fn(isize, u32, *mut u32, *mut u32, *mut u8) -> u32;
        type CloseFn = unsafe extern "system" fn(isize) -> u32;

        let lib = crate::win_utils::load_system_library(w!("pdh.dll"))?;
        unsafe {
            let open_fn: OpenQueryFn =
                std::mem::transmute::<FarProc, OpenQueryFn>(GetProcAddress(lib, s!("PdhOpenQueryW"))?);
            let add_fn: AddEnglishCounterFn = std::mem::transmute::<FarProc, AddEnglishCounterFn>(
                GetProcAddress(lib, s!("PdhAddEnglishCounterW"))?,
            );
            let collect_fn: CollectFn = std::mem::transmute::<FarProc, CollectFn>(
                GetProcAddress(lib, s!("PdhCollectQueryData"))?,
            );
            let get_array_fn: GetArrayFn = std::mem::transmute::<FarProc, GetArrayFn>(
                GetProcAddress(lib, s!("PdhGetFormattedCounterArrayW"))?,
            );
            let close_fn: CloseFn = std::mem::transmute::<FarProc, CloseFn>(
                GetProcAddress(lib, s!("PdhCloseQuery"))?,
            );

            let mut query: isize = 0;
            if open_fn(std::ptr::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }
            let path: Vec<u16> = "\\GPU Engine(*engtype_3D)\\Utilization Percentage\0"
                .encode_utf16()
                .collect();
            let mut counter: isize = 0;
            if add_fn(query, path.as_ptr(), 0, &mut counter) != 0 || counter == 0 {
                let _ = close_fn(query);
                return None;
            }
            let _ = collect_fn(query);
            Some(Self {
                query,
                counter,
                collect_fn,
                get_array_fn,
                close_fn,
                primed: true,
            })
        }
    }

    pub(crate) fn sample(&mut self) -> Option<f32> {
        const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
        const PDH_MORE_DATA: u32 = 0x8000_07D2;
        if !self.primed {
            self.primed = true;
            unsafe {
                let _ = (self.collect_fn)(self.query);
            }
            return None;
        }
        unsafe {
            if (self.collect_fn)(self.query) != 0 {
                return None;
            }
            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let rc1 = (self.get_array_fn)(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                std::ptr::null_mut(),
            );
            if rc1 != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return Some(0.0);
            }
            let mut buf = vec![0u8; buf_size as usize + 64];
            let rc2 = (self.get_array_fn)(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                buf.as_mut_ptr(),
            );
            if rc2 != 0 {
                return None;
            }
            let item_sz = std::mem::size_of::<PdhFmtCounterValueItemW>();
            let mut sum = 0.0_f64;
            for i in 0..(item_count as usize) {
                let off = i * item_sz;
                if off + item_sz > buf.len() {
                    break;
                }
                let item: PdhFmtCounterValueItemW =
                    std::ptr::read_unaligned(buf.as_ptr().add(off).cast());
                if item.fmt_value.c_status == 0 && item.fmt_value.double_value.is_finite() {
                    sum += item.fmt_value.double_value.max(0.0);
                }
            }
            Some(sum.clamp(0.0, 100.0) as f32)
        }
    }
}

impl Drop for PdhGpuSampler {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = (self.close_fn)(self.query);
            }
            self.query = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_defaults_have_only_clock_enabled() {
        let cfg = GlassTilesConfig::default();
        assert!(cfg.show_clock);
        assert!(!cfg.show_cpu);
        assert!(!cfg.show_ram);
        assert!(!cfg.show_gpu);
        assert!(!cfg.show_net);
        assert!(cfg.any_enabled());
        assert!(!cfg.any_metric_enabled());
    }

    #[test]
    fn cpu_delta_and_network_formatting_are_accurate() {
        assert!((compute_cpu_percent((100, 200, 100), (150, 300, 200)) - 75.0).abs() < 0.01);
        assert_eq!(compute_cpu_percent((10, 10, 0), (10, 10, 0)), 0.0);
        assert_eq!(format_net_rate(0.0), "0K");
        assert_eq!(format_net_rate(512.0 * 1024.0), "512K");
        assert_eq!(format_net_rate(2.4 * 1024.0 * 1024.0), "2.4M");
        assert_eq!(format_net_rate(25.0 * 1024.0 * 1024.0), "25M");
    }

    #[test]
    fn live_win32_tile_samplers_return_valid_values() {
        let (t, d) = read_local_clock(false);
        assert!(t.ends_with(" AM") || t.ends_with(" PM"), "expected 12h AM/PM format, got {t}");
        assert!((7..=8).contains(&t.len()), "unexpected 12h clock length: {t}");
        assert!(!d.is_empty());
        let (_ta, da) = read_local_clock(true);
        assert!(!da.is_empty());

        assert!(read_system_cpu_times().is_some());
        let (pct, used, total) = read_memory_usage().expect("GlobalMemoryStatusEx");
        assert!((0.0..=100.0).contains(&pct));
        assert!(total > 0.5 && used <= total + 0.1);
    }
}
