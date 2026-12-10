// SPDX-License-Identifier: GPL-3.0-or-later
//! One whole session, start-up to shut-down, headless: a launch on a
//! temporary data folder with fakes for input, screen, HTTP and the run's
//! clock, the demo script opened, run to its end and saved, the start-up
//! moments let come due, and the way out. What the session did is recorded
//! as it happens (files as they appear, requests, input, the quit hook),
//! and the order of those effects is what the test checks.

use crate::app::{App, RunState};
use crate::runner::parts::{FakeParts, give};
use crate::startup::{self, Facts, shutdown};
use egui::{Pos2, RawInput, Rect, vec2};
use macronaut_core::script::Button;
use macronaut_engine::FoundText;
use macronaut_engine::fakes::Call;
use macronaut_shell::crash::scrub::Scrubber;
use macronaut_shell::crash::session::{CrashReporter, SessionEnv};
use macronaut_shell::fakes::{FakeClock, FakeHttp, FakeReply};
use macronaut_shell::paths::DataDir;
use macronaut_shell::usage;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A folder of its own under the temp folder, removed afterwards.
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Every file under `dir`, relative to it, with `/` between parts.
fn files(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if let Ok(rel) = p.strip_prefix(dir) {
                out.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out
}

/// The session under test and what it has done so far.
struct Session {
    root: Root,
    data: DataDir,
    ctx: egui::Context,
    app: App,
    http: Arc<FakeHttp>,
    time: f64,
    seen: BTreeSet<String>,
    effects: Rc<RefCell<Vec<String>>>,
}

impl Session {
    /// What `main` does on a real launch, with every outside part faked.
    fn launch() -> Session {
        let root = Root(std::env::temp_dir().join(format!("mn-sequence-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&root.0);
        let data = DataDir::at(root.0.join(".macronaut"));
        let ctx = egui::Context::default();
        let design = crate::theme::Design::load().unwrap();
        let mut app = App::new(design, crate::demo::script(), "example");

        // The data folder, as `main` loads it after the window opens.
        crate::store::load(&mut app, &data);
        app.settings.launch_count = app.settings.launch_count.saturating_add(1);
        app.data = Some(data.clone());
        crate::store::flush_settings(&mut app, &data);

        let http = Arc::new(FakeHttp::new());
        http.on(
            macronaut_shell::version::UPDATE_MANIFEST_URL,
            FakeReply::status(404),
        );
        for asset in [usage::DAY_ASSET, usage::WEEK_ASSET] {
            http.on(&usage::count_url(asset), FakeReply::ok("ok"));
        }
        let facts = Facts {
            exe: Some(root.0.join("Macronaut.exe")),
            pid: 4242,
            development: false,
            store_managed: false,
            installed_copy: false,
        };
        app.startup = startup::Startup::live(facts, http.clone(), &ctx);
        // A crash reporter of its own: the process-wide one stays unarmed.
        let reporter: &'static CrashReporter = Box::leak(Box::new(CrashReporter::new()));
        assert!(reporter.install(
            &data.crashes_dir(),
            &["Macronaut.exe".into()],
            &SessionEnv::current("11"),
            4242,
            Arc::new(FakeClock::at(1.8e9)),
            Scrubber::default(),
        ));
        app.startup.reporter = reporter;

        let mut s = Session {
            root,
            data,
            ctx,
            app,
            http,
            time: 0.0,
            seen: BTreeSet::new(),
            effects: Rc::new(RefCell::new(Vec::new())),
        };
        s.note("launched");
        s
    }

    /// Records what appeared on and went from the disk since the last
    /// look, then `what`.
    fn note(&mut self, what: &str) {
        let now = files(&self.root.0);
        for f in now.difference(&self.seen) {
            self.effects.borrow_mut().push(format!("wrote {f}"));
        }
        for f in self.seen.difference(&now) {
            self.effects.borrow_mut().push(format!("removed {f}"));
        }
        self.seen = now;
        self.effects.borrow_mut().push(what.to_string());
    }

    /// One frame of the whole window at `time`, as eframe would draw it.
    fn frame_at(&mut self, time: f64) {
        self.time = time;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
            time: Some(time),
            ..Default::default()
        };
        let app = &mut self.app;
        startup::take_show(app, &self.ctx);
        crate::outside::logic(app, &self.ctx);
        let mut out = self.ctx.run_ui(input, |ui| crate::ui::draw(app, ui));
        out.textures_delta.clear();
    }

    /// Frames until `done` holds; real time, since the run and the
    /// background jobs are threads.
    fn frames_until(&mut self, what: &str, done: impl Fn(&Session) -> bool) {
        let t0 = Instant::now();
        while !done(self) {
            assert!(t0.elapsed() < Duration::from_secs(10), "{what} never came");
            self.frame_at(self.time + 0.05);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Every path the app holds, to check none leads out of the temp folder.
    fn held_paths(&self) -> Vec<PathBuf> {
        let mut out = vec![
            self.data.root().to_path_buf(),
            PathBuf::from(&self.app.settings.last_sequence_path),
        ];
        out.extend(self.app.path.clone());
        out.extend(self.app.data.as_ref().map(|d| d.root().to_path_buf()));
        out
    }
}

#[test]
fn a_whole_session_runs_saves_and_quits_in_order_inside_its_folder() {
    let mut s = Session::launch();
    let root = s.root.0.clone();
    s.frame_at(0.0);
    s.frame_at(0.05);

    // Open the demo script from the library folder.
    let demo = s.data.scripts_dir().join("Demo.json");
    macronaut_core::library::save_atomic(&demo, &crate::demo::script()).unwrap();
    crate::store::open_script(&mut s.app, &demo).unwrap();
    s.note("opened");

    // Run it on fakes in virtual time; the screen shows "Play" once.
    let parts = FakeParts::virtual_time();
    parts.screen.push_text(Ok(Some(FoundText {
        cx: 10,
        cy: 10,
        text: "Play".into(),
    })));
    let input = parts.input.clone();
    give(parts);
    s.app.run.start_script();
    s.frames_until("the end of the run", |s| {
        s.app.run.state == RunState::Idle && s.app.run.handle.is_none()
    });
    let sent = input.just_calls();
    let first = |want: &dyn Fn(&Call) -> bool| sent.iter().position(want);
    let click = first(&|c| matches!(c, Call::Move(640, 360)));
    let typed = first(&|c| matches!(c, Call::Type(t, _) if t == "gg wp"));
    assert!(
        matches!((click, typed), (Some(a), Some(b)) if a < b),
        "the click comes before the typing: {sent:?}"
    );
    let downs = sent
        .iter()
        .filter(|c| matches!(c, Call::Down(Button::Left)));
    let ups = sent.iter().filter(|c| matches!(c, Call::Up(Button::Left)));
    assert_eq!(downs.count(), ups.count(), "every press is let go");
    assert!(s.app.live.log.text().contains("Run ended — done"));
    s.note("ran");

    // A change, then Save.
    s.app.name = "Demo".into();
    s.app.script.nodes[0].pos[0] += 26.0;
    s.frame_at(s.time + 0.05);
    assert!(s.app.dirty);
    let before = std::fs::read(&demo).unwrap();
    s.app.save(s.time);
    assert!(!s.app.dirty);
    assert_ne!(
        std::fs::read(&demo).unwrap(),
        before,
        "Save wrote the change"
    );
    s.note("saved");

    // The start-up moments: the update check at 4 s, the counter at 6 s,
    // the crash moment at 8 s (nothing waits). A first launch is welcomed
    // with the showcase, not asked for a star.
    s.frame_at(4.1);
    s.frames_until("the update check", |s| !s.app.startup.flow.busy);
    s.frame_at(6.1);
    s.frames_until("the usage counter", |s| s.app.settings.usage_week.len() > 1);
    s.frame_at(8.1);
    s.frame_at(8.2);
    assert_eq!(
        s.app.startup.moments,
        vec![crate::startup::Moment::Welcome],
        "only the welcome"
    );
    assert!(s.app.settings.welcome_shown);
    s.app.startup.moments.clear();
    let urls: Vec<String> = s.http.calls().into_iter().map(|c| c.url).collect();
    let manifest = macronaut_shell::version::UPDATE_MANIFEST_URL.to_string();
    // The welcome at 1.5 s is counted once. Its fetch and the update check
    // run on threads of their own, so their order is not fixed.
    let welcome = usage::count_url(usage::WELCOME_SHOWN);
    assert_eq!(
        urls.iter().filter(|u| **u == manifest).count(),
        1,
        "{urls:?}"
    );
    assert_eq!(
        urls.iter().filter(|u| **u == welcome).count(),
        1,
        "{urls:?}"
    );
    assert!(urls.contains(&usage::count_url(usage::DAY_ASSET)));
    assert!(urls.contains(&usage::count_url(usage::WEEK_ASSET)));
    s.note("checked");

    // The way out, as the close button takes it.
    let effects = s.effects.clone();
    let reporter = s.app.startup.reporter;
    s.app.startup.on_quit.push(Box::new(move |a: &mut App| {
        let line = format!(
            "quit hook (run {:?}, crash capture armed {})",
            a.run.state,
            reporter.is_armed()
        );
        effects.borrow_mut().push(line);
    }));
    shutdown::request_quit(&mut s.app, &s.ctx.clone(), shutdown::Reason::Close);
    shutdown::finish(&mut s.app);
    assert!(!reporter.is_armed());
    s.note("quit");

    let log = s.effects.borrow().clone();
    let at = |line: &str| {
        log.iter()
            .position(|l| l == line)
            .unwrap_or_else(|| panic!("'{line}' missing:\n{}", log.join("\n")))
    };
    // Settings and the starters on launch, the demo before the run, the
    // run's timings and session with the run, the saved file after it,
    // the crash marker gone only at the end.
    assert!(at("wrote .macronaut/settings.json") < at("launched"));
    assert!(at("launched") < at("wrote .macronaut/scripts/Demo.json"));
    assert!(at("wrote .macronaut/scripts/Demo.json") < at("opened"));
    assert!(at("opened") < at("wrote .macronaut/sessions.json"));
    assert!(at("wrote .macronaut/sessions.json") < at("ran"));
    assert!(at("ran") < at("saved") && at("saved") < at("checked"));
    assert!(at("checked") < at("quit hook (run Idle, crash capture armed true)"));
    let hook = at("quit hook (run Idle, crash capture armed true)");
    let marker = log
        .iter()
        .position(|l| l.starts_with("removed .macronaut/crashes/"))
        .unwrap_or_else(|| {
            panic!(
                "the crash marker stayed:
{}",
                log.join(
                    "
"
                )
            )
        });
    assert!(hook < marker && marker < at("quit"), "disarmed last");
    let starters = log
        .iter()
        .filter(|l| l.starts_with("wrote .macronaut/scripts/"))
        .count();
    assert!(
        starters > 1,
        "the starters were seeded:\n{}",
        log.join("\n")
    );
    assert!(
        files(&s.data.crashes_dir()).is_empty(),
        "a clean exit leaves no crash marker"
    );
    let saved = macronaut_shell::settings::Settings::load(&s.data.settings_file());
    assert!(saved.last_sequence_path.ends_with("Demo.json"));
    assert!(!saved.usage_day.is_empty(), "the count was kept");

    for p in s.held_paths() {
        assert!(
            p.starts_with(&root),
            "{} is outside {}",
            p.display(),
            root.display()
        );
    }
}
