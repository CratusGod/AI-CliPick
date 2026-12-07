use crate::config::{AppConfig, ExitBehavior, TerminalMode, ToolConfig, collapse_tilde, default_starting_dir, expand_tilde};
use crate::launcher::expand_launch_options;
use crate::registry::{builtin_tools, detect_parent_env_conflicts, resolve_command_binary};
use crate::updater::{self, UpdateCheck};
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;

pub fn open_settings(
    parent: &adw::ApplicationWindow,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
    restart_info: (bool, PathBuf),
) -> adw::PreferencesDialog {
    let dialog = adw::PreferencesDialog::builder()
        .title("AI-CliPick Settings")
        .content_width(620)
        .content_height(600)
        .search_enabled(false)
        .build();

    build_paths_terminal_page(&dialog, parent, cfg.clone(), on_change.clone(), restart_info);
    build_tools_page(&dialog, parent, cfg.clone(), on_change.clone());
    build_environment_page(&dialog, cfg.clone(), on_change.clone());
    build_appearance_page(&dialog, cfg, on_change);

    dialog.present(Some(parent));
    dialog
}

fn save_and_refresh(
    dialog: &adw::PreferencesDialog,
    cfg: &Rc<RefCell<AppConfig>>,
    on_change: &Rc<dyn Fn()>,
) {
    if let Err(err) = cfg.borrow().save() {
        dialog.add_toast(adw::Toast::new(&err));
    }
    on_change();
}

fn pick_folder(
    parent: &adw::ApplicationWindow,
    title: &str,
    initial: Option<&str>,
    on_picked: impl Fn(String) + 'static,
) {
    let file_dialog = gtk4::FileDialog::builder().title(title).modal(true).build();
    if let Some(dir_str) = initial {
        let p = expand_tilde(dir_str);
        if p.is_dir() {
            file_dialog.set_initial_folder(Some(&gio::File::for_path(p)));
        }
    }
    file_dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path()
        {
            on_picked(path.to_string_lossy().into_owned());
        }
    });
}

fn esc(s: &str) -> String {
    gtk4::glib::markup_escape_text(s).to_string()
}

fn build_paths_terminal_page(
    dialog: &adw::PreferencesDialog,
    parent_win: &adw::ApplicationWindow,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
    restart_info: (bool, PathBuf),
) {
    let page = adw::PreferencesPage::builder()
        .title("General")
        .icon_name("folder-symbolic")
        .build();

    let dir_group = adw::PreferencesGroup::builder()
        .title("Starting Directory")
        .description("Used when opened from the App Launcher or Dock. Running ai-clipick from a folder uses that folder automatically.")
        .build();

    let default_dir_row = adw::ActionRow::builder()
        .title("Default Desktop Directory")
        .subtitle(&esc(&collapse_tilde(&expand_tilde(&cfg.borrow().general.default_dir))))
        .build();

    let pick_btn = gtk4::Button::builder()
        .icon_name("folder-open-symbolic")
        .valign(gtk4::Align::Center)
        .tooltip_text("Browse folder")
        .css_classes(["flat"])
        .build();
    let reset_btn = gtk4::Button::builder()
        .icon_name("edit-undo-symbolic")
        .valign(gtk4::Align::Center)
        .tooltip_text("Reset to ~/AI")
        .css_classes(["flat"])
        .build();

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let parent_win = parent_win.clone();
        let row_ref = default_dir_row.clone();
        pick_btn.connect_clicked(move |_| {
            let current = cfg.borrow().general.default_dir.clone();
            let cfg = cfg.clone();
            let on_change = on_change.clone();
            let dialog = dialog.clone();
            let row_ref = row_ref.clone();
            pick_folder(&parent_win, "Choose Default Starting Directory", Some(&current), move |picked| {
                cfg.borrow_mut().general.default_dir = picked.clone();
                row_ref.set_subtitle(&esc(&collapse_tilde(&expand_tilde(&picked))));
                save_and_refresh(&dialog, &cfg, &on_change);
            });
        });
    }

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let row_ref = default_dir_row.clone();
        reset_btn.connect_clicked(move |_| {
            let def = default_starting_dir();
            cfg.borrow_mut().general.default_dir = def.clone();
            row_ref.set_subtitle(&esc(&collapse_tilde(&expand_tilde(&def))));
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }

    default_dir_row.add_suffix(&pick_btn);
    default_dir_row.add_suffix(&reset_btn);
    dir_group.add(&default_dir_row);

    let always_cwd_row = adw::SwitchRow::builder()
        .title("Always Use Process Working Directory")
        .subtitle("Even when opened from the desktop icon, inherit the launcher process directory instead of the default path")
        .active(cfg.borrow().general.always_use_cwd)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        always_cwd_row.connect_active_notify(move |row| {
            cfg.borrow_mut().general.always_use_cwd = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }
    dir_group.add(&always_cwd_row);
    page.add(&dir_group);

    let term_group = adw::PreferencesGroup::builder()
        .title("Terminal &amp; Launch Behavior")
        .build();

    let modes = gtk4::StringList::new(&[
        "Auto-detect System Terminal",
        "Kitty New Window",
        "Kitty Tab (fallback to window)",
        "Custom Command Template",
    ]);
    let initial_mode_idx = match cfg.borrow().terminal.mode {
        TerminalMode::AutoSystem => 0,
        TerminalMode::KittyWindow => 1,
        TerminalMode::KittyTab => 2,
        TerminalMode::CustomTemplate => 3,
    };
    let mode_row = adw::ComboRow::builder()
        .title("Terminal Launcher")
        .model(&modes)
        .selected(initial_mode_idx)
        .build();

    let custom_cmd_row = adw::EntryRow::builder()
        .title("Custom Template (placeholders pre-quoted: {dir}, {title}, {cmd}, {shell_cmd})")
        .text(&cfg.borrow().terminal.custom_command)
        .show_apply_button(true)
        .sensitive(initial_mode_idx == 3)
        .build();

    let custom_cmd_dirty = Rc::new(Cell::new(false));

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let custom_cmd_row_ref = custom_cmd_row.clone();
        mode_row.connect_selected_notify(move |row| {
            let sel = row.selected();
            let mode = match sel {
                0 => TerminalMode::AutoSystem,
                1 => TerminalMode::KittyWindow,
                2 => TerminalMode::KittyTab,
                _ => TerminalMode::CustomTemplate,
            };
            cfg.borrow_mut().terminal.mode = mode;
            custom_cmd_row_ref.set_sensitive(sel == 3);
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }

    {
        let cfg = cfg.clone();
        let custom_cmd_dirty = custom_cmd_dirty.clone();
        custom_cmd_row.connect_changed(move |row| {
            cfg.borrow_mut().terminal.custom_command = row.text().to_string();
            custom_cmd_dirty.set(true);
        });
    }
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let custom_cmd_dirty = custom_cmd_dirty.clone();
        custom_cmd_row.connect_apply(move |_| {
            if custom_cmd_dirty.replace(false) {
                save_and_refresh(&dialog, &cfg, &on_change);
            }
        });
    }
    {
        let focus_ctrl = gtk4::EventControllerFocus::new();
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let custom_cmd_dirty = custom_cmd_dirty.clone();
        focus_ctrl.connect_leave(move |_| {
            if custom_cmd_dirty.replace(false) {
                save_and_refresh(&dialog, &cfg, &on_change);
            }
        });
        custom_cmd_row.add_controller(focus_ctrl);
    }
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog_ref = dialog.clone();
        let custom_cmd_dirty = custom_cmd_dirty.clone();
        dialog.connect_closed(move |_| {
            if custom_cmd_dirty.replace(false) {
                save_and_refresh(&dialog_ref, &cfg, &on_change);
            }
        });
    }

    term_group.add(&mode_row);
    term_group.add(&custom_cmd_row);

    let exit_options = gtk4::StringList::new(&[
        "Drop into interactive zsh shell",
        "Close terminal window immediately",
    ]);
    let exit_idx = match cfg.borrow().general.exit_behavior {
        ExitBehavior::InteractiveZsh => 0,
        ExitBehavior::CloseTerminal => 1,
    };
    let exit_row = adw::ComboRow::builder()
        .title("After AI CLI Exits")
        .model(&exit_options)
        .selected(exit_idx)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        exit_row.connect_selected_notify(move |row| {
            let beh = if row.selected() == 0 {
                ExitBehavior::InteractiveZsh
            } else {
                ExitBehavior::CloseTerminal
            };
            cfg.borrow_mut().general.exit_behavior = beh;
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }
    term_group.add(&exit_row);

    let close_row = adw::SwitchRow::builder()
        .title("Close Launcher After Clicking an AI")
        .subtitle("Turn off to keep the launcher open for starting multiple AIs")
        .active(cfg.borrow().general.close_on_launch)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        close_row.connect_active_notify(move |row| {
            cfg.borrow_mut().general.close_on_launch = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }
    term_group.add(&close_row);
    page.add(&term_group);

    let update_group = adw::PreferencesGroup::builder()
        .title("Updates")
        .description("Reinstalls the latest commit from GitHub in place using the single-command installer.")
        .build();

    let version_row = adw::ActionRow::builder()
        .title(&esc(&format!("AI-CliPick v{}", updater::current_version())))
        .subtitle(&esc(&format!(
            "Installed build: {}",
            updater::current_short_sha()
        )))
        .build();

    let spinner = gtk4::Spinner::builder()
        .valign(gtk4::Align::Center)
        .visible(false)
        .build();
    let check_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Check GitHub for updates")
        .build();
    let update_btn = gtk4::Button::builder()
        .label("Update")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Reinstall latest version from GitHub")
        .build();
    let restart_btn = gtk4::Button::builder()
        .label("Restart")
        .valign(gtk4::Align::Center)
        .css_classes(["suggested-action"])
        .visible(false)
        .build();

    version_row.add_suffix(&spinner);
    version_row.add_suffix(&check_btn);
    version_row.add_suffix(&update_btn);
    version_row.add_suffix(&restart_btn);
    update_group.add(&version_row);

    {
        let version_row = version_row.clone();
        let spinner = spinner.clone();
        let update_btn = update_btn.clone();
        check_btn.connect_clicked(move |check_btn| {
            spinner.set_visible(true);
            spinner.set_spinning(true);
            check_btn.set_sensitive(false);
            version_row.set_subtitle("Checking GitHub...");

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(updater::check_for_updates());
            });

            let version_row = version_row.clone();
            let spinner = spinner.clone();
            let check_btn = check_btn.clone();
            let update_btn = update_btn.clone();
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                match rx.try_recv() {
                    Ok(res) => {
                        spinner.set_spinning(false);
                        spinner.set_visible(false);
                        check_btn.set_sensitive(true);
                        match res {
                            Ok(UpdateCheck::UpToDate { sha }) => {
                                update_btn.remove_css_class("suggested-action");
                                update_btn.add_css_class("flat");
                                version_row.set_subtitle(&esc(&format!(
                                    "Up to date ({})",
                                    updater::short_sha(&sha)
                                )));
                            }
                            Ok(UpdateCheck::UpdateAvailable {
                                local_sha,
                                remote_sha,
                            }) => {
                                update_btn.remove_css_class("flat");
                                update_btn.add_css_class("suggested-action");
                                version_row.set_subtitle(&esc(&format!(
                                    "Update available: {} -> {}",
                                    updater::short_sha(&local_sha),
                                    updater::short_sha(&remote_sha)
                                )));
                            }
                            Ok(UpdateCheck::UnknownLocal { remote_sha }) => {
                                update_btn.remove_css_class("flat");
                                update_btn.add_css_class("suggested-action");
                                version_row.set_subtitle(&esc(&format!(
                                    "Latest on GitHub: {}",
                                    updater::short_sha(&remote_sha)
                                )));
                            }
                            Err(e) => {
                                version_row.set_subtitle(&esc(&e));
                            }
                        }
                        gtk4::glib::ControlFlow::Break
                    }
                    Err(mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        spinner.set_spinning(false);
                        spinner.set_visible(false);
                        check_btn.set_sensitive(true);
                        gtk4::glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    {
        let dialog = dialog.clone();
        let version_row = version_row.clone();
        let spinner = spinner.clone();
        let check_btn = check_btn.clone();
        let restart_btn = restart_btn.clone();
        update_btn.connect_clicked(move |update_btn| {
            spinner.set_visible(true);
            spinner.set_spinning(true);
            check_btn.set_sensitive(false);
            update_btn.set_sensitive(false);
            version_row.set_subtitle("Updating from GitHub (building latest release)...");

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(updater::run_one_line_installer());
            });

            let dialog = dialog.clone();
            let version_row = version_row.clone();
            let spinner = spinner.clone();
            let check_btn = check_btn.clone();
            let update_btn = update_btn.clone();
            let restart_btn = restart_btn.clone();
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                match rx.try_recv() {
                    Ok(res) => {
                        spinner.set_spinning(false);
                        spinner.set_visible(false);
                        check_btn.set_sensitive(true);
                        update_btn.set_sensitive(true);
                        match res {
                            Ok(_) => {
                                update_btn.set_visible(false);
                                restart_btn.set_visible(true);
                                version_row.set_subtitle("Updated cleanly. Restart to use the latest build.");
                                dialog.add_toast(adw::Toast::new("AI-CliPick updated cleanly"));
                            }
                            Err(e) => {
                                version_row.set_subtitle(&esc(&e));
                                dialog.add_toast(adw::Toast::new("Update failed — see status row"));
                            }
                        }
                        gtk4::glib::ControlFlow::Break
                    }
                    Err(mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        spinner.set_spinning(false);
                        spinner.set_visible(false);
                        check_btn.set_sensitive(true);
                        update_btn.set_sensitive(true);
                        gtk4::glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    {
        let parent_win = parent_win.clone();
        let dialog = dialog.clone();
        let (from_desktop, active_dir) = restart_info;
        restart_btn.connect_clicked(move |_| {
            match updater::spawn_self_restart(from_desktop, Some(&active_dir)) {
                Ok(()) => {
                    dialog.force_close();
                    parent_win.close();
                }
                Err(e) => dialog.add_toast(adw::Toast::new(&e)),
            }
        });
    }

    let auto_check_row = adw::SwitchRow::builder()
        .title("Check for Updates on Startup")
        .subtitle("Silently checks GitHub in the background when AI-CliPick opens")
        .active(cfg.borrow().general.check_updates_on_startup)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        auto_check_row.connect_active_notify(move |row| {
            cfg.borrow_mut().general.check_updates_on_startup = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }
    update_group.add(&auto_check_row);

    page.add(&update_group);
    dialog.add(&page);
}

fn build_tools_page(
    dialog: &adw::PreferencesDialog,
    parent_win: &adw::ApplicationWindow,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
) {
    let page = adw::PreferencesPage::builder()
        .title("AI Tools")
        .icon_name("utilities-terminal-symbolic")
        .build();

    let add_btn = gtk4::Button::builder()
        .label("Add Custom AI")
        .icon_name("list-add-symbolic")
        .css_classes(["flat"])
        .build();

    let group = adw::PreferencesGroup::builder()
        .title("Configured AI CLIs")
        .description("Reorder, hide, edit Steam-style Launch Options, or set a custom starting path per AI.")
        .header_suffix(&add_btn)
        .build();

    let list_box = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    group.add(&list_box);
    page.add(&group);

    let rebuild: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_fn = {
        let list_box = list_box.clone();
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let parent_win = parent_win.clone();
        let rebuild_cell = rebuild.clone();

        Rc::new(move || {
            while let Some(child) = list_box.first_child() {
                list_box.remove(&child);
            }

            let snapshot = cfg.borrow().clone();
            let count = snapshot.tools.len();
            for (idx, tool) in snapshot.tools.iter().enumerate() {
                let installed =
                    resolve_command_binary(&tool.command, &snapshot.environment.extra_paths)
                        .is_some();
                let mut sub = if installed {
                    format!("Installed · {}", tool.command)
                } else {
                    format!("Not installed · {}", tool.command)
                };
                if !tool.launch_options.trim().is_empty() {
                    sub.push_str(&format!(" · opts: {}", tool.launch_options.trim()));
                }
                if let Some(ref ov) = tool.working_dir_override
                    && !ov.trim().is_empty()
                {
                    sub.push_str(&format!(" · dir: {ov}"));
                }

                let row = adw::ActionRow::builder()
                    .title(&esc(&tool.name))
                    .subtitle(&esc(&sub))
                    .build();

                let up_btn = gtk4::Button::builder()
                    .icon_name("go-up-symbolic")
                    .valign(gtk4::Align::Center)
                    .sensitive(idx > 0)
                    .css_classes(["flat"])
                    .tooltip_text("Move up")
                    .build();
                {
                    let cfg = cfg.clone();
                    let on_change = on_change.clone();
                    let dialog = dialog.clone();
                    let rebuild_cell = rebuild_cell.clone();
                    up_btn.connect_clicked(move |_| {
                        if idx > 0 {
                            cfg.borrow_mut().tools.swap(idx - 1, idx);
                            save_and_refresh(&dialog, &cfg, &on_change);
                            if let Some(ref f) = *rebuild_cell.borrow() {
                                f();
                            }
                        }
                    });
                }

                let down_btn = gtk4::Button::builder()
                    .icon_name("go-down-symbolic")
                    .valign(gtk4::Align::Center)
                    .sensitive(idx + 1 < count)
                    .css_classes(["flat"])
                    .tooltip_text("Move down")
                    .build();
                {
                    let cfg = cfg.clone();
                    let on_change = on_change.clone();
                    let dialog = dialog.clone();
                    let rebuild_cell = rebuild_cell.clone();
                    down_btn.connect_clicked(move |_| {
                        let len = cfg.borrow().tools.len();
                        if idx + 1 < len {
                            cfg.borrow_mut().tools.swap(idx, idx + 1);
                            save_and_refresh(&dialog, &cfg, &on_change);
                            if let Some(ref f) = *rebuild_cell.borrow() {
                                f();
                            }
                        }
                    });
                }

                let vis_switch = gtk4::Switch::builder()
                    .active(!tool.hidden)
                    .valign(gtk4::Align::Center)
                    .tooltip_text("Show in launcher")
                    .build();
                {
                    let cfg = cfg.clone();
                    let on_change = on_change.clone();
                    let dialog = dialog.clone();
                    let tool_id = tool.id.clone();
                    vis_switch.connect_active_notify(move |sw| {
                        if let Some(t) = cfg.borrow_mut().tools.iter_mut().find(|t| t.id == tool_id) {
                            t.hidden = !sw.is_active();
                        }
                        save_and_refresh(&dialog, &cfg, &on_change);
                    });
                }

                let edit_btn = gtk4::Button::builder()
                    .icon_name("document-edit-symbolic")
                    .valign(gtk4::Align::Center)
                    .css_classes(["flat"])
                    .tooltip_text("Edit command & launch options")
                    .build();
                {
                    let cfg = cfg.clone();
                    let on_change = on_change.clone();
                    let dialog = dialog.clone();
                    let parent_win = parent_win.clone();
                    let rebuild_cell = rebuild_cell.clone();
                    let tool_id = tool.id.clone();
                    edit_btn.connect_clicked(move |_| {
                        push_tool_editor(
                            &dialog,
                            &parent_win,
                            cfg.clone(),
                            on_change.clone(),
                            rebuild_cell.clone(),
                            &tool_id,
                        );
                    });
                }

                row.add_suffix(&up_btn);
                row.add_suffix(&down_btn);
                row.add_suffix(&vis_switch);
                row.add_suffix(&edit_btn);
                list_box.append(&row);
            }
        })
    };

    *rebuild.borrow_mut() = Some(rebuild_fn.clone());
    rebuild_fn();

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let parent_win = parent_win.clone();
        let rebuild_cell = rebuild.clone();
        add_btn.connect_clicked(move |_| {
            let mut n = 1usize;
            let id = loop {
                let cand = format!("custom-{n}");
                if !cfg.borrow().tools.iter().any(|t| t.id == cand) {
                    break cand;
                }
                n += 1;
            };
            cfg.borrow_mut().tools.push(ToolConfig {
                id: id.clone(),
                name: "New AI CLI".into(),
                subtitle: "Custom terminal agent".into(),
                command: String::new(),
                launch_options: String::new(),
                working_dir_override: None,
                builtin: false,
                hidden: false,
            });
            save_and_refresh(&dialog, &cfg, &on_change);
            if let Some(ref f) = *rebuild_cell.borrow() {
                f();
            }
            push_tool_editor(
                &dialog,
                &parent_win,
                cfg.clone(),
                on_change.clone(),
                rebuild_cell.clone(),
                &id,
            );
        });
    }

    dialog.add(&page);
}

fn push_tool_editor(
    dialog: &adw::PreferencesDialog,
    parent_win: &adw::ApplicationWindow,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
    rebuild_cell: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    tool_id: &str,
) {
    let Some(tool) = cfg.borrow().tools.iter().find(|t| t.id == tool_id).cloned() else {
        return;
    };

    let pref_page = adw::PreferencesPage::new();
    let form_group = adw::PreferencesGroup::builder()
        .title(&esc(&format!("Configure {}", tool.name)))
        .description("Use Launch Options just like Steam: flags append after the command, or use %command% to wrap it.")
        .build();

    let name_row = adw::EntryRow::builder()
        .title("Display Name")
        .text(&tool.name)
        .build();
    let sub_row = adw::EntryRow::builder()
        .title("Subtitle")
        .text(&tool.subtitle)
        .build();
    let cmd_row = adw::EntryRow::builder()
        .title("Base Command")
        .text(&tool.command)
        .build();
    let opts_row = adw::EntryRow::builder()
        .title("Launch Options (e.g. --continue  or  ENV=1 %command% --flag)")
        .text(&tool.launch_options)
        .build();
    let dir_row = adw::EntryRow::builder()
        .title("Starting Path Override (blank = use active app directory)")
        .text(tool.working_dir_override.as_deref().unwrap_or(""))
        .build();

    let pick_dir_btn = gtk4::Button::builder()
        .icon_name("folder-open-symbolic")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Browse path override")
        .build();
    let clear_dir_btn = gtk4::Button::builder()
        .icon_name("edit-clear-symbolic")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Clear path override")
        .build();
    dir_row.add_suffix(&pick_dir_btn);
    dir_row.add_suffix(&clear_dir_btn);

    let vis_row = adw::SwitchRow::builder()
        .title("Show in Main Launcher")
        .active(!tool.hidden)
        .build();

    let preview_row = adw::ActionRow::builder()
        .title("Command Preview")
        .subtitle(&esc(&expand_launch_options(&tool.command, &tool.launch_options, &[])))
        .css_classes(["mono-preview"])
        .build();

    form_group.add(&name_row);
    form_group.add(&sub_row);
    form_group.add(&cmd_row);
    form_group.add(&opts_row);
    form_group.add(&dir_row);
    form_group.add(&vis_row);
    form_group.add(&preview_row);
    pref_page.add(&form_group);

    let tid = tool.id.clone();
    let tool_dirty = Rc::new(Cell::new(false));
    let commit_tool = {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let rebuild_cell = rebuild_cell.clone();
        let name_row = name_row.clone();
        let sub_row = sub_row.clone();
        let cmd_row = cmd_row.clone();
        let opts_row = opts_row.clone();
        let dir_row = dir_row.clone();
        let vis_row = vis_row.clone();
        let tool_dirty = tool_dirty.clone();
        let tid = tid.clone();
        Rc::new(move || {
            if !tool_dirty.replace(false) {
                return;
            }
            if let Some(t) = cfg.borrow_mut().tools.iter_mut().find(|t| t.id == tid) {
                t.name = name_row.text().to_string();
                t.subtitle = sub_row.text().to_string();
                t.command = cmd_row.text().to_string();
                t.launch_options = opts_row.text().to_string();
                let dir_txt = dir_row.text().trim().to_string();
                t.working_dir_override = (!dir_txt.is_empty()).then_some(dir_txt);
                t.hidden = !vis_row.is_active();
            }
            save_and_refresh(&dialog, &cfg, &on_change);
            if let Some(ref f) = *rebuild_cell.borrow() {
                f();
            }
        })
    };

    let mark_dirty_and_preview = {
        let cmd_row = cmd_row.clone();
        let opts_row = opts_row.clone();
        let preview_row = preview_row.clone();
        let tool_dirty = tool_dirty.clone();
        Rc::new(move || {
            tool_dirty.set(true);
            preview_row.set_subtitle(&esc(&expand_launch_options(
                &cmd_row.text(),
                &opts_row.text(),
                &[],
            )));
        })
    };

    {
        let m = mark_dirty_and_preview.clone();
        name_row.connect_changed(move |_| m());
    }
    {
        let m = mark_dirty_and_preview.clone();
        sub_row.connect_changed(move |_| m());
    }
    {
        let m = mark_dirty_and_preview.clone();
        cmd_row.connect_changed(move |_| m());
    }
    {
        let m = mark_dirty_and_preview.clone();
        opts_row.connect_changed(move |_| m());
    }
    {
        let m = mark_dirty_and_preview.clone();
        dir_row.connect_changed(move |_| m());
    }
    {
        let c = commit_tool.clone();
        let d = tool_dirty.clone();
        vis_row.connect_active_notify(move |_| {
            d.set(true);
            c();
        });
    }
    {
        let dir_row_ref = dir_row.clone();
        let parent_win = parent_win.clone();
        let c = commit_tool.clone();
        let d = tool_dirty.clone();
        pick_dir_btn.connect_clicked(move |_| {
            let cur = dir_row_ref.text().to_string();
            let dir_row_ref = dir_row_ref.clone();
            let c = c.clone();
            let d = d.clone();
            pick_folder(&parent_win, "Choose Starting Path Override", (!cur.is_empty()).then_some(cur.as_str()), move |p| {
                dir_row_ref.set_text(&p);
                d.set(true);
                c();
            });
        });
    }
    {
        let dir_row_ref = dir_row.clone();
        let c = commit_tool.clone();
        let d = tool_dirty.clone();
        clear_dir_btn.connect_clicked(move |_| {
            dir_row_ref.set_text("");
            d.set(true);
            c();
        });
    }

    let action_group = adw::PreferencesGroup::new();
    if tool.builtin {
        let reset_row = adw::ActionRow::builder()
            .title("Reset to Built-in Defaults")
            .activatable(true)
            .build();
        let dialog_ref = dialog.clone();
        let cfg_ref = cfg.clone();
        let on_change_ref = on_change.clone();
        let rebuild_ref = rebuild_cell.clone();
        let tid_ref = tid.clone();
        let d = tool_dirty.clone();
        reset_row.connect_activated(move |_| {
            d.set(false);
            if let Some(def) = builtin_tools().into_iter().find(|b| b.id == tid_ref)
                && let Some(t) = cfg_ref.borrow_mut().tools.iter_mut().find(|t| t.id == tid_ref)
            {
                *t = def;
            }
            save_and_refresh(&dialog_ref, &cfg_ref, &on_change_ref);
            if let Some(ref f) = *rebuild_ref.borrow() {
                f();
            }
            dialog_ref.pop_subpage();
        });
        action_group.add(&reset_row);
    } else {
        let del_row = adw::ActionRow::builder()
            .title("Remove Custom AI")
            .css_classes(["destructive-action"])
            .activatable(true)
            .build();
        let dialog_ref = dialog.clone();
        let cfg_ref = cfg.clone();
        let on_change_ref = on_change.clone();
        let rebuild_ref = rebuild_cell.clone();
        let tid_ref = tid.clone();
        let d = tool_dirty.clone();
        del_row.connect_activated(move |_| {
            d.set(false);
            cfg_ref.borrow_mut().tools.retain(|t| t.id != tid_ref);
            save_and_refresh(&dialog_ref, &cfg_ref, &on_change_ref);
            if let Some(ref f) = *rebuild_ref.borrow() {
                f();
            }
            dialog_ref.pop_subpage();
        });
        action_group.add(&del_row);
    }
    pref_page.add(&action_group);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&pref_page));

    let subpage = adw::NavigationPage::builder()
        .title(&format!("Edit {}", tool.name))
        .child(&toolbar)
        .build();
    {
        let c = commit_tool.clone();
        subpage.connect_hidden(move |_| c());
    }
    {
        let c = commit_tool.clone();
        dialog.connect_closed(move |_| c());
    }
    dialog.push_subpage(&subpage);
}

fn build_environment_page(
    dialog: &adw::PreferencesDialog,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
) {
    let page = adw::PreferencesPage::builder()
        .title("Environment")
        .icon_name("preferences-other-symbolic")
        .build();

    // Extra PATH directories
    let path_group = adw::PreferencesGroup::builder()
        .title("Extra PATH Directories")
        .description("Scanned for installed AI CLIs and prepended to PATH when launching.")
        .build();
    let path_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let new_path_entry = adw::EntryRow::builder()
        .title("Add PATH folder (e.g. ~/.npm-global/bin)")
        .show_apply_button(true)
        .build();
    path_group.add(&path_list);
    path_group.add(&new_path_entry);
    page.add(&path_group);

    let rebuild_paths: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_paths_fn = {
        let path_list = path_list.clone();
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let rebuild_paths = rebuild_paths.clone();
        Rc::new(move || {
            while let Some(c) = path_list.first_child() {
                path_list.remove(&c);
            }
            let paths = cfg.borrow().environment.extra_paths.clone();
            for (idx, p) in paths.iter().enumerate() {
                let row = adw::ActionRow::builder().title(&esc(p)).build();
                let rm = gtk4::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .valign(gtk4::Align::Center)
                    .css_classes(["flat"])
                    .build();
                let cfg = cfg.clone();
                let on_change = on_change.clone();
                let dialog = dialog.clone();
                let rebuild_paths = rebuild_paths.clone();
                rm.connect_clicked(move |_| {
                    cfg.borrow_mut().environment.extra_paths.remove(idx);
                    save_and_refresh(&dialog, &cfg, &on_change);
                    if let Some(ref f) = *rebuild_paths.borrow() {
                        f();
                    }
                });
                row.add_suffix(&rm);
                path_list.append(&row);
            }
        })
    };
    *rebuild_paths.borrow_mut() = Some(rebuild_paths_fn.clone());
    rebuild_paths_fn();

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let rebuild_paths = rebuild_paths.clone();
        new_path_entry.connect_apply(move |entry| {
            let txt = entry.text().trim().to_string();
            if !txt.is_empty() {
                let mut c = cfg.borrow_mut();
                if !c.environment.extra_paths.contains(&txt) {
                    c.environment.extra_paths.push(txt);
                }
                drop(c);
                entry.set_text("");
                save_and_refresh(&dialog, &cfg, &on_change);
                if let Some(ref f) = *rebuild_paths.borrow() {
                    f();
                }
            }
        });
    }

    // Global Env Vars
    let env_group = adw::PreferencesGroup::builder()
        .title("Global Environment Variables")
        .description("Applied only to spawned AI terminal sessions (never modifies your shell rc files).")
        .build();
    let env_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let new_env_entry = adw::EntryRow::builder()
        .title("Add KEY=VALUE")
        .show_apply_button(true)
        .build();
    env_group.add(&env_list);
    env_group.add(&new_env_entry);
    page.add(&env_group);

    let conflict_group = adw::PreferencesGroup::builder()
        .title("Parent Environment Status")
        .description("AI-related variables already exported in your current desktop/shell session.")
        .build();
    let conflict_list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    conflict_group.add(&conflict_list);
    page.add(&conflict_group);

    let rebuild_env: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let rebuild_env_fn = {
        let env_list = env_list.clone();
        let conflict_list = conflict_list.clone();
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let rebuild_env = rebuild_env.clone();
        Rc::new(move || {
            while let Some(c) = env_list.first_child() {
                env_list.remove(&c);
            }
            while let Some(c) = conflict_list.first_child() {
                conflict_list.remove(&c);
            }

            let env_map = cfg.borrow().environment.global_env.clone();
            for (k, v) in &env_map {
                let row = adw::ActionRow::builder()
                    .title(&esc(k))
                    .subtitle(&esc(v))
                    .build();
                let rm = gtk4::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .valign(gtk4::Align::Center)
                    .css_classes(["flat"])
                    .build();
                let key = k.clone();
                let cfg = cfg.clone();
                let on_change = on_change.clone();
                let dialog = dialog.clone();
                let rebuild_env = rebuild_env.clone();
                rm.connect_clicked(move |_| {
                    cfg.borrow_mut().environment.global_env.remove(&key);
                    save_and_refresh(&dialog, &cfg, &on_change);
                    if let Some(ref f) = *rebuild_env.borrow() {
                        f();
                    }
                });
                row.add_suffix(&rm);
                env_list.append(&row);
            }

            let conflicts = detect_parent_env_conflicts(&env_map);
            if conflicts.is_empty() {
                conflict_list.append(
                    &adw::ActionRow::builder()
                        .title("No conflicting parent AI variables detected")
                        .build(),
                );
            } else {
                for c in conflicts {
                    let sub = match c.configured_value {
                        Some(ref ov) => format!("Parent set (overridden by global env: {ov})"),
                        None => "Inherited from parent session".to_string(),
                    };
                    conflict_list.append(
                        &adw::ActionRow::builder()
                            .title(&esc(&c.key))
                            .subtitle(&esc(&sub))
                            .build(),
                    );
                }
            }
        })
    };
    *rebuild_env.borrow_mut() = Some(rebuild_env_fn.clone());
    rebuild_env_fn();

    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        let rebuild_env = rebuild_env.clone();
        new_env_entry.connect_apply(move |entry| {
            let txt = entry.text().trim().to_string();
            if let Some((k, v)) = txt.split_once('=') {
                let key = k.trim().to_string();
                if !key.is_empty() {
                    cfg.borrow_mut()
                        .environment
                        .global_env
                        .insert(key, v.trim().to_string());
                    entry.set_text("");
                    save_and_refresh(&dialog, &cfg, &on_change);
                    if let Some(ref f) = *rebuild_env.borrow() {
                        f();
                    }
                    return;
                }
            }
            dialog.add_toast(adw::Toast::new("Format must be KEY=VALUE"));
        });
    }

    dialog.add(&page);
}

fn build_appearance_page(
    dialog: &adw::PreferencesDialog,
    cfg: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn()>,
) {
    let page = adw::PreferencesPage::builder()
        .title("Appearance")
        .icon_name("applications-graphics-symbolic")
        .build();

    let group = adw::PreferencesGroup::builder()
        .title("Theme &amp; Density")
        .build();

    let colors_row = adw::SwitchRow::builder()
        .title("Follow Wallpaper Colors")
        .subtitle("Adapts to matugen, pywal, or desktop wallpaper palettes when present")
        .active(cfg.borrow().appearance.follow_wallpaper_colors)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        colors_row.connect_active_notify(move |row| {
            cfg.borrow_mut().appearance.follow_wallpaper_colors = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }

    let compact_row = adw::SwitchRow::builder()
        .title("Compact List Mode")
        .subtitle("Tighter vertical spacing for the AI tool list")
        .active(cfg.borrow().appearance.compact_mode)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        compact_row.connect_active_notify(move |row| {
            cfg.borrow_mut().appearance.compact_mode = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }

    let show_all_row = adw::SwitchRow::builder()
        .title("Show Uninstalled &amp; Hidden AIs")
        .subtitle("Off by default so only installed AIs appear in the main window")
        .active(cfg.borrow().appearance.show_uninstalled_and_hidden)
        .build();
    {
        let cfg = cfg.clone();
        let on_change = on_change.clone();
        let dialog = dialog.clone();
        show_all_row.connect_active_notify(move |row| {
            cfg.borrow_mut().appearance.show_uninstalled_and_hidden = row.is_active();
            save_and_refresh(&dialog, &cfg, &on_change);
        });
    }

    group.add(&colors_row);
    group.add(&compact_row);
    group.add(&show_all_row);
    page.add(&group);
    dialog.add(&page);
}
