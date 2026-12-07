mod cli;
mod config;
mod gui;
mod launcher;
mod registry;
mod settings_dialog;
mod theme;
mod updater;

use clap::Parser;
use cli::{Cli, Command, ConfigAction};
use config::{AppConfig, ToolConfig};
use launcher::{LaunchContext, build_launch_plan, execute_launch};
use registry::{find_tool, resolve_all_tools, visible_tools};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let process_cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let cli = Cli::parse();

    let cfg = match AppConfig::load_or_init() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    match cli.command {
        None => {
            let ctx = LaunchContext {
                process_cwd,
                from_desktop: cli.desktop,
                cli_dir_override: cli.dir,
            };
            let code = gui::run_gui(cfg, ctx, cli.self_test);
            ExitCode::from(code as u8)
        }
        Some(Command::Gui { desktop, dir }) => {
            let ctx = LaunchContext {
                process_cwd,
                from_desktop: desktop || cli.desktop,
                cli_dir_override: dir.or(cli.dir),
            };
            let code = gui::run_gui(cfg, ctx, cli.self_test);
            ExitCode::from(code as u8)
        }
        Some(Command::List { all, json }) => {
            let list = if all {
                resolve_all_tools(&cfg)
            } else {
                visible_tools(&cfg)
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&list).unwrap());
            } else {
                for item in list {
                    let status = if item.installed { "installed" } else { "missing" };
                    let opts = if item.config.launch_options.trim().is_empty() {
                        String::new()
                    } else {
                        format!(" [opts: {}]", item.config.launch_options.trim())
                    };
                    println!(
                        "{:<10} {:<16} ({}) -> {}{}",
                        item.config.id,
                        item.config.name,
                        status,
                        item.resolved_path
                            .as_deref()
                            .unwrap_or(&item.config.command),
                        opts
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Some(Command::Run {
            id,
            dir,
            dry_run,
            extra_args,
        }) => {
            let Some(tool) = find_tool(&cfg, &id) else {
                eprintln!("error: unknown tool '{id}'. Run `ai-clipick list --all` to see IDs.");
                return ExitCode::FAILURE;
            };
            let ctx = LaunchContext {
                process_cwd,
                from_desktop: false,
                cli_dir_override: dir.or(cli.dir),
            };
            match build_launch_plan(&cfg, tool, &ctx, &extra_args) {
                Ok(plan) => {
                    if dry_run {
                        println!("{}", serde_json::to_string_pretty(&plan).unwrap());
                        ExitCode::SUCCESS
                    } else if let Err(e) = execute_launch(&cfg, &plan) {
                        eprintln!("error: {e}");
                        ExitCode::FAILURE
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Add {
            id,
            name,
            cmd,
            desc,
            launch_options,
            dir,
        }) => {
            let mut cfg = cfg;
            let entry = ToolConfig {
                id: id.clone(),
                name,
                subtitle: desc,
                command: cmd,
                launch_options,
                working_dir_override: dir,
                builtin: false,
                hidden: false,
            };
            upsert_tool(&mut cfg, entry);
            if let Err(e) = cfg.save() {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
            println!("Saved '{id}' in {}", AppConfig::config_path().display());
            ExitCode::SUCCESS
        }
        Some(Command::Remove { id }) => {
            let mut cfg = cfg;
            if let Some(t) = cfg.tools.iter().find(|t| t.id == id)
                && t.builtin
            {
                eprintln!("error: '{id}' is built-in; hide it in Settings instead.");
                return ExitCode::FAILURE;
            }
            let before = cfg.tools.len();
            cfg.tools.retain(|t| t.id != id);
            if cfg.tools.len() == before {
                eprintln!("error: no custom tool '{id}' found.");
                return ExitCode::FAILURE;
            }
            if let Err(e) = cfg.save() {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
            println!("Removed '{id}'.");
            ExitCode::SUCCESS
        }
        Some(Command::Config { action }) => match action {
            ConfigAction::Path => {
                println!("{}", AppConfig::config_path().display());
                ExitCode::SUCCESS
            }
        },
        Some(Command::Update { check, dry_run }) => {
            if dry_run {
                println!(
                    "Current: v{} ({})\nCommand: {}",
                    updater::current_version(),
                    updater::current_short_sha(),
                    updater::ONE_LINE_INSTALL_CMD
                );
                return ExitCode::SUCCESS;
            }
            if check {
                match updater::check_for_updates() {
                    Ok(updater::UpdateCheck::UpToDate { sha }) => {
                        println!(
                            "AI-CliPick v{} ({}) is up to date.",
                            updater::current_version(),
                            updater::short_sha(&sha)
                        );
                        ExitCode::SUCCESS
                    }
                    Ok(updater::UpdateCheck::UpdateAvailable {
                        local_sha,
                        remote_sha,
                    }) => {
                        println!(
                            "Update available: {} -> {}. Run `ai-clipick update` to install.",
                            updater::short_sha(&local_sha),
                            updater::short_sha(&remote_sha)
                        );
                        ExitCode::SUCCESS
                    }
                    Ok(updater::UpdateCheck::UnknownLocal { remote_sha }) => {
                        println!(
                            "Latest on GitHub: {} (local commit unknown). Run `ai-clipick update` to reinstall.",
                            updater::short_sha(&remote_sha)
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        ExitCode::FAILURE
                    }
                }
            } else {
                match updater::run_one_line_installer() {
                    Ok(out) => {
                        if !out.is_empty() {
                            println!("{out}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        ExitCode::FAILURE
                    }
                }
            }
        }
    }
}

fn upsert_tool(cfg: &mut AppConfig, entry: ToolConfig) {
    if let Some(existing) = cfg.tools.iter_mut().find(|t| t.id == entry.id) {
        existing.name = entry.name;
        existing.subtitle = entry.subtitle;
        existing.command = entry.command;
        existing.launch_options = entry.launch_options;
        existing.working_dir_override = entry.working_dir_override;
        existing.hidden = false;
    } else {
        cfg.tools.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_tool_preserves_builtin_flag() {
        let mut cfg = AppConfig::default();
        assert!(cfg.tools.iter().find(|t| t.id == "claude").unwrap().builtin);

        upsert_tool(
            &mut cfg,
            ToolConfig {
                id: "claude".into(),
                name: "Claude Custom".into(),
                subtitle: "Updated".into(),
                command: "claude".into(),
                launch_options: "--continue".into(),
                working_dir_override: None,
                builtin: false,
                hidden: false,
            },
        );

        let claude = cfg.tools.iter().find(|t| t.id == "claude").unwrap();
        assert!(claude.builtin);
        assert_eq!(claude.launch_options, "--continue");
    }
}
