use crate::config::{AppConfig, ToolConfig, expand_tilde};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedTool {
    pub config: ToolConfig,
    pub installed: bool,
    pub resolved_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvConflict {
    pub key: String,
    pub parent_value: String,
    pub configured_value: Option<String>,
}

const KNOWN_AI_ENV_KEYS: &[&str] = &[
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
];

pub fn builtin_tools() -> Vec<ToolConfig> {
    vec![
        ToolConfig {
            id: "claude".into(),
            name: "Claude Code".into(),
            subtitle: "Anthropic terminal coding agent".into(),
            command: "claude".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "agy".into(),
            name: "Antigravity".into(),
            subtitle: "Google Antigravity CLI".into(),
            command: "agy".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "hermes".into(),
            name: "Hermes".into(),
            subtitle: "Hermes Agent CLI".into(),
            command: "hermes".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "rashin".into(),
            name: "Rashin Terminal".into(),
            subtitle: "Ryoku Rashin agent TUI".into(),
            command: "ryoku-rashin terminal".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "opencode".into(),
            name: "OpenCode".into(),
            subtitle: "Open-source AI coding agent".into(),
            command: "opencode".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "gemini".into(),
            name: "Gemini CLI".into(),
            subtitle: "Google Gemini terminal agent".into(),
            command: "gemini".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "codex".into(),
            name: "Codex CLI".into(),
            subtitle: "OpenAI Codex terminal agent".into(),
            command: "codex".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "aider".into(),
            name: "Aider".into(),
            subtitle: "AI pair programming in Git".into(),
            command: "aider".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: false,
        },
        ToolConfig {
            id: "zsh".into(),
            name: "Zsh Shell".into(),
            subtitle: "Plain interactive shell".into(),
            command: "zsh".into(),
            launch_options: String::new(),
            working_dir_override: None,
            builtin: true,
            hidden: true,
        },
    ]
}

/// Appends any built-in tools added in newer versions without touching user ordering or edits.
pub fn merge_missing_builtins(tools: &mut Vec<ToolConfig>) -> bool {
    let existing: HashSet<String> = tools.iter().map(|t| t.id.clone()).collect();
    let mut changed = false;
    for builtin in builtin_tools() {
        if !existing.contains(&builtin.id) {
            tools.push(builtin);
            changed = true;
        }
    }
    changed
}

pub fn extract_executable_token(command: &str) -> Option<String> {
    let tokens = shlex::split(command).unwrap_or_else(|| {
        command
            .split_whitespace()
            .map(std::string::ToString::to_string)
            .collect()
    });
    let mut saw_env = false;
    let mut expect_env_arg = false;
    let mut env_options_done = false;

    for token in tokens {
        if expect_env_arg {
            expect_env_arg = false;
            continue;
        }
        if token == "env" && !saw_env {
            saw_env = true;
            continue;
        }
        if saw_env && !env_options_done {
            if token == "--" {
                env_options_done = true;
                continue;
            }
            if matches!(
                token.as_str(),
                "-u" | "--unset" | "-C" | "--chdir" | "-S" | "--split-string" | "-a" | "--argv0"
            ) {
                expect_env_arg = true;
                continue;
            }
            if token.starts_with('-') {
                continue;
            }
        }
        // Skip leading KEY=VALUE assignments
        if token.contains('=') && !token.starts_with('/') && !token.starts_with("./") {
            continue;
        }
        return Some(token);
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() {
            return meta.permissions().mode() & 0o111 != 0;
        }
    }
    false
}

pub fn resolve_command_binary(command: &str, extra_paths: &[String]) -> Option<PathBuf> {
    let exe = extract_executable_token(command)?;
    let expanded = expand_tilde(&exe);
    if exe.contains('/') {
        return is_executable_file(&expanded).then_some(expanded);
    }

    for dir in extra_paths {
        let candidate = expand_tilde(dir).join(&exe);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }

    if let Some(path_var) = env::var_os("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(&exe);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }

    None
}

pub fn resolve_all_tools(cfg: &AppConfig) -> Vec<ResolvedTool> {
    cfg.tools
        .iter()
        .cloned()
        .map(|tool| {
            let found = resolve_command_binary(&tool.command, &cfg.environment.extra_paths);
            ResolvedTool {
                installed: found.is_some(),
                resolved_path: found.map(|p| p.to_string_lossy().into_owned()),
                config: tool,
            }
        })
        .collect()
}

pub fn visible_tools(cfg: &AppConfig) -> Vec<ResolvedTool> {
    resolve_all_tools(cfg)
        .into_iter()
        .filter(|t| cfg.appearance.show_uninstalled_and_hidden || (t.installed && !t.config.hidden))
        .collect()
}

pub fn find_tool<'a>(cfg: &'a AppConfig, id: &str) -> Option<&'a ToolConfig> {
    cfg.tools.iter().find(|t| t.id == id)
}

pub fn detect_parent_env_conflicts(global_env: &BTreeMap<String, String>) -> Vec<EnvConflict> {
    let mut keys: HashSet<String> = global_env.keys().cloned().collect();
    for k in KNOWN_AI_ENV_KEYS {
        keys.insert((*k).to_string());
    }
    let mut out = Vec::new();
    for key in keys {
        if let Ok(parent_val) = env::var(&key) {
            out.push(EnvConflict {
                configured_value: global_env.get(&key).cloned(),
                key,
                parent_value: parent_val,
            });
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_skips_env_prefixes() {
        assert_eq!(
            extract_executable_token("FOO=1 BAR=2 claude --continue"),
            Some("claude".to_string())
        );
        assert_eq!(
            extract_executable_token("ryoku-rashin terminal"),
            Some("ryoku-rashin".to_string())
        );
        assert_eq!(
            extract_executable_token("env -u ANTHROPIC_API_KEY FOO=1 claude"),
            Some("claude".to_string())
        );
        assert_eq!(
            extract_executable_token("env -i --unset=FOO -- agy --mode plan"),
            Some("agy".to_string())
        );
        assert_eq!(
            extract_executable_token("env -C /tmp hermes"),
            Some("hermes".to_string())
        );
    }

    #[test]
    fn merge_appends_only_missing_builtins() {
        let mut custom = vec![ToolConfig {
            id: "claude".into(),
            name: "My Claude".into(),
            command: "claude".into(),
            launch_options: "--continue".into(),
            builtin: true,
            ..Default::default()
        }];
        let changed = merge_missing_builtins(&mut custom);
        assert!(changed);
        assert_eq!(custom[0].name, "My Claude");
        assert_eq!(custom[0].launch_options, "--continue");
        assert!(custom.iter().any(|t| t.id == "agy"));
        assert!(custom.iter().any(|t| t.id == "hermes"));
    }
}
