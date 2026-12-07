use crate::config::{AppConfig, ExitBehavior, TerminalMode, ToolConfig, expand_tilde};
use crate::registry::resolve_command_binary;
use serde::Serialize;
use std::collections::BTreeMap;
use std::env;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub struct LaunchContext {
    pub process_cwd: PathBuf,
    pub from_desktop: bool,
    pub cli_dir_override: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaunchPlan {
    pub tool_id: String,
    pub tool_name: String,
    pub working_dir: PathBuf,
    pub expanded_command: String,
    pub zsh_script: String,
    pub terminal_program: String,
    pub terminal_args: Vec<String>,
    pub env_overrides: BTreeMap<String, String>,
}

/// Resolves which working directory an AI launch should start in.
///
/// Precedence:
/// 1. Per-tool `working_dir_override` (if non-empty)
/// 2. Explicit active/CLI directory (`--dir` or changed in UI path bar)
/// 3. If launched from desktop (`--desktop`) and `!always_use_cwd`: `general.default_dir`
/// 4. Process `cwd`
pub fn resolve_working_dir(
    cfg: &AppConfig,
    tool: &ToolConfig,
    ctx: &LaunchContext,
) -> PathBuf {
    if let Some(ref ov) = tool.working_dir_override {
        let trimmed = ov.trim();
        if !trimmed.is_empty() {
            return expand_tilde(trimmed);
        }
    }
    if let Some(ref cli_dir) = ctx.cli_dir_override {
        return cli_dir.clone();
    }
    if ctx.from_desktop && !cfg.general.always_use_cwd {
        return expand_tilde(&cfg.general.default_dir);
    }
    ctx.process_cwd.clone()
}

/// Resolves the initial directory displayed in the GUI path bar.
pub fn initial_gui_dir(cfg: &AppConfig, ctx: &LaunchContext) -> PathBuf {
    if let Some(ref cli_dir) = ctx.cli_dir_override {
        return cli_dir.clone();
    }
    if ctx.from_desktop && !cfg.general.always_use_cwd {
        return expand_tilde(&cfg.general.default_dir);
    }
    ctx.process_cwd.clone()
}

/// Expands Steam-style launch options around the tool's base command.
///
/// - Empty options -> `<base_command>`
/// - Contains `%command%` -> replaces `%command%` with `<base_command>`
/// - Otherwise -> `<base_command> <launch_options>`
pub fn expand_launch_options(
    base_command: &str,
    launch_options: &str,
    extra_trailing_args: &[String],
) -> String {
    let base = base_command.trim();
    let opts = launch_options.trim();

    let mut cmd = if opts.is_empty() {
        base.to_string()
    } else if opts.contains("%command%") {
        opts.replace("%command%", base)
    } else {
        format!("{base} {opts}")
    };

    for arg in extra_trailing_args {
        let quoted = shlex::try_quote(arg)
            .map(|cow| cow.into_owned())
            .unwrap_or_else(|_| arg.clone());
        cmd.push(' ');
        cmd.push_str(&quoted);
    }

    cmd
}

pub fn is_valid_env_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with(|c: char| c.is_ascii_digit())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn build_zsh_script(
    working_dir: &Path,
    expanded_command: &str,
    cfg: &AppConfig,
) -> String {
    let dir_str = working_dir.to_string_lossy();
    let quoted_dir = shlex::try_quote(&dir_str)
        .map(|cow| cow.into_owned())
        .unwrap_or_else(|_| format!("'{}'", dir_str.replace('\'', "'\\''")));

    let mut exports: Vec<String> = Vec::new();
    for (key, val) in &cfg.environment.global_env {
        if is_valid_env_key(key) {
            let quoted_val = shlex::try_quote(val)
                .map(|cow| cow.into_owned())
                .unwrap_or_else(|_| format!("'{}'", val.replace('\'', "'\\''")));
            exports.push(format!("export {key}={quoted_val}"));
        }
    }

    let extra_path_parts: Vec<String> = cfg
        .environment
        .extra_paths
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| expand_tilde(s).to_string_lossy().into_owned())
        .collect();
    if !extra_path_parts.is_empty() {
        let joined = extra_path_parts.join(":");
        let quoted_extra = shlex::try_quote(&joined)
            .map(|cow| cow.into_owned())
            .unwrap_or_else(|_| format!("'{}'", joined.replace('\'', "'\\''")));
        exports.push(format!("export PATH={quoted_extra}:\"$PATH\""));
    }

    let core = if exports.is_empty() {
        format!("cd {quoted_dir} && {expanded_command}")
    } else {
        let export_block = exports.join("; ");
        format!("cd {quoted_dir} && {{ {export_block}; {expanded_command}; }}")
    };

    match cfg.general.exit_behavior {
        ExitBehavior::InteractiveZsh => format!("{core}; exec zsh"),
        ExitBehavior::CloseTerminal => core,
    }
}

pub fn build_env_overrides(cfg: &AppConfig) -> BTreeMap<String, String> {
    let mut env_map = cfg.environment.global_env.clone();

    if !cfg.environment.extra_paths.is_empty() {
        let mut seen = std::collections::HashSet::new();
        let mut parts: Vec<PathBuf> = Vec::new();
        for s in &cfg.environment.extra_paths {
            if !s.trim().is_empty() {
                let p = expand_tilde(s);
                if seen.insert(p.clone()) {
                    parts.push(p);
                }
            }
        }

        if let Some(current_path) = env::var_os("PATH") {
            for p in env::split_paths(&current_path) {
                if seen.insert(p.clone()) {
                    parts.push(p);
                }
            }
        }

        if let Ok(joined) = env::join_paths(parts) {
            env_map.insert("PATH".to_string(), joined.to_string_lossy().into_owned());
        }
    }

    env_map
}

pub fn terminal_args_for_binary(
    bin: &str,
    dir_str: &str,
    title: &str,
    zsh_script: &str,
) -> (String, Vec<String>) {
    let base = Path::new(bin)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(bin);
    match base {
        "ryoku-app" => (
            bin.to_string(),
            vec![
                "terminal".into(),
                "--".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "kitty" => (
            bin.to_string(),
            vec![
                "--directory".into(),
                dir_str.into(),
                "--title".into(),
                title.into(),
                "--".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "alacritty" => (
            bin.to_string(),
            vec![
                "--working-directory".into(),
                dir_str.into(),
                "--title".into(),
                title.into(),
                "-e".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "ghostty" => (
            bin.to_string(),
            vec![
                format!("--working-directory={dir_str}"),
                format!("--title={title}"),
                "-e".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "foot" => (
            bin.to_string(),
            vec![
                "--working-directory".into(),
                dir_str.into(),
                "--title".into(),
                title.into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "wezterm" => (
            bin.to_string(),
            vec![
                "start".into(),
                "--cwd".into(),
                dir_str.into(),
                "--".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "konsole" => (
            bin.to_string(),
            vec![
                "--workdir".into(),
                dir_str.into(),
                "-e".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        "gnome-terminal" => (
            bin.to_string(),
            vec![
                format!("--working-directory={dir_str}"),
                "--".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.into(),
            ],
        ),
        _ => (
            bin.to_string(),
            vec!["-e".into(), "zsh".into(), "-ic".into(), zsh_script.into()],
        ),
    }
}

pub fn detect_system_terminal(
    extra_paths: &[String],
    dir_str: &str,
    title: &str,
    zsh_script: &str,
) -> (String, Vec<String>) {
    if resolve_command_binary("ryoku-app", extra_paths).is_some() {
        return terminal_args_for_binary("ryoku-app", dir_str, title, zsh_script);
    }
    if let Ok(term_env) = env::var("TERMINAL") {
        let trimmed = term_env.trim();
        if !trimmed.is_empty() && resolve_command_binary(trimmed, extra_paths).is_some() {
            return terminal_args_for_binary(trimmed, dir_str, title, zsh_script);
        }
    }
    for cand in [
        "kitty",
        "ghostty",
        "alacritty",
        "foot",
        "wezterm",
        "konsole",
        "gnome-terminal",
        "xterm",
    ] {
        if resolve_command_binary(cand, extra_paths).is_some() {
            return terminal_args_for_binary(cand, dir_str, title, zsh_script);
        }
    }
    terminal_args_for_binary("kitty", dir_str, title, zsh_script)
}

pub fn build_launch_plan(
    cfg: &AppConfig,
    tool: &ToolConfig,
    ctx: &LaunchContext,
    extra_trailing_args: &[String],
) -> Result<LaunchPlan, String> {
    let working_dir = resolve_working_dir(cfg, tool, ctx);
    if !working_dir.is_dir() {
        return Err(format!(
            "Starting directory does not exist: {}",
            working_dir.display()
        ));
    }

    let expanded_command =
        expand_launch_options(&tool.command, &tool.launch_options, extra_trailing_args);
    let zsh_script = build_zsh_script(&working_dir, &expanded_command, cfg);
    let dir_str = working_dir.to_string_lossy().into_owned();
    let title = format!("AI: {}", tool.name);
    let env_overrides = build_env_overrides(cfg);

    let kitty_bin = || {
        resolve_command_binary("kitty", &cfg.environment.extra_paths)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "kitty".to_string())
    };

    let (terminal_program, terminal_args) = match cfg.terminal.mode {
        TerminalMode::AutoSystem => detect_system_terminal(
            &cfg.environment.extra_paths,
            &dir_str,
            &title,
            &zsh_script,
        ),
        TerminalMode::KittyWindow => (
            kitty_bin(),
            vec![
                "--directory".into(),
                dir_str,
                "--title".into(),
                title,
                "--".into(),
                "zsh".into(),
                "-ic".into(),
                zsh_script.clone(),
            ],
        ),
        TerminalMode::KittyTab => {
            let mut args = vec![
                "@".into(),
                "launch".into(),
                "--type=tab".into(),
                "--cwd".into(),
                dir_str,
                "--title".into(),
                title,
            ];
            for (k, v) in &env_overrides {
                args.push("--env".into());
                args.push(format!("{k}={v}"));
            }
            args.extend(["zsh".into(), "-ic".into(), zsh_script.clone()]);
            (kitty_bin(), args)
        }
        TerminalMode::CustomTemplate => {
            let quoted_script = shlex::try_quote(&zsh_script)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| zsh_script.clone());
            let quoted_dir = shlex::try_quote(&dir_str)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| dir_str.clone());
            let quoted_title = shlex::try_quote(&title)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| title.clone());
            let rendered = cfg
                .terminal
                .custom_command
                .replace("{dir}", &quoted_dir)
                .replace("{title}", &quoted_title)
                .replace("{cmd}", &expanded_command)
                .replace("{shell_cmd}", &quoted_script);
            let mut parts = shlex::split(&rendered)
                .ok_or_else(|| format!("Invalid custom terminal template: {rendered}"))?;
            if parts.is_empty() {
                return Err("Custom terminal command cannot be empty".to_string());
            }
            let prog = parts.remove(0);
            (prog, parts)
        }
    };

    Ok(LaunchPlan {
        tool_id: tool.id.clone(),
        tool_name: tool.name.clone(),
        working_dir,
        expanded_command,
        zsh_script,
        terminal_program,
        terminal_args,
        env_overrides,
    })
}

pub fn execute_launch(cfg: &AppConfig, plan: &LaunchPlan) -> Result<(), String> {
    if cfg.terminal.mode == TerminalMode::KittyTab {
        let tab_status = Command::new(&plan.terminal_program)
            .args(&plan.terminal_args)
            .envs(&plan.env_overrides)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        if matches!(tab_status, Ok(st) if st.success()) {
            return Ok(());
        }

        // Fall back to auto-detected system terminal if no kitty remote socket is active.
        let (fb_prog, fb_args) = detect_system_terminal(
            &cfg.environment.extra_paths,
            &plan.working_dir.to_string_lossy(),
            &format!("AI: {}", plan.tool_name),
            &plan.zsh_script,
        );
        let mut fallback = Command::new(fb_prog);
        fallback
            .args(fb_args)
            .envs(&plan.env_overrides)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        fallback
            .spawn()
            .map_err(|e| format!("Failed to launch fallback terminal: {e}"))?;
        return Ok(());
    }

    let mut cmd = Command::new(&plan.terminal_program);
    cmd.args(&plan.terminal_args)
        .envs(&plan.env_overrides)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);

    cmd.spawn().map_err(|e| {
        format!(
            "Failed to launch {} ({}): {e}",
            plan.tool_name, plan.terminal_program
        )
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_launch_options_expand_trailing_and_placeholder() {
        assert_eq!(expand_launch_options("claude", "", &[]), "claude");
        assert_eq!(
            expand_launch_options("claude", "--continue --model opus", &[]),
            "claude --continue --model opus"
        );
        assert_eq!(
            expand_launch_options("agy", "FOO=bar %command% -c", &[]),
            "FOO=bar agy -c"
        );
        assert_eq!(
            expand_launch_options(
                "hermes",
                "--continue --no-restore-cwd",
                &["--query".to_string(), "hello world".to_string()]
            ),
            "hermes --continue --no-restore-cwd --query 'hello world'"
        );
    }

    #[test]
    fn working_dir_precedence_respects_cwd_desktop_and_override() {
        let mut cfg = AppConfig::default();
        cfg.general.default_dir = "/tmp".to_string();
        let mut tool = ToolConfig {
            id: "claude".into(),
            name: "Claude".into(),
            command: "claude".into(),
            ..Default::default()
        };

        let terminal_ctx = LaunchContext {
            process_cwd: PathBuf::from("/var"),
            from_desktop: false,
            cli_dir_override: None,
        };
        assert_eq!(resolve_working_dir(&cfg, &tool, &terminal_ctx), PathBuf::from("/var"));

        let desktop_ctx = LaunchContext {
            process_cwd: PathBuf::from("/var"),
            from_desktop: true,
            cli_dir_override: None,
        };
        assert_eq!(resolve_working_dir(&cfg, &tool, &desktop_ctx), PathBuf::from("/tmp"));

        cfg.general.always_use_cwd = true;
        assert_eq!(resolve_working_dir(&cfg, &tool, &desktop_ctx), PathBuf::from("/var"));

        tool.working_dir_override = Some("/".to_string());
        assert_eq!(resolve_working_dir(&cfg, &tool, &desktop_ctx), PathBuf::from("/"));
    }

    #[test]
    fn terminal_args_cover_common_arch_terminals() {
        let (p1, a1) = terminal_args_for_binary("kitty", "/tmp", "AI", "echo hi");
        assert_eq!(p1, "kitty");
        assert_eq!(a1[0], "--directory");

        let (p2, a2) = terminal_args_for_binary("/usr/bin/alacritty", "/tmp", "AI", "echo hi");
        assert_eq!(p2, "/usr/bin/alacritty");
        assert_eq!(a2[0], "--working-directory");

        let (p3, a3) = terminal_args_for_binary("ghostty", "/tmp", "AI", "echo hi");
        assert_eq!(p3, "ghostty");
        assert!(a3[0].starts_with("--working-directory="));
    }

    #[test]
    fn zsh_script_and_kitty_tab_preserve_env_and_extra_paths() {
        let mut cfg = AppConfig::default();
        cfg.terminal.mode = TerminalMode::KittyTab;
        cfg.environment
            .global_env
            .insert("MY_API_KEY".into(), "secret value".into());
        cfg.environment
            .global_env
            .insert("BAD-KEY".into(), "ignored".into());
        cfg.environment.extra_paths = vec!["/opt/custom/bin".into()];

        let tool = ToolConfig {
            id: "claude".into(),
            name: "Claude Code".into(),
            command: "claude".into(),
            ..Default::default()
        };
        let ctx = LaunchContext {
            process_cwd: PathBuf::from("/tmp"),
            from_desktop: false,
            cli_dir_override: None,
        };

        let plan = build_launch_plan(&cfg, &tool, &ctx, &[]).unwrap();
        assert!(plan.zsh_script.contains("export MY_API_KEY='secret value'"));
        assert!(!plan.zsh_script.contains("BAD-KEY"));
        assert!(plan.zsh_script.contains("export PATH=/opt/custom/bin:\"$PATH\""));
        assert!(plan.terminal_args.contains(&"--env".to_string()));
        assert!(plan
            .terminal_args
            .iter()
            .any(|a| a == "MY_API_KEY=secret value"));
    }
}
