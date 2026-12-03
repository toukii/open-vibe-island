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

//! Port of `WorkspaceNameResolver.swift` and `HexEscapedUTF8.swift`
//! (Foundation-free).

/// Decodes C/Python-style `\xHH` byte escapes into UTF-8 text
/// (`HexEscapedUTF8.decodeIfNeeded`). Returns the input unchanged when no
/// decodable escape sequence is present.
pub fn decode_hex_escaped_utf8(input: &str) -> String {
    let trimmed = strip_python_bytes_literal(input);
    let bytes = decode_hex_escapes(trimmed);
    match bytes {
        Some(bytes) if !bytes.is_empty() => match String::from_utf8(bytes) {
            Ok(text) if !text.is_empty() => text,
            _ => input.to_string(),
        },
        _ => input.to_string(),
    }
}

fn strip_python_bytes_literal(input: &str) -> &str {
    if input.len() >= 3 {
        for (prefix, suffix) in [("b'", "'"), ("b\"", "\"")] {
            if let Some(body) = input.strip_prefix(prefix) {
                if let Some(stripped) = body.strip_suffix(suffix) {
                    return stripped;
                }
            }
        }
    }
    input
}

fn decode_hex_escapes(input: &str) -> Option<Vec<u8>> {
    let lower_contains_escape = input.contains("\\x") || input.contains("\\X");
    if !lower_contains_escape {
        return None;
    }

    let bytes = input.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    let mut saw_escape = false;

    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 4 <= bytes.len() {
            let x = bytes[index + 1];
            if x == b'x' || x == b'X' {
                let high = hex_digit(bytes[index + 2]);
                let low = hex_digit(bytes[index + 3]);
                if let (Some(high), Some(low)) = (high, low) {
                    decoded.push(high * 16 + low);
                    saw_escape = true;
                    index += 4;
                    continue;
                }
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }

    if saw_escape {
        Some(decoded)
    } else {
        None
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Port of `WorkspaceNameResolver`: derives the workspace display name and
/// worktree branch from the agent's working directory.
pub struct WorkspaceNameResolver;

impl WorkspaceNameResolver {
    const WORKTREE_MARKERS: [&str; 2] = ["/.claude/worktrees/", "/.git/worktrees/"];

    pub fn workspace_name(cwd: &str) -> String {
        let normalized = decode_hex_escaped_utf8(cwd);
        let standardized = standardize_path(&normalized);

        for marker in Self::WORKTREE_MARKERS {
            if let Some(position) = find(standardized.as_str(), marker) {
                let project_path = &standardized[..position];
                let project_name = last_path_component(project_path);
                let project_name = decode_hex_escaped_utf8(&project_name);
                if !project_name.is_empty() {
                    return project_name;
                }
            }
        }

        let name = decode_hex_escaped_utf8(&last_path_component(&normalized));
        if name.is_empty() {
            "Workspace".to_string()
        } else {
            name
        }
    }

    pub fn worktree_branch(cwd: &str) -> Option<String> {
        let standardized = standardize_path(cwd);
        for marker in Self::WORKTREE_MARKERS {
            if let Some(position) = find(standardized.as_str(), marker) {
                let after = &standardized[position + marker.len()..];
                let branch = after.trim_matches('/').replace('+', "/");
                return if branch.is_empty() {
                    None
                } else {
                    Some(branch)
                };
            }
        }
        None
    }
}

/// Foundation's `URL(fileURLWithPath:).standardizedFileURL.path` — collapses
/// "//" and resolves "/./" and "/../" lexically.
fn standardize_path(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let absolute = path.starts_with('/');
    let mut components: Vec<&str> = Vec::new();
    for component in path.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                if !components.is_empty() && *components.last().unwrap() != ".." {
                    components.pop();
                } else if !absolute {
                    components.push("..");
                }
            }
            other => components.push(other),
        }
    }
    let joined = components.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

fn last_path_component(path: &str) -> String {
    let standardized = standardize_path(path);
    standardized
        .rsplit('/')
        .find(|component| !component.is_empty())
        .unwrap_or(if standardized == "/" { "/" } else { "" })
        .to_string()
}

fn find(haystack: &str, needle: &str) -> Option<usize> {
    haystack.find(needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_name_uses_last_component() {
        assert_eq!(WorkspaceNameResolver::workspace_name("/tmp/demo-repo"), "demo-repo");
        // Foundation's lastPathComponent of "/" is "/", so the "Workspace"
        // fallback only fires when the component is truly empty (Swift
        // WorkspaceNameResolver.workspaceName).
        assert_eq!(WorkspaceNameResolver::workspace_name("/"), "/");
        assert_eq!(WorkspaceNameResolver::workspace_name(""), "Workspace");
    }

    #[test]
    fn workspace_name_prefers_project_before_worktree_marker() {
        // Mirrors WorkspaceNameResolverTests.gitBranchPrefersClaudeWorktreePathBranch:
        // "+" in the worktree directory name decodes back to "/" in the branch;
        // "-" stays literal.
        let cwd = "/tmp/open-island/.claude/worktrees/feat+v8-design";
        assert_eq!(WorkspaceNameResolver::workspace_name(cwd), "open-island");
        assert_eq!(
            WorkspaceNameResolver::worktree_branch(cwd).as_deref(),
            Some("feat/v8-design")
        );
        let hyphen_cwd = "/Users/u/open-island/.claude/worktrees/feature-island";
        assert_eq!(
            WorkspaceNameResolver::worktree_branch(hyphen_cwd).as_deref(),
            Some("feature-island")
        );
    }

    #[test]
    fn decodes_hex_escaped_utf8_paths() {
        // \xe8\xa8\xba\xe7\x99\x82 == 診療
        let escaped = "/tmp/\\xe8\\xa8\\xba\\xe7\\x99\\x82";
        assert_eq!(WorkspaceNameResolver::workspace_name(escaped), "診療");
    }

    #[test]
    fn plain_ascii_paths_are_untouched() {
        assert_eq!(decode_hex_escaped_utf8("/tmp/foo\\bar"), "/tmp/foo\\bar");
    }
}
