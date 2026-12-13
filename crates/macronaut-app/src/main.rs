// SPDX-License-Identifier: GPL-3.0-or-later
//! Macronaut, the Rust remaster: reads the command line, then does one of
//! three things. `--apply-update` swaps in a downloaded version and exits
//! (no window, no data folder, no lock, no crash capture: an installed
//! 2.3.7 starts this exe that way). `--selftest` runs the headless checks.
//! Anything else opens the frameless main window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::print_stdout,
        clippy::print_stderr,
        clippy::dbg_macro
    )
)]

mod app;
mod canvas;
mod demo;
mod history;
mod outside;
mod runner;
#[cfg(test)]
mod sequence_tests;
mod shot;
mod shot_fixtures;
mod shot_readme;
mod startup;
mod store;
mod theme;
mod ui;

use macronaut_shell::crash::session::{REPORTER, SessionEnv, install_panic_hook};
use macronaut_win::process::WinPlatform;
use startup::launch::{Action, WindowArgs};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The window icon, from the app icon of 2.3.7.
fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/macronaut_icon_256.png")).ok()?;
    let rgba = img.to_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

fn main() {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let code = match startup::launch::parse(&argv) {
        Action::ApplyUpdate(Ok(a)) => {
            macronaut_shell::updater::apply::run_apply(&a, &WinPlatform, &WinPlatform)
        }
        Action::ApplyUpdate(Err(e)) => e.exit_code(),
        Action::SelfTest => startup::selftest::run(),
        Action::Window(args) => window(args, &argv),
    };
    std::process::exit(code);
}

/// Everything a normal start knows before the window opens.
struct Prepared {
    data: Option<macronaut_shell::paths::DataDir>,
    facts: Option<startup::Facts>,
    _guard: Option<macronaut_win::process::InstanceGuard>,
}

/// One copy at a time, the data folder and crash capture (earlier
/// sessions' crashes are harvested before this one is armed). A screenshot
/// run gets none of it. `None` means another copy was asked to show itself.
fn prepare(args: &WindowArgs, argv: &[std::ffi::OsString]) -> Option<Prepared> {
    if args.is_screenshot() {
        return Some(Prepared {
            data: None,
            facts: None,
            _guard: None,
        });
    }
    let guard = match startup::instance::gate(
        args,
        startup::instance::claim,
        startup::instance::show_first,
    ) {
        startup::instance::Gate::Proceed(g) => g,
        startup::instance::Gate::Exit => return None,
    };
    macronaut_win::process::set_app_user_model_id(macronaut_win::process::APP_USER_MODEL_ID);
    let exe = std::env::current_exe().ok();
    let choice = startup::launch::choose_data_dir(
        args.data_dir.as_deref(),
        exe.as_deref(),
        |p| p.is_dir(),
        macronaut_shell::paths::home_dir(),
    );
    let data = startup::launch::open_data_dir(&choice);
    let pid = std::process::id();
    if let Some(d) = &data {
        startup::boot::run(&mut startup::boot::Boot {
            data: d,
            pid,
            exe: exe.as_deref(),
            argv: argv
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
            probe: &WinPlatform,
            clock: Arc::new(macronaut_shell::platform::SystemClock),
            reporter: &REPORTER,
            env: SessionEnv::current(&macronaut_win::registry::windows_release()),
            install_panic_hook,
            install_native: macronaut_win::seh::install,
            version: macronaut_shell::version::APP_VERSION,
        });
    }
    let development = macronaut_shell::updater::is_development_build();
    let installed_copy = exe
        .as_deref()
        .and_then(std::path::Path::parent)
        .is_some_and(|dir| {
            let loc = macronaut_win::registry::install_location();
            macronaut_shell::updater::check::is_installed_copy(dir, loc.as_deref())
        });
    let facts = startup::Facts {
        store_managed: macronaut_shell::updater::store::store_managed(
            exe.as_deref(),
            development,
            &WinPlatform,
        ),
        exe,
        pid,
        development,
        installed_copy,
    };
    Some(Prepared {
        data,
        facts: Some(facts),
        _guard: guard,
    })
}

/// The main window's Win32 handle.
fn own_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// The window start. Returns the exit code.
fn window(args: WindowArgs, argv: &[std::ffi::OsString]) -> i32 {
    let design = match theme::Design::load() {
        Ok(d) => d,
        Err(e) => {
            macronaut_win::process::error_box(
                "Macronaut",
                &format!("The design did not load: {e}"),
            );
            return 1;
        }
    };
    let Some(prep) = prepare(&args, argv) else {
        return 0;
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(startup::instance::window_title())
        .with_inner_size([design.s("start_w"), design.s("start_h")])
        .with_min_inner_size([design.s("min_w"), design.s("min_h")])
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    if args.is_screenshot() {
        // Off to the side on the second monitor and never in front: a
        // screenshot run must not take the keyboard away from whatever the
        // user is doing.
        viewport = viewport
            .with_active(false)
            .with_position([-1400.0, 80.0])
            .with_taskbar(false);
    }
    if let (true, Some(size)) = (args.is_screenshot(), args.size) {
        viewport = viewport.with_inner_size(size);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let Prepared {
        data,
        facts,
        _guard,
    } = prep;
    let result = eframe::run_native(
        "Macronaut",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            let mut app = app::App::new(design, demo::script(), "example");
            if let Some(t) = args.theme {
                app.theme = t;
            }
            if let Some(path) = args.screenshot {
                shot::arm(&mut app, path, args.zoom, args.state);
                return Ok(Box::new(app));
            }
            app.backend = runner::Backend::Windows;
            app.ui.intro = ui::intro::Intro::on_start(macronaut_win::desktop::client_animations());
            outside::start(&mut app, &cc.egui_ctx);
            app.distributor = macronaut_shell::distributor::Distributor::this_copy(
                facts.as_ref().is_some_and(|f| f.store_managed),
            );
            if let Some(d) = data {
                store::load(&mut app, &d);
                app.settings.launch_count = app.settings.launch_count.saturating_add(1);
                app.data = Some(d.clone());
                store::flush_settings(&mut app, &d);
            }
            app.hwnd = own_hwnd(cc);
            if let Some(h) = app.hwnd {
                use macronaut_win::desktop;
                // Compact mode keeps the whole window (see `ui::compact`),
                // so a start folded opens at the same place. A first
                // launch opens in the middle of the main screen.
                let size = desktop::window_rect(h).map(|r| [r[2], r[3]]);
                if let Some(place) = store::start_place(
                    store::saved_place(&app.settings),
                    desktop::on_a_monitor,
                    desktop::primary_work_area(),
                    size,
                ) {
                    desktop::restore_place(h, place);
                }
            }
            if let Some(f) = facts {
                let http = Arc::new(macronaut_shell::updater::net::UreqHttp::new(
                    macronaut_shell::version::USER_AGENT,
                ));
                app.startup = startup::Startup::live(f, http, &cc.egui_ctx);
                if let Some(h) = app.hwnd {
                    let reporter = app.startup.reporter;
                    macronaut_win::session_end::watch(h, move || {
                        startup::shutdown::session_ended(reporter);
                    });
                }
                let flag = app.startup.show_requested.clone();
                let ctx = cc.egui_ctx.clone();
                macronaut_win::process::listen_for_show(
                    macronaut_win::process::SHOW_EVENT,
                    move || {
                        flag.store(true, Ordering::SeqCst);
                        ctx.request_repaint();
                    },
                );
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => 0,
        Err(e) => {
            // The window never came up: record it for the next start
            // (crash capture stays armed) and say so.
            let text = format!("the window could not be opened: {e}");
            tracing::error!("{text}");
            if let Some(s) = REPORTER.session() {
                s.fatal("exception", &text, &[]);
            }
            macronaut_win::process::error_box("Macronaut", &text);
            1
        }
    }
}
