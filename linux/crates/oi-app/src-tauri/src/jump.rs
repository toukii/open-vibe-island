//! Row-click window jump (Sprint 6 preview, narrowed — feedback round 2).
//!
//! Clicking a session row asks the compositor to focus the terminal window
//! that session lives in ("click the agent, land in its window"). All
//! compositor interaction stays in this module and goes through `hyprctl`
//! (present in any Hyprland session; the app inherits
//! `HYPRLAND_INSTANCE_SIGNATURE`, verified on the real machine).
//!
//! Matching is a PURE function over the `hyprctl clients -j` JSON + the
//! session's [`JumpTarget`] (oi-core payload runtime context: terminalApp /
//! workspaceName / paneTitle / workingDirectory / terminalTTY), so the
//! heuristic is unit-testable without a compositor. Priority per the task
//! book:
//!
//! 1. window title contains workspaceName or basename(workingDirectory)
//! 2. class / initialClass contains terminalApp (case-insensitive — real
//!    machine: terminalApp "ghostty" vs class "com.mitchellh.ghostty")
//! 3. pid matches the TTY set: processes holding the session's terminal
//!    TTY (fd/0) plus their ancestors — collected from /proc by the caller
//!    (I/O) so this function stays pure
//!
//! Within a tier, candidates corroborated by a lower tier win (a title hit
//! on a terminal-class window beats a title hit on a browser), index order
//! otherwise. A miss returns an error string; the webview shows a toast and
//! the shell stays open — a failed jump must never crash or strand the UI.

use oi_core::events::JumpTarget;
use serde::Deserialize;

/// One `hyprctl clients -j` entry — only the fields the matcher reads.
/// Field names verified against Hyprland 0.56.2 on the real machine
/// (`address` already carries the `0x` prefix).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HyprClient {
    pub address: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub initial_class: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pid: i32,
    #[serde(default)]
    pub workspace: Option<HyprWorkspace>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct HyprWorkspace {
    pub id: i32,
}

/// A hit: the window to focus and the workspace it lives on (best effort
/// for the follow-up `focusworkspace` dispatch).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchedWindow {
    pub address: String,
    pub workspace_id: Option<i32>,
    /// Which priority tier produced the hit — 1 title, 2 class, 3 pid.
    pub tier: u8,
}

/// No window matched. `workspace` is what the toast quotes.
#[derive(Clone, Debug, PartialEq)]
pub struct JumpMiss {
    pub workspace: String,
    pub terminal_app: String,
}

impl std::fmt::Display for JumpMiss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "no Hyprland window matched workspace={:?} terminalApp={:?}",
            self.workspace, self.terminal_app
        )
    }
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    !needle.is_empty() && hay.to_lowercase().contains(&needle.to_lowercase())
}

/// Basename with trailing-slash tolerance (`/a/b/` → `b`); empty for "".
fn path_basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if name.is_empty() { trimmed } else { name }
}

/// The pure matcher: clients JSON + jump target (+ optional TTY pid set)
/// → window address. See module docs for the priority contract.
pub fn find_window_in_clients_json(
    clients_json: &str,
    target: &JumpTarget,
    tty_pids: &[i32],
) -> Result<MatchedWindow, JumpMiss> {
    let clients: Vec<HyprClient> = serde_json::from_str(clients_json)
        .map_err(|_| JumpMiss {
            workspace: target.workspace_name.clone(),
            terminal_app: target.terminal_app.clone(),
        })?;
    find_window_address(&clients, target, tty_pids)
}

/// Pure matcher over already-parsed clients (unit tests pin both layers).
pub fn find_window_address(
    clients: &[HyprClient],
    target: &JumpTarget,
    tty_pids: &[i32],
) -> Result<MatchedWindow, JumpMiss> {
    let workspace = target.workspace_name.trim();
    let workdir_base = target
        .working_directory
        .as_deref()
        .map(path_basename)
        .unwrap_or("")
        .trim()
        .to_string();
    let terminal_app = target.terminal_app.trim();

    let title_hit = |client: &HyprClient| {
        contains_ci(&client.title, workspace) || contains_ci(&client.title, &workdir_base)
    };
    let class_hit = |client: &HyprClient| {
        contains_ci(&client.class, terminal_app) || contains_ci(&client.initial_class, terminal_app)
    };
    let pid_hit = |client: &HyprClient| client.pid != 0 && tty_pids.contains(&client.pid);

    // (tier, corroboration from the other two tiers, index)
    let mut candidates: Vec<(u8, u8, usize, &HyprClient)> = clients
        .iter()
        .enumerate()
        .filter_map(|(index, client)| {
            let title = u8::from(title_hit(client));
            let class = u8::from(class_hit(client));
            let pid = u8::from(pid_hit(client));
            // First matching tier wins the client; corroboration counts the
            // hits in the tiers below it.
            let (tier, corroboration) = if title == 1 {
                (1u8, class * 2 + pid)
            } else if class == 1 {
                (2u8, title + pid)
            } else if pid == 1 {
                (3u8, title + class)
            } else {
                return None;
            };
            Some((tier, corroboration, index, client))
        })
        .collect();

    if candidates.is_empty() {
        return Err(JumpMiss {
            workspace: workspace.to_string(),
            terminal_app: terminal_app.to_string(),
        });
    }

    // Tier dominates; within a tier the corroborated candidate wins; index
    // breaks the remaining ties (stable, hyprctl order).
    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.cmp(&a.1))
            .then(a.2.cmp(&b.2))
    });
    let (tier, _, _, client) = candidates[0];
    Ok(MatchedWindow {
        address: client.address.clone(),
        workspace_id: client.workspace.as_ref().map(|workspace| workspace.id),
        tier,
    })
}

/// Runs `hyprctl` and returns stdout; any failure is a String the webview
/// can toast about.
fn run_hyprctl(args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("hyprctl")
        .args(args)
        .output()
        .map_err(|error| format!("hyprctl spawn failed: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "hyprctl {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Processes holding `tty` on fd/0 plus every ancestor (ppid walk, bounded).
/// Read failures are skipped — same-user processes are readable on the real
/// machine, and a partial set only weakens tier 3.
pub fn collect_tty_pid_set(tty: &str) -> Vec<i32> {
    if tty.is_empty() {
        return Vec::new();
    }
    let mut holders = Vec::new();
    let proc_dir = match std::fs::read_dir("/proc") {
        Ok(dir) => dir,
        Err(_) => return holders,
    };
    for entry in proc_dir.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(pid) = name.parse::<i32>() else {
            continue;
        };
        if std::fs::read_link(format!("/proc/{pid}/fd/0"))
            .is_ok_and(|target| target == std::path::Path::new(tty))
        {
            holders.push(pid);
        }
    }

    // Ancestors: shell pid → terminal main pid. Bounded walk with a visited
    // set (a corrupted /proc stat loop must not hang the command).
    let mut set = holders.clone();
    let mut frontier = holders;
    for _ in 0..32 {
        if frontier.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for pid in &frontier {
            let Some(ppid) = ppid_of(*pid) else { continue };
            if set.contains(&ppid) || ppid <= 1 {
                continue;
            }
            set.push(ppid);
            next.push(ppid);
        }
        frontier = next;
    }
    set.sort_unstable();
    set
}

/// ppid from `/proc/<pid>/stat`: field 4 — parse after the closing `)` so a
/// comm containing spaces/parens cannot shift the fields.
fn ppid_of(pid: i32) -> Option<i32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit_once(") ")?.1;
    let fields = after_comm.split_whitespace().collect::<Vec<_>>();
    // fields[0] = state (field 3), fields[1] = ppid (field 4).
    fields.get(1)?.parse().ok()
}

/// End-to-end jump: fetch clients, match, focus window (+ workspace belt).
/// Returns the matched window for logging; every failure is a message for
/// the webview toast — the island must never crash on a bad target.
pub fn jump_to(target: &JumpTarget) -> Result<MatchedWindow, String> {
    let clients_json = run_hyprctl(&["clients", "-j"])?;
    let tty_pids = target
        .terminal_tty
        .as_deref()
        .map(collect_tty_pid_set)
        .unwrap_or_default();

    let matched = find_window_in_clients_json(&clients_json, target, &tty_pids)
        .map_err(|miss| miss.to_string())?;

    eprintln!(
        "[open-island] jump matched tier={} address={} workspace_id={:?} tty_pids={}",
        matched.tier,
        matched.address,
        matched.workspace_id,
        tty_pids.len()
    );

    let window_arg = format!("address:{}", matched.address);
    run_hyprctl(&["dispatch", "focuswindow", &window_arg])?;
    // focuswindow already drags the view along; the explicit workspace focus
    // is belt-and-braces for special/hidden workspace edge cases (best
    // effort — a failure here must not fail the jump).
    if let Some(workspace_id) = matched.workspace_id {
        let workspace_arg = workspace_id.to_string();
        let _ = run_hyprctl(&["dispatch", "focusworkspace", &workspace_arg]);
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shape copied from the real machine (Hyprland 0.56.2), including the
    /// `✳` title and `com.mitchellh.ghostty` class seen in live output.
    const CLIENTS_JSON: &str = r#"[
        {"address": "0xaaa", "class": "com.mitchellh.ghostty", "initialClass": "com.mitchellh.ghostty",
         "initialTitle": "Ghostty", "title": "✳ Claude Code", "pid": 5275,
         "workspace": {"id": 4, "name": "4"}, "mapped": true},
        {"address": "0xbbb", "class": "chromium", "initialClass": "chromium",
         "title": "xxdemo 需求文档 - Chromium", "pid": 4813,
         "workspace": {"id": 5, "name": "5"}, "mapped": true},
        {"address": "0xccc", "class": "kitty", "initialClass": "kitty",
         "title": "nvim ~/work/xxdemo", "pid": 9001,
         "workspace": {"id": 2, "name": "2"}, "mapped": true},
        {"address": "0xddd", "class": "code", "initialClass": "code",
         "title": "settings.json - Visual Studio Code", "pid": 700,
         "workspace": {"id": 1, "name": "1"}, "mapped": true}
    ]"#;

    #[test]
    fn title_tier_matches_workspace_or_workdir_basename() {
        // workspaceName nowhere in any title, but the workdir basename
        // shows up in two titles (chromium first, kitty second); with no
        // lower-tier corroboration the first candidate wins.
        let mut target = JumpTarget::new("wezterm", "no-such-workspace", "");
        target.working_directory = Some("/home/toukii/work/xxdemo".into());
        let tty = vec![1, 2, 3];

        let hit = find_window_in_clients_json(CLIENTS_JSON, &target, &tty).expect("tier 1 hit");
        assert_eq!(hit.address, "0xbbb");
        assert_eq!(hit.tier, 1);
        assert_eq!(hit.workspace_id, Some(5), "chromium title carries xxdemo");
    }

    #[test]
    fn class_tier_matches_terminal_app_case_insensitively() {
        // Real-machine shape: terminalApp "ghostty" vs class
        // "com.mitchellh.ghostty"; no title contains the workspace.
        let target = JumpTarget::new("Ghostty", "no-such-workspace", "");
        let hit = find_window_in_clients_json(CLIENTS_JSON, &target, &[]).expect("tier 2 hit");
        assert_eq!(hit.address, "0xaaa");
        assert_eq!(hit.tier, 2);
        assert_eq!(hit.workspace_id, Some(4));
    }

    #[test]
    fn pid_tier_matches_the_collected_tty_set() {
        // Nothing in titles/classes matches ("Code" ≠ "VSCodeTerminal");
        // the /proc collector (impure, not exercised here) handed us 700.
        let target = JumpTarget::new("zzz-terminal", "no-such-workspace", "");
        let hit = find_window_address(
            &serde_json::from_str::<Vec<HyprClient>>(CLIENTS_JSON).unwrap(),
            &target,
            &[700, 1],
        )
        .expect("tier 3 hit");
        assert_eq!(hit.address, "0xddd");
        assert_eq!(hit.tier, 3);
    }

    #[test]
    fn title_hit_on_a_matching_terminal_wins_within_the_tier() {
        // Two tier-1 hits (both titles carry "xxdemo"); the one whose class
        // corroborates terminalApp is preferred over the browser.
        const TWO_HITS: &str = r#"[
            {"address": "0xbbb", "class": "chromium", "title": "xxdemo - Chromium", "pid": 1,
             "workspace": {"id": 5, "name": "5"}},
            {"address": "0xeee", "class": "kitty", "title": "xxdemo — zsh", "pid": 2,
             "workspace": {"id": 2, "name": "2"}}
        ]"#;
        let target = JumpTarget::new("kitty", "xxdemo", "");
        let hit = find_window_in_clients_json(TWO_HITS, &target, &[]).expect("tier 1 hit");
        assert_eq!(hit.address, "0xeee", "class-corroborated candidate wins");
        assert_eq!(hit.workspace_id, Some(2));
    }

    #[test]
    fn a_miss_is_an_error_that_never_panics() {
        let target = JumpTarget::new("foot", "no-such-workspace", "");
        let miss = find_window_in_clients_json(CLIENTS_JSON, &target, &[42])
            .expect_err("nothing matches");
        assert_eq!(miss.workspace, "no-such-workspace");
        assert_eq!(miss.terminal_app, "foot");
        assert!(
            miss.to_string().contains("no-such-workspace"),
            "error must name the workspace for the toast: {miss}"
        );
    }

    #[test]
    fn malformed_clients_json_degrades_to_a_miss() {
        let target = JumpTarget::new("kitty", "xxdemo", "");
        assert!(
            find_window_in_clients_json("not json", &target, &[]).is_err(),
            "garbage input must not panic"
        );
    }

    #[test]
    fn workdir_basename_tolerates_trailing_slashes() {
        assert_eq!(path_basename("/home/u/repo/"), "repo");
        assert_eq!(path_basename("/home/u/repo"), "repo");
        assert_eq!(path_basename("repo"), "repo");
    }

    /// Real-machine check (needs a live Hyprland session, so ignored by
    /// default): run `cargo test -p oi-app -- --ignored` INSIDE the session.
    /// Exercises the full read path against the real compositor —
    /// `hyprctl clients -j` fetch, wire parsing, and a class-tier match on
    /// the terminal that actually hosts this test run. No dispatch: the
    /// focus action itself is verified separately against the already
    /// focused window (no-op, zero disruption).
    #[test]
    #[ignore = "real machine: requires a live Hyprland session"]
    fn real_machine_parses_clients_and_matches_the_host_terminal() {
        let clients_json = run_hyprctl(&["clients", "-j"]).expect("hyprctl clients -j");
        assert!(!clients_json.trim().is_empty(), "compositor reported no clients");
        let clients: Vec<HyprClient> =
            serde_json::from_str(&clients_json).expect("real clients JSON must parse");
        assert!(!clients.is_empty());

        // The window running this test is a real terminal; match it purely
        // by its own class (tier 2 semantics, case-insensitive).
        let host = clients
            .iter()
            .find(|client| !client.class.is_empty())
            .expect("at least one classed client");
        let target = JumpTarget::new(&host.class, "no-such-workspace", "");
        let hit = find_window_address(&clients, &target, &[]).expect("class tier must hit");
        assert_eq!(hit.tier, 2);
        assert_eq!(hit.address, host.address);
    }
}
