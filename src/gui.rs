use crate::config::{AppConfig, collapse_tilde};
use crate::launcher::{LaunchContext, build_launch_plan, execute_launch, initial_gui_dir};
use crate::registry::{ResolvedTool, visible_tools};
use crate::settings_dialog::open_settings;
use crate::theme::{apply_theme, create_provider};
use crate::updater::{self, UpdateCheck};
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;

pub const APP_ID: &str = "dev.cratusgod.ai-clipick";

pub fn run_gui(cfg: AppConfig, ctx: LaunchContext, self_test: bool) -> i32 {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let cfg_cell = Rc::new(RefCell::new(cfg));
    let ctx_cell = Rc::new(RefCell::new(ctx));

    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        build_window(app, cfg_cell.clone(), ctx_cell.clone(), self_test);
    });

    app.run_with_args::<&str>(&[]).into()
}

fn build_window(
    app: &adw::Application,
    cfg: Rc<RefCell<AppConfig>>,
    ctx: Rc<RefCell<LaunchContext>>,
    self_test: bool,
) {
    let css_provider = create_provider();
    let initial_follow_colors = cfg.borrow().appearance.follow_wallpaper_colors;
    apply_theme(&css_provider, &cfg.borrow());
    let applied_follow_colors = Rc::new(Cell::new(initial_follow_colors));

    let initial_dir = initial_gui_dir(&cfg.borrow(), &ctx.borrow());
    let active_dir = Rc::new(RefCell::new(initial_dir.clone()));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("AI-CliPick")
        .default_width(460)
        .default_height(500)
        .build();

    let toast_overlay = adw::ToastOverlay::new();
    let toolbar_view = adw::ToolbarView::new();

    let header = adw::HeaderBar::new();
    let settings_btn = gtk4::Button::builder()
        .icon_name("preferences-system-symbolic")
        .tooltip_text("Settings (Ctrl+,)")
        .build();
    header.pack_end(&settings_btn);
    toolbar_view.add_top_bar(&header);

    let update_banner = adw::Banner::builder()
        .title("Update available on GitHub")
        .button_label("Update")
        .revealed(false)
        .build();
    toolbar_view.add_top_bar(&update_banner);

    let root_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .margin_top(14)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();

    // Starting path card
    let path_group = adw::PreferencesGroup::builder().title("Starting Path").build();
    let path_row = adw::ActionRow::builder()
        .title("Working Directory")
        .subtitle(gtk4::glib::markup_escape_text(&collapse_tilde(&active_dir.borrow())))
        .build();

    let browse_btn = gtk4::Button::builder()
        .icon_name("folder-open-symbolic")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Choose working directory for this session")
        .build();
    let reset_path_btn = gtk4::Button::builder()
        .icon_name("edit-undo-symbolic")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Reset to starting directory")
        .visible(false)
        .build();
    path_row.add_suffix(&reset_path_btn);
    path_row.add_suffix(&browse_btn);
    path_group.add(&path_row);
    root_box.append(&path_group);

    // Installed AIs list
    let count_label = gtk4::Label::builder()
        .css_classes(["dim-label", "caption"])
        .valign(gtk4::Align::Center)
        .build();
    let tools_group = adw::PreferencesGroup::builder()
        .title("AI Terminals")
        .header_suffix(&count_label)
        .build();
    let list_box = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let scrolled = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .propagate_natural_height(true)
        .child(&list_box)
        .build();
    tools_group.add(&scrolled);
    root_box.append(&tools_group);

    toolbar_view.set_content(Some(&root_box));
    toast_overlay.set_child(Some(&toolbar_view));
    window.set_content(Some(&toast_overlay));

    let displayed_tools: Rc<RefCell<Vec<ResolvedTool>>> = Rc::new(RefCell::new(Vec::new()));

    let launch_tool = {
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let toast_overlay = toast_overlay.clone();
        let window = window.clone();
        Rc::new(move |resolved: &ResolvedTool| {
            let mut effective_ctx = ctx.borrow().clone();
            effective_ctx.cli_dir_override = Some(active_dir.borrow().clone());

            let cfg_snap = cfg.borrow();
            match build_launch_plan(&cfg_snap, &resolved.config, &effective_ctx, &[]) {
                Ok(plan) => match execute_launch(&cfg_snap, &plan) {
                    Ok(()) => {
                        if cfg_snap.general.close_on_launch {
                            window.close();
                        } else {
                            toast_overlay.add_toast(adw::Toast::new(&format!(
                                "Launched {} in {}",
                                resolved.config.name,
                                collapse_tilde(&plan.working_dir)
                            )));
                        }
                    }
                    Err(e) => toast_overlay.add_toast(adw::Toast::new(&e)),
                },
                Err(e) => toast_overlay.add_toast(adw::Toast::new(&e)),
            }
        })
    };

    let refresh_ui: Rc<dyn Fn()> = {
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let path_row = path_row.clone();
        let reset_path_btn = reset_path_btn.clone();
        let list_box = list_box.clone();
        let count_label = count_label.clone();
        let css_provider = css_provider.clone();
        let applied_follow_colors = applied_follow_colors.clone();
        let displayed_tools = displayed_tools.clone();
        let launch_tool = launch_tool.clone();

        Rc::new(move || {
            let cfg_snap = cfg.borrow().clone();
            if cfg_snap.appearance.follow_wallpaper_colors != applied_follow_colors.get() {
                apply_theme(&css_provider, &cfg_snap);
                applied_follow_colors.set(cfg_snap.appearance.follow_wallpaper_colors);
            }

            if cfg_snap.appearance.compact_mode {
                list_box.add_css_class("compact-list");
            } else {
                list_box.remove_css_class("compact-list");
            }

            if !reset_path_btn.is_visible() {
                let recomputed = initial_gui_dir(&cfg_snap, &ctx.borrow());
                *active_dir.borrow_mut() = recomputed;
            }
            path_row.set_subtitle(&gtk4::glib::markup_escape_text(&collapse_tilde(&active_dir.borrow())));

            while let Some(child) = list_box.first_child() {
                list_box.remove(&child);
            }

            let tools = visible_tools(&cfg_snap);
            count_label.set_text(&format!("{} available", tools.len()));
            *displayed_tools.borrow_mut() = tools.clone();

            if tools.is_empty() {
                let empty = adw::ActionRow::builder()
                    .title("No installed AI CLIs found")
                    .subtitle("Open Settings to add a custom AI CLI or check Extra PATH")
                    .build();
                list_box.append(&empty);
                return;
            }

            for (idx, item) in tools.iter().enumerate() {
                let sub_txt = if item.installed {
                    item.config.subtitle.clone()
                } else {
                    format!("Not installed ({})", item.config.command)
                };
                let row = adw::ActionRow::builder()
                    .title(gtk4::glib::markup_escape_text(&item.config.name))
                    .subtitle(gtk4::glib::markup_escape_text(&sub_txt))
                    .activatable(item.installed)
                    .sensitive(item.installed)
                    .build();

                if idx < 9 {
                    let num_badge = gtk4::Label::builder()
                        .label(&format!("{}", idx + 1))
                        .valign(gtk4::Align::Center)
                        .css_classes(["index-pill"])
                        .build();
                    row.add_prefix(&num_badge);
                }

                if let Some(ref ov) = item.config.working_dir_override
                    && !ov.trim().is_empty()
                {
                    let badge = gtk4::Label::builder()
                        .label(&format!("dir: {ov}"))
                        .valign(gtk4::Align::Center)
                        .css_classes(["muted-badge"])
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .max_width_chars(18)
                        .build();
                    row.add_suffix(&badge);
                }

                if !item.config.launch_options.trim().is_empty() {
                    let badge = gtk4::Label::builder()
                        .label(item.config.launch_options.trim())
                        .valign(gtk4::Align::Center)
                        .css_classes(["badge-pill"])
                        .ellipsize(gtk4::pango::EllipsizeMode::End)
                        .max_width_chars(20)
                        .build();
                    row.add_suffix(&badge);
                }

                let arrow = gtk4::Image::builder()
                    .icon_name("go-next-symbolic")
                    .valign(gtk4::Align::Center)
                    .build();
                row.add_suffix(&arrow);

                let item_clone = item.clone();
                let launch_fn = launch_tool.clone();
                row.connect_activated(move |_| {
                    launch_fn(&item_clone);
                });

                list_box.append(&row);
            }
        })
    };

    refresh_ui();

    // Folder picker on main bar
    {
        let window_ref = window.clone();
        let active_dir = active_dir.clone();
        let path_row = path_row.clone();
        let reset_path_btn = reset_path_btn.clone();
        browse_btn.connect_clicked(move |_| {
            let file_dialog = gtk4::FileDialog::builder()
                .title("Select Working Directory")
                .modal(true)
                .build();
            let cur: PathBuf = active_dir.borrow().clone();
            if cur.is_dir() {
                file_dialog.set_initial_folder(Some(&gio::File::for_path(cur)));
            }
            let active_dir = active_dir.clone();
            let path_row = path_row.clone();
            let reset_path_btn = reset_path_btn.clone();
            file_dialog.select_folder(Some(&window_ref), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(p) = file.path()
                {
                    path_row.set_subtitle(&gtk4::glib::markup_escape_text(&collapse_tilde(&p)));
                    *active_dir.borrow_mut() = p;
                    reset_path_btn.set_visible(true);
                }
            });
        });
    }

    // Reset path button
    {
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let path_row = path_row.clone();
        let reset_path_btn = reset_path_btn.clone();
        reset_path_btn.connect_clicked(move |btn| {
            let base = initial_gui_dir(&cfg.borrow(), &ctx.borrow());
            path_row.set_subtitle(&gtk4::glib::markup_escape_text(&collapse_tilde(&base)));
            *active_dir.borrow_mut() = base;
            btn.set_visible(false);
        });
    }

    // Settings button
    {
        let window_ref = window.clone();
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let refresh_ui = refresh_ui.clone();
        settings_btn.connect_clicked(move |_| {
            let info = (ctx.borrow().from_desktop, active_dir.borrow().clone());
            let _ = open_settings(&window_ref, cfg.clone(), refresh_ui.clone(), info);
        });
    }

    // Banner Update / Restart action
    {
        let update_ready_for_restart = Rc::new(Cell::new(false));
        let updating_now = Rc::new(Cell::new(false));
        let window_ref = window.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let toast_overlay = toast_overlay.clone();
        update_banner.connect_button_clicked(move |banner| {
            if update_ready_for_restart.get() {
                match updater::spawn_self_restart(
                    ctx.borrow().from_desktop,
                    Some(&active_dir.borrow()),
                ) {
                    Ok(()) => window_ref.close(),
                    Err(e) => toast_overlay.add_toast(adw::Toast::new(&e)),
                }
                return;
            }
            if updating_now.replace(true) {
                return;
            }
            banner.set_title("Updating AI-CliPick from GitHub...");
            banner.set_button_label(Some("Updating..."));

            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(updater::run_one_line_installer());
            });

            let banner = banner.clone();
            let update_ready = update_ready_for_restart.clone();
            let updating_now = updating_now.clone();
            let toast_overlay = toast_overlay.clone();
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                match rx.try_recv() {
                    Ok(res) => {
                        updating_now.set(false);
                        match res {
                            Ok(_) => {
                                update_ready.set(true);
                                banner.set_title("Updated! Restart AI-CliPick to use the new build.");
                                banner.set_button_label(Some("Restart"));
                            }
                            Err(e) => {
                                banner.set_button_label(Some("Retry"));
                                toast_overlay.add_toast(adw::Toast::new(&e));
                            }
                        }
                        gtk4::glib::ControlFlow::Break
                    }
                    Err(mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        updating_now.set(false);
                        banner.set_button_label(Some("Update"));
                        gtk4::glib::ControlFlow::Break
                    }
                }
            });
        });
    }

    // Background update check on startup
    if cfg.borrow().general.check_updates_on_startup
        && !self_test
        && std::env::var_os("AI_CLIPICK_NO_UPDATE_CHECK").is_none()
    {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::check_for_updates());
        });

        let update_banner = update_banner.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            match rx.try_recv() {
                Ok(Ok(UpdateCheck::UpdateAvailable { remote_sha, .. })) => {
                    update_banner.set_title(&format!(
                        "Update available ({})",
                        updater::short_sha(&remote_sha)
                    ));
                    update_banner.set_revealed(true);
                    gtk4::glib::ControlFlow::Break
                }
                Ok(_) | Err(mpsc::TryRecvError::Disconnected) => gtk4::glib::ControlFlow::Break,
                Err(mpsc::TryRecvError::Empty) => gtk4::glib::ControlFlow::Continue,
            }
        });
    }

    // Keyboard shortcuts: Esc, Ctrl+, and 1-9
    let key_ctrl = gtk4::EventControllerKey::new();
    {
        let window_ref = window.clone();
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let active_dir = active_dir.clone();
        let refresh_ui = refresh_ui.clone();
        let displayed_tools = displayed_tools.clone();
        let launch_tool = launch_tool.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, state| {
            if key == gdk::Key::Escape {
                window_ref.close();
                return gtk4::glib::Propagation::Stop;
            }
            if state.contains(gdk::ModifierType::CONTROL_MASK) && key == gdk::Key::comma {
                let info = (ctx.borrow().from_desktop, active_dir.borrow().clone());
                let _ = open_settings(&window_ref, cfg.clone(), refresh_ui.clone(), info);
                return gtk4::glib::Propagation::Stop;
            }
            if let Some(ch) = key.to_unicode()
                && ('1'..='9').contains(&ch)
                && state.is_empty()
            {
                let idx = (ch as usize) - ('1' as usize);
                let tools = displayed_tools.borrow();
                if let Some(item) = tools.get(idx)
                    && item.installed
                {
                    launch_tool(item);
                    return gtk4::glib::Propagation::Stop;
                }
            }
            gtk4::glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    window.present();

    if self_test {
        let window_ref = window.clone();
        let cfg = cfg.clone();
        let ctx = ctx.clone();
        let refresh_ui = refresh_ui.clone();
        let active_dir = active_dir.clone();
        let displayed_tools = displayed_tools.clone();
        let list_box = list_box.clone();
        gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            let tools_count = displayed_tools.borrow().len();
            println!(
                "SELF_TEST: initial active_dir={} visible_tools={}",
                active_dir.borrow().display(),
                tools_count
            );

            let info = (ctx.borrow().from_desktop, active_dir.borrow().clone());
            let dlg = open_settings(&window_ref, cfg.clone(), refresh_ui.clone(), info);
            println!("SELF_TEST: settings_dialog_opened=true");

            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
                dlg.force_close();
                if let Some(t) = cfg.borrow_mut().tools.iter_mut().find(|t| t.id == "claude") {
                    t.launch_options = "--continue".to_string();
                }
                let _ = cfg.borrow().save();
                refresh_ui();
                println!("SELF_TEST: settings_closed_and_refreshed=true");

                if let Some(first_row) = list_box.row_at_index(0) {
                    first_row.activate();
                    println!("SELF_TEST: activated_first_row=true");
                } else {
                    window_ref.close();
                }
            });
        });
    }
}
