//! Full-Kill Gaming Mode detector: matches configured game/launcher process names
//! (`gamescope`, `steam_app_*`, `wine64-preloader`, active `reaper` Steam games, etc.) against
//! `/proc` and queries Feral GameMode's D-Bus `ClientCount > 0` (avoiding false positives from
//! idle `gamemoded` or idle Steam helper daemons).

use std::fs;

use zbus::blocking::{Connection, Proxy};

/// One running Linux process snapshot from `/proc/<pid>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunningProc {
    pub comm: String,
    pub cmdline: String,
}

/// Case-insensitive glob matcher (`*` and `?`) for process names.
#[must_use]
pub fn matches_process_pattern(pattern: &str, candidate: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let c = candidate.trim().to_ascii_lowercase();
    if p.is_empty() || c.is_empty() {
        return false;
    }
    let pb = p.as_bytes();
    let cb = c.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < cb.len() {
        if pi < pb.len() && (pb[pi] == b'?' || pb[pi] == cb[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < pb.len() && pb[pi] == b'*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pb.len() && pb[pi] == b'*' {
        pi += 1;
    }
    pi == pb.len()
}

/// Returns `true` if `reaper` is actively wrapping a real Steam game (not Wallpaper Engine 431960
/// and not an idle helper).
fn is_active_steam_game_reaper(cmdline: &str) -> bool {
    let has_launch = cmdline.contains("SteamLaunch") && cmdline.contains("AppId=");
    let is_wallpaper_engine = cmdline.contains("AppId=431960");
    has_launch && !is_wallpaper_engine
}

/// Returns the first matching active gaming process name from `running_procs`, if any.
///
/// - `"gamemoded"` is intentionally NOT matched by process name (the daemon stays running idle);
///   instead call [`is_gamemode_client_active`] which checks D-Bus `ClientCount > 0`.
/// - `"reaper"` only matches when its cmdline is launching a non-Wallpaper-Engine Steam game.
#[must_use]
pub fn find_matching_gaming_process<'a>(
    patterns: &[String],
    running_procs: &'a [RunningProc],
) -> Option<&'a str> {
    for proc_info in running_procs {
        let comm_low = proc_info.comm.trim().to_ascii_lowercase();
        // Never false-positive on the always-on `gamemoded` background daemon.
        if comm_low == "gamemoded" {
            continue;
        }
        // Only trigger on `reaper` when it's actively launching a real Steam game.
        if comm_low == "reaper" && !is_active_steam_game_reaper(&proc_info.cmdline) {
            continue;
        }
        for pat in patterns {
            if pat.trim().eq_ignore_ascii_case("gamemoded") {
                continue;
            }
            if matches_process_pattern(pat, &proc_info.comm) {
                return Some(proc_info.comm.as_str());
            }
        }
    }
    None
}

/// Queries Feral GameMode over session D-Bus (`ClientCount > 0`, zero subprocesses).
#[must_use]
pub fn is_gamemode_client_active() -> bool {
    let Ok(conn) = Connection::session() else {
        return false;
    };
    let Ok(proxy) = Proxy::new(
        &conn,
        "com.feralinteractive.GameMode",
        "/com/feralinteractive/GameMode",
        "com.feralinteractive.GameMode",
    ) else {
        return false;
    };
    proxy
        .get_property::<i32>("ClientCount")
        .is_ok_and(|count| count > 0)
}

/// Scans `/proc/<pid>/{comm,cmdline}` (zero subprocesses) for currently running processes.
#[must_use]
pub fn list_running_procs() -> Vec<RunningProc> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/proc") else {
        return out;
    };
    for entry in rd.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let dir = entry.path();
        if let Ok(comm) = fs::read_to_string(dir.join("comm")) {
            let trimmed = comm.trim();
            if !trimmed.is_empty() {
                let cmdline = if trimmed.eq_ignore_ascii_case("reaper") {
                    fs::read(dir.join("cmdline"))
                        .map(|b| {
                            b.into_iter()
                                .map(|c| if c == 0 { b' ' } else { c })
                                .collect::<Vec<u8>>()
                        })
                        .ok()
                        .and_then(|b| String::from_utf8(b).ok())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                out.push(RunningProc {
                    comm: trimmed.to_string(),
                    cmdline,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(comm: &str, cmdline: &str) -> RunningProc {
        RunningProc {
            comm: comm.into(),
            cmdline: cmdline.into(),
        }
    }

    #[test]
    fn gaming_mode_avoids_idle_gamemoded_and_reaper_false_positives() {
        let patterns: Vec<String> = vec![
            "gamescope".into(),
            "gamemoded".into(),
            "steam_app_*".into(),
            "wine64-preloader".into(),
            "reaper".into(),
        ];

        // Idle gamemoded + idle/WE reaper MUST NOT trigger Gaming Mode
        assert_eq!(
            find_matching_gaming_process(
                &patterns,
                &[
                    p("gamemoded", ""),
                    p("reaper", "reaper SteamLaunch AppId=431960 -- wallpaper"),
                    p("reaper", "reaper --idle-helper"),
                    p("firefox", ""),
                ]
            ),
            None
        );

        // Real Steam game reaper / steam_app_* / gamescope MUST trigger
        assert_eq!(
            find_matching_gaming_process(
                &patterns,
                &[p("reaper", "reaper SteamLaunch AppId=1091500 -- game")]
            ),
            Some("reaper")
        );
        assert_eq!(
            find_matching_gaming_process(&patterns, &[p("bash", ""), p("steam_app_1091500", "")]),
            Some("steam_app_1091500")
        );
        assert_eq!(
            find_matching_gaming_process(&patterns, &[p("Gamescope", "")]),
            Some("Gamescope")
        );
    }
}
