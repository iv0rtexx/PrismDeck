//! Active game session tracking (Win32 Job Objects + process snapshots)
//! and unified companion-launcher sweeper with generation-token cancellation.

use crate::app::SharedState;
use crate::win_utils::{
    force_kill_by_exe_name, release_game_audio_device, release_high_perf_power_plan,
    run_hook_command_async, snapshot_running_exes, JobTracker,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) struct TrackedSession {
    pub(crate) entry_id: String,
    pub(crate) job: Option<JobTracker>,
    pub(crate) tracked_exe: Option<String>,
    pub(crate) post_exit_cmd: Option<String>,
    pub(crate) working_dir: Option<String>,
    pub(crate) high_perf_power: bool,
    pub(crate) custom_audio_device: bool,
    pub(crate) hdr_activated: bool,
    pub(crate) display_mode_activated: bool,
    pub(crate) focus_audio_activated: bool,
    pub(crate) companion_close_exe: Option<String>,
    pub(crate) auto_backup_save_dir: Option<String>,
    pub(crate) seen_process_alive: bool,
    pub(crate) started_at: Instant,
    pub(crate) started_unix: u64,
    pub(crate) last_tick_at: Instant,
    pub(crate) unflushed_secs: u64,
}

/// Single authoritative cancellation coordinator for companion launcher sweeps.
/// Each game `entry_id` holds a monotonically increasing generation token:
/// - `schedule(...)` increments the token and spawns a 15s one-shot timer bound to that token.
/// - `cancel(...)` increments the token on relaunch so any older timer thread becomes a no-op
///   even if the user relaunches and exits again within the 15s window.
///
/// This replaces the previous dual `pending_sweeps` Vec + unchecked detached-thread design.
#[derive(Clone, Default)]
pub(crate) struct SweepCoordinator {
    generations: Arc<Mutex<HashMap<String, u64>>>,
}

impl SweepCoordinator {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn cancel(&self, entry_id: &str) {
        if let Ok(mut map) = self.generations.lock() {
            let gen = map.entry(entry_id.to_string()).or_insert(0);
            *gen = gen.wrapping_add(1);
        }
    }

    pub(crate) fn schedule(
        &self,
        entry_id: &str,
        launcher_exe: &str,
        shared: &Arc<Mutex<SharedState>>,
        delay: Duration,
    ) {
        let clean = launcher_exe.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return;
        }
        let my_gen = match self.generations.lock() {
            Ok(mut map) => {
                let entry = map.entry(entry_id.to_string()).or_insert(0);
                *entry = entry.wrapping_add(1);
                *entry
            }
            Err(_) => return,
        };
        let gens = Arc::clone(&self.generations);
        let shared_sw = Arc::clone(shared);
        let eid = entry_id.to_string();
        let _ = std::thread::Builder::new()
            .name("prismdeck-sweeper".to_string())
            .spawn(move || {
                std::thread::sleep(delay);
                let token_matches = gens
                    .lock()
                    .ok()
                    .and_then(|map| map.get(&eid).copied())
                    == Some(my_gen);
                if !token_matches {
                    return;
                }
                let relaunched = shared_sw
                    .lock()
                    .map(|s| s.running_entry_ids.contains(&eid))
                    .unwrap_or(false);
                if !relaunched {
                    let _ = force_kill_by_exe_name(&clean);
                }
            });
    }
}

pub(crate) fn poll_tracked_sessions(
    sessions_arc: &Arc<Mutex<Vec<TrackedSession>>>,
    shared_arc: &Arc<Mutex<SharedState>>,
) -> bool {
    let Ok(mut sessions) = sessions_arc.lock() else {
        return false;
    };
    if sessions.is_empty() {
        return false;
    }

    let need_snap = sessions.iter().any(|s| s.tracked_exe.is_some());
    let snap = if need_snap {
        Some(snapshot_running_exes())
    } else {
        None
    };

    let now = Instant::now();
    let mut still_running = Vec::new();
    let mut active_exes = Vec::new();
    let mut running_ids = HashSet::new();
    let mut session_started = HashMap::new();
    let mut deltas: HashMap<String, u64> = HashMap::new();
    let mut ended_ids = Vec::new();
    let mut changed = false;

    for mut sess in sessions.drain(..) {
        let job_alive = sess
            .job
            .as_ref()
            .map(|j| j.active_process_count() > 0)
            .unwrap_or(false);
        let proc_alive = match (&sess.tracked_exe, &snap) {
            (Some(exe), Some(set)) => set.contains(exe),
            _ => false,
        };
        let alive = job_alive || proc_alive;
        if alive {
            sess.seen_process_alive = true;
        }

        let grace_active =
            !sess.seen_process_alive && sess.started_at.elapsed() < Duration::from_secs(25);

        if alive || grace_active {
            if alive {
                let elapsed_secs = (now - sess.last_tick_at).as_secs();
                if elapsed_secs > 0 {
                    sess.last_tick_at = now;
                    sess.unflushed_secs = sess.unflushed_secs.saturating_add(elapsed_secs);
                }
                if sess.unflushed_secs >= 10 {
                    let flush = std::mem::take(&mut sess.unflushed_secs);
                    *deltas.entry(sess.entry_id.clone()).or_insert(0) += flush;
                }
            }
            if let Some(ref exe) = sess.tracked_exe {
                if !active_exes.contains(exe) {
                    active_exes.push(exe.clone());
                }
            }
            running_ids.insert(sess.entry_id.clone());
            session_started.insert(sess.entry_id.clone(), sess.started_unix);
            still_running.push(sess);
        } else {
            let final_delta = (now - sess.last_tick_at).as_secs();
            let total = sess.unflushed_secs.saturating_add(if sess.seen_process_alive {
                final_delta.min(5)
            } else {
                0
            });
            if total > 0 {
                *deltas.entry(sess.entry_id.clone()).or_insert(0) += total;
            }
            if sess.high_perf_power {
                release_high_perf_power_plan(&sess.entry_id);
            }
            if sess.custom_audio_device {
                release_game_audio_device(&sess.entry_id);
            }
            if sess.hdr_activated {
                crate::sys_auto::release_hdr_for_game(&sess.entry_id);
            }
            if sess.display_mode_activated {
                crate::sys_auto::release_display_mode_for_game(&sess.entry_id);
            }
            if sess.focus_audio_activated {
                crate::sys_auto::release_focus_audio_for_game(&sess.entry_id);
            }
            if let Some(ref comp_exe) = sess.companion_close_exe {
                let _ = force_kill_by_exe_name(comp_exe);
            }
            if let Some(save_dir) = sess.auto_backup_save_dir {
                let eid = sess.entry_id.clone();
                std::thread::Builder::new()
                    .name("prismdeck-save-backup".to_string())
                    .spawn(move || {
                        let _ = crate::backup::backup_game_saves(&eid, &save_dir);
                    })
                    .ok();
            }
            if let Some(ref post_cmd) = sess.post_exit_cmd {
                if !post_cmd.trim().is_empty() {
                    run_hook_command_async(post_cmd.clone(), sess.working_dir.clone());
                }
            }
            ended_ids.push(sess.entry_id);
            changed = true;
        }
    }

    *sessions = still_running;

    if let Ok(mut shared) = shared_arc.lock() {
        if shared.running_entry_ids != running_ids {
            changed = true;
        }
        let has_running = !running_ids.is_empty();
        if !has_running && !shared.running_entry_ids.is_empty() && shared.discord_rpc_enabled {
            crate::discord_ipc::clear_activity_async();
        }
        crate::sys_auto::sync_win_key_lock(shared.win_key_lock && has_running);
        crate::sys_auto::sync_prevent_sleep(shared.prevent_sleep && has_running);
        shared.running_entry_ids = running_ids;
        shared.session_started_unix = session_started;
        shared.active_game_exes = active_exes;
        for (id, secs) in deltas {
            *shared.playtime_deltas.entry(id).or_insert(0) += secs;
        }
        shared.ended_entry_ids.extend(ended_ids);
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeper_cancel_invalidates_previous_generation() {
        let sw = SweepCoordinator::new();
        let gens = Arc::clone(&sw.generations);
        let shared = Arc::new(Mutex::new(SharedState::default()));
        sw.schedule("g1", "", &shared, Duration::from_millis(5));
        // Empty launcher name does not increment
        assert_eq!(gens.lock().ok().and_then(|m| m.get("g1").copied()), None);
        sw.cancel("g1");
        let g_after_cancel = gens.lock().ok().and_then(|m| m.get("g1").copied());
        assert_eq!(g_after_cancel, Some(1));
        sw.cancel("g1");
        let g_after_second = gens.lock().ok().and_then(|m| m.get("g1").copied());
        assert_eq!(g_after_second, Some(2));
    }
}
