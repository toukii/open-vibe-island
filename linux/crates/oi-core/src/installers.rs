// This file is part of Open Island (Linux port) - Wayland/Hyprland
// companion for AI coding agents, based on Open Island.
// Project: https://github.com/toukii/open-vibe-island
//
// Copyright (C) 2026 toukii.
// Based on Open Island by Octane0411 and contributors
// (https://github.com/Octane0411/open-vibe-island).
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License as published by the
// Free Software Foundation, version 3 of the License.
//
// This program is distributed in the hope that it will be useful, but
// WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU
// General Public License for more details.
//
// You should have received a copy of the GNU General Public License along
// with this program. If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub changed: bool,
    pub backup: Option<PathBuf>,
}

fn shell_quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\"'\"'"))
}

fn managed_command(command: &str, source: &str) -> bool {
    let binary = command.contains("oi-hooks") || command.contains("OpenIslandHooks");
    let source_matches = command.contains(&format!("--source {source}"))
        || (source == "codex" && command.contains("oi-hooks") && !command.contains("--source"));
    binary && source_matches
}

fn load_json(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents)
            .map_err(|error| format!("invalid JSON {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Value::Object(Map::new())),
        Err(error) => Err(format!("read {} failed: {error}", path.display())),
    }
}

fn serialized(value: &Value) -> Result<Vec<u8>, String> {
    let mut contents = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    contents.push('\n');
    Ok(contents.into_bytes())
}

fn write_changed(path: &Path, contents: &[u8]) -> Result<InstallReport, String> {
    let existing = match std::fs::read(path) {
        Ok(existing) => Some(existing),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("read {} failed: {error}", path.display())),
    };
    if existing.as_deref() == Some(contents) {
        return Ok(InstallReport::default());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = if path.exists() {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("config");
        let backup = path.with_file_name(format!("{name}.open-island-backup.{stamp}"));
        std::fs::copy(path, &backup).map_err(|error| format!("backup {} failed: {error}", path.display()))?;
        Some(backup)
    } else {
        None
    };
    let temporary = path.with_file_name(format!(".open-island-tmp-{}-{stamp}", std::process::id()));
    std::fs::write(&temporary, contents).map_err(|error| error.to_string())?;
    if let Ok(permissions) = std::fs::metadata(path).map(|metadata| metadata.permissions()) {
        let _ = std::fs::set_permissions(&temporary, permissions);
    }
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())?;
    Ok(InstallReport { changed: true, backup })
}

fn clean_groups(groups: &mut Vec<Value>, source: &str) {
    for group in groups.iter_mut() {
        let Some(hooks) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
            continue;
        };
        hooks.retain(|hook| {
            let managed = hook
                .get("command")
                .and_then(Value::as_str)
                .is_some_and(|command| managed_command(command, source));
            !managed
        });
    }
    groups.retain(|group| {
        group
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hooks| !hooks.is_empty())
    });
}

fn group(matcher: Option<&str>, command: &str, timeout: Option<u64>) -> Value {
    let mut hook = Map::new();
    hook.insert("type".into(), Value::String("command".into()));
    hook.insert("command".into(), Value::String(command.into()));
    if let Some(timeout) = timeout {
        hook.insert("timeout".into(), Value::Number(timeout.into()));
    }
    let mut group = Map::new();
    if let Some(matcher) = matcher {
        group.insert("matcher".into(), Value::String(matcher.into()));
    }
    group.insert("hooks".into(), Value::Array(vec![Value::Object(hook)]));
    Value::Object(group)
}

const CLAUDE_EVENTS: &[(&str, Option<&str>, Option<u64>)] = &[
    ("UserPromptSubmit", None, None),
    ("SessionStart", None, None),
    ("SessionEnd", None, None),
    ("Stop", None, None),
    ("StopFailure", None, None),
    ("SubagentStart", None, None),
    ("SubagentStop", None, None),
    ("Notification", Some("*"), None),
    ("PreToolUse", Some("*"), None),
    ("PermissionRequest", Some("*"), Some(86400)),
    ("PostToolUse", Some("*"), None),
    ("PostToolUseFailure", Some("*"), None),
    ("PermissionDenied", Some("*"), None),
    ("PreCompact", None, None),
];

fn mutate_hooks(root: &mut Value, source: &str, specs: &[(&str, Option<&str>, Option<u64>)], command: Option<&str>) {
    if !root.is_object() {
        *root = Value::Object(Map::new());
    }
    let root = root.as_object_mut().unwrap();
    let mut hooks = root
        .remove("hooks")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    for groups in hooks.values_mut() {
        if let Some(groups) = groups.as_array_mut() {
            clean_groups(groups, source);
        }
    }
    hooks.retain(|_, groups| groups.as_array().is_some_and(|groups| !groups.is_empty()));
    if let Some(command) = command {
        for (event, matcher, timeout) in specs {
            let groups = hooks.entry(*event).or_insert_with(|| Value::Array(Vec::new()));
            if let Some(groups) = groups.as_array_mut() {
                groups.push(group(*matcher, command, *timeout));
            }
        }
    }
    if hooks.is_empty() {
        root.remove("hooks");
    } else {
        root.insert("hooks".into(), Value::Object(hooks));
    }
}

pub fn install_claude(claude_dir: &Path, binary: &str) -> Result<InstallReport, String> {
    let command = format!("{} --source claude", shell_quote(binary));
    let path = claude_dir.join("settings.json");
    let mut root = load_json(&path)?;
    mutate_hooks(&mut root, "claude", CLAUDE_EVENTS, Some(&command));
    write_changed(&path, &serialized(&root)?)
}

pub fn uninstall_claude(claude_dir: &Path) -> Result<InstallReport, String> {
    let path = claude_dir.join("settings.json");
    if !path.exists() {
        return Ok(InstallReport::default());
    }
    let mut root = load_json(&path)?;
    mutate_hooks(&mut root, "claude", CLAUDE_EVENTS, None);
    write_changed(&path, &serialized(&root)?)
}

const CODEX_EVENTS: &[(&str, Option<&str>, Option<u64>)] = &[
    ("SessionStart", Some("startup|resume"), Some(45)),
    ("UserPromptSubmit", None, Some(45)),
    ("PermissionRequest", None, Some(3600)),
    ("Stop", None, Some(45)),
];

fn feature_lines(contents: &str) -> Vec<String> {
    contents.lines().map(str::to_string).collect()
}

fn enable_feature(contents: &str) -> (String, bool) {
    let mut lines = feature_lines(contents);
    let header = lines.iter().position(|line| line.trim() == "[features]");
    let end = header.and_then(|header| {
        (header + 1..lines.len())
            .find(|index| lines[*index].trim_start().starts_with('['))
            .or(Some(lines.len()))
    });
    let mut enabled_by_installer = true;
    if let (Some(header), Some(end)) = (header, end) {
        let mut hook_seen = false;
        for index in header + 1..end {
            let key = lines[index].split('=').next().map(str::trim).unwrap_or("");
            if key == "hooks" {
                enabled_by_installer = lines[index].split('=').nth(1).map(str::trim) != Some("true");
                lines[index] = "hooks = true".into();
                hook_seen = true;
            } else if key == "codex_hooks" {
                lines[index].clear();
            }
        }
        if !hook_seen {
            lines.insert(end, "hooks = true".into());
        }
    } else {
        if !lines.is_empty() && !lines.last().is_some_and(|line| line.is_empty()) {
            lines.push(String::new());
        }
        lines.extend(["[features]".into(), "hooks = true".into()]);
    }
    let mut output = lines.join("\n");
    output.push('\n');
    (output, enabled_by_installer)
}

fn disable_feature(contents: &str) -> String {
    let mut lines = feature_lines(contents);
    let Some(header) = lines.iter().position(|line| line.trim() == "[features]") else {
        return contents.to_string();
    };
    let end = (header + 1..lines.len())
        .find(|index| lines[*index].trim_start().starts_with('['))
        .unwrap_or(lines.len());
    for index in header + 1..end {
        let key = lines[index].split('=').next().map(str::trim).unwrap_or("");
        if matches!(key, "hooks" | "codex_hooks") {
            lines[index].clear();
        }
    }
    let empty = (header + 1..end).all(|index| {
        let line = lines[index].trim();
        line.is_empty() || line.starts_with('#')
    });
    if empty {
        lines[header].clear();
    }
    let mut output = lines.join("\n");
    while output.contains("\n\n\n") {
        output = output.replace("\n\n\n", "\n\n");
    }
    while output.starts_with('\n') {
        output.remove(0);
    }
    while output.ends_with("\n\n") {
        output.pop();
    }
    if !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CodexManifest {
    feature_enabled_by_installer: bool,
    hooks_file_existed: bool,
}

pub fn install_codex(codex_dir: &Path, binary: &str) -> Result<InstallReport, String> {
    let manifest_path = codex_dir.join(".open-island-linux-codex-manifest.json");
    let previous_manifest = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|contents| serde_json::from_str::<CodexManifest>(&contents).ok());
    let hooks_path = codex_dir.join("hooks.json");
    let hooks_file_existed = previous_manifest
        .as_ref()
        .map(|manifest| manifest.hooks_file_existed)
        .unwrap_or_else(|| hooks_path.exists());
    let command = format!("{} --source codex", shell_quote(binary));
    let mut root = load_json(&hooks_path)?;
    mutate_hooks(&mut root, "codex", CODEX_EVENTS, Some(&command));
    let hooks_report = write_changed(&hooks_path, &serialized(&root)?)?;

    let config_path = codex_dir.join("config.toml");
    let config = std::fs::read_to_string(&config_path).unwrap_or_default();
    let (updated, enabled_now) = enable_feature(&config);
    let feature_enabled_by_installer = previous_manifest
        .as_ref()
        .map(|manifest| manifest.feature_enabled_by_installer)
        .unwrap_or(enabled_now);
    let config_report = write_changed(&config_path, updated.as_bytes())?;
    let manifest = CodexManifest { feature_enabled_by_installer, hooks_file_existed };
    let _ = write_changed(&manifest_path, &serialized(&serde_json::to_value(manifest).unwrap())?)?;
    Ok(InstallReport {
        changed: hooks_report.changed || config_report.changed,
        backup: hooks_report.backup.or(config_report.backup),
    })
}

pub fn uninstall_codex(codex_dir: &Path) -> Result<InstallReport, String> {
    let manifest_path = codex_dir.join(".open-island-linux-codex-manifest.json");
    let manifest = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|contents| serde_json::from_str::<CodexManifest>(&contents).ok());
    let hooks_path = codex_dir.join("hooks.json");
    let mut root = load_json(&hooks_path)?;
    mutate_hooks(&mut root, "codex", CODEX_EVENTS, None);
    let hooks_empty = root
        .get("hooks")
        .and_then(Value::as_object)
        .is_none_or(Map::is_empty);
    let hooks_report = if hooks_empty && manifest.as_ref().is_some_and(|manifest| !manifest.hooks_file_existed) {
        if hooks_path.exists() {
            let backup = hooks_path.with_extension("json.open-island-uninstall-backup");
            std::fs::copy(&hooks_path, &backup).map_err(|error| error.to_string())?;
            std::fs::remove_file(&hooks_path).map_err(|error| error.to_string())?;
            InstallReport { changed: true, backup: Some(backup) }
        } else {
            InstallReport::default()
        }
    } else {
        write_changed(&hooks_path, &serialized(&root)?)?
    };

    let config_path = codex_dir.join("config.toml");
    let config = std::fs::read_to_string(&config_path).unwrap_or_default();
    let updated = if manifest.as_ref().is_some_and(|manifest| manifest.feature_enabled_by_installer) {
        disable_feature(&config)
    } else {
        config.clone()
    };
    let config_report = write_changed(&config_path, updated.as_bytes())?;
    if manifest_path.exists() {
        std::fs::remove_file(&manifest_path).map_err(|error| error.to_string())?;
    }
    Ok(InstallReport {
        changed: hooks_report.changed || config_report.changed,
        backup: hooks_report.backup.or(config_report.backup),
    })
}

#[derive(serde::Serialize, serde::Deserialize)]
struct OpenCodeManifest {
    original_plugin: Option<String>,
}

fn opencode_config_path(directory: &Path) -> PathBuf {
    let opencode = directory.join("opencode.json");
    if opencode.exists() {
        opencode
    } else {
        let legacy = directory.join("config.json");
        if legacy.exists() { legacy } else { opencode }
    }
}

pub fn install_opencode(directory: &Path, source: &Path) -> Result<InstallReport, String> {
    let plugin = std::fs::read_to_string(source)
        .map_err(|error| format!("read plugin {} failed: {error}", source.display()))?;
    let plugins_dir = directory.join("plugins");
    let destination = plugins_dir.join("open-island.js");
    let manifest_path = directory.join(".open-island-linux-opencode-manifest.json");
    let previous = std::fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|contents| serde_json::from_str::<OpenCodeManifest>(&contents).ok());
    let original_plugin = match previous {
        Some(manifest) => manifest.original_plugin,
        None => std::fs::read_to_string(&destination).ok(),
    };
    let plugin_report = write_changed(&destination, plugin.as_bytes())?;

    let config_path = opencode_config_path(directory);
    let mut config = load_json(&config_path)?;
    if !config.is_object() {
        config = Value::Object(Map::new());
    }
    let reference = format!("file://{}", destination.display());
    let root = config.as_object_mut().unwrap();
    let mut plugins = root
        .remove("plugin")
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    plugins.retain(|value| value.as_str() != Some(&reference));
    plugins.push(Value::String(reference));
    root.insert("plugin".into(), Value::Array(plugins));
    let config_report = write_changed(&config_path, &serialized(&config)?)?;
    let manifest = OpenCodeManifest { original_plugin };
    let _ = write_changed(&manifest_path, &serialized(&serde_json::to_value(manifest).unwrap())?)?;
    Ok(InstallReport {
        changed: plugin_report.changed || config_report.changed,
        backup: plugin_report.backup.or(config_report.backup),
    })
}

pub fn uninstall_opencode(directory: &Path) -> Result<InstallReport, String> {
    let manifest_path = directory.join(".open-island-linux-opencode-manifest.json");
    let Ok(contents) = std::fs::read_to_string(&manifest_path) else {
        return Ok(InstallReport::default());
    };
    let manifest: OpenCodeManifest = serde_json::from_str(&contents).map_err(|error| error.to_string())?;
    let destination = directory.join("plugins/open-island.js");
    let plugin_report = if let Some(original) = manifest.original_plugin {
        write_changed(&destination, original.as_bytes())?
    } else if destination.exists() {
        let backup = directory.join("open-island.js.open-island-uninstall-backup");
        std::fs::copy(&destination, &backup).map_err(|error| error.to_string())?;
        std::fs::remove_file(&destination).map_err(|error| error.to_string())?;
        InstallReport { changed: true, backup: Some(backup) }
    } else {
        InstallReport::default()
    };

    let config_path = opencode_config_path(directory);
    let mut config = load_json(&config_path)?;
    let reference = format!("file://{}", destination.display());
    if let Some(root) = config.as_object_mut() {
        let mut plugins = root
            .remove("plugin")
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        plugins.retain(|value| value.as_str() != Some(&reference));
        if plugins.is_empty() {
            root.remove("plugin");
        } else {
            root.insert("plugin".into(), Value::Array(plugins));
        }
    }
    let config_report = write_changed(&config_path, &serialized(&config)?)?;
    std::fs::remove_file(&manifest_path).map_err(|error| error.to_string())?;
    Ok(InstallReport {
        changed: plugin_report.changed || config_report.changed,
        backup: plugin_report.backup.or(config_report.backup),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("oi-installer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn claude_install_is_idempotent_and_uninstall_preserves_foreign_hooks() {
        let dir = temp_dir("claude");
        let settings = dir.join("settings.json");
        std::fs::write(&settings, r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"/bin/echo sound"}]}]},"theme":"dark"}"#).unwrap();
        install_claude(&dir, "/opt/open island/oi-hooks").unwrap();
        let first = std::fs::read(&settings).unwrap();
        assert!(!install_claude(&dir, "/opt/open island/oi-hooks").unwrap().changed);
        assert_eq!(first, std::fs::read(&settings).unwrap());
        uninstall_claude(&dir).unwrap();
        let root: Value = serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
        assert_eq!(root["theme"], "dark");
        assert_eq!(root["hooks"]["Stop"][0]["hooks"][0]["command"], "/bin/echo sound");
        assert!(!root.to_string().contains("oi-hooks"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn codex_install_and_uninstall_restore_feature_and_new_hooks_file() {
        let dir = temp_dir("codex");
        let original = "[mcp_servers.demo]\ncommand = \"demo\"\n";
        std::fs::write(dir.join("config.toml"), original).unwrap();
        install_codex(&dir, "/opt/oi-hooks").unwrap();
        let first = std::fs::read(dir.join("hooks.json")).unwrap();
        assert!(!install_codex(&dir, "/opt/oi-hooks").unwrap().changed);
        assert_eq!(first, std::fs::read(dir.join("hooks.json")).unwrap());
        assert!(std::fs::read_to_string(dir.join("config.toml")).unwrap().contains("hooks = true"));
        uninstall_codex(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("config.toml")).unwrap(), original);
        assert!(!dir.join("hooks.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opencode_install_is_idempotent_and_uninstall_restores_config() {
        let dir = temp_dir("opencode");
        let source = dir.join("source.js");
        std::fs::write(&source, "export default { id: 'open-island' };\n").unwrap();
        std::fs::write(dir.join("opencode.json"), "{\"update\":\"disable\"}\n").unwrap();
        install_opencode(&dir, &source).unwrap();
        let first = std::fs::read(dir.join("opencode.json")).unwrap();
        assert!(!install_opencode(&dir, &source).unwrap().changed);
        assert_eq!(first, std::fs::read(dir.join("opencode.json")).unwrap());
        assert!(dir.join("plugins/open-island.js").exists());
        uninstall_opencode(&dir).unwrap();
        assert!(!dir.join("plugins/open-island.js").exists());
        let config: Value = serde_json::from_slice(&std::fs::read(dir.join("opencode.json")).unwrap()).unwrap();
        assert_eq!(config["update"], "disable");
        assert!(config.get("plugin").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
