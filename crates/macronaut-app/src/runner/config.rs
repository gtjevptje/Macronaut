// SPDX-License-Identifier: GPL-3.0-or-later
//! What a run is built from: the engine's settings out of `settings.json`,
//! and the one-node script the auto-clicker runs.

use crate::app::ClickerSettings;
use macronaut_core::script::{
    AutoClick, Button, ClickType, Common, KeyPositions, Kind, Port, RateUnit, Script,
};
use macronaut_shell::settings::Settings;

/// The engine's settings from the app's. Every setting the engine can act
/// on is read here, when the run starts, so a change in Settings reaches
/// the next run without a restart.
pub fn engine_settings(s: &Settings, speed: f64) -> macronaut_engine::Settings {
    let region = s.use_region.then(|| {
        [s.region_x, s.region_y, s.region_w, s.region_h]
            .map(|v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    });
    let focus_title = if s.pause_on_focus_loss {
        s.focus_window_title.trim().to_string()
    } else {
        String::new()
    };
    macronaut_engine::Settings {
        speed,
        key_hold_ms: s.key_hold_ms as f64,
        smooth_mouse: s.smooth_mouse,
        mouse_travel_pps: s.mouse_travel_pps as f64,
        human_mode: s.human_mode,
        blacklist: s.keystroke_blacklist.clone(),
        type_key_positions: match s.type_key_positions.trim().to_ascii_lowercase().as_str() {
            "us" => KeyPositions::Us,
            _ => KeyPositions::Layout,
        },
        type_shift_for_capitals: s.type_shift_for_capitals,
        type_default_cps: Some(s.typing_speed_cps).filter(|c| c.is_finite() && *c > 0.0),
        type_min_gap_ms: s.keystroke_interval_ms.max(0) as f64,
        click_region: region,
        focus_title,
        ..macronaut_engine::Settings::default()
    }
}

/// The Auto-click step the drawer's controls describe.
pub fn autoclick_step(c: &ClickerSettings, s: &Settings) -> AutoClick {
    let interval = c.effective_interval_ms();
    AutoClick {
        button: if c.right_button() {
            Button::Right
        } else {
            Button::Left
        },
        click_type: ClickType::Single,
        hold_duration_ms: s.hold_duration_ms.max(0) as f64,
        unit: RateUnit::Cps,
        cps: c.clicks_per_second().unwrap_or(0.0),
        interval_ms: interval.unwrap_or(0) as f64,
        max_speed: interval.is_none(),
        randomize: s.randomize_interval,
        random_range_ms: s.random_range_ms.max(0) as f64,
        click_limit: c.click_limit(),
        stop_after_secs: c.stop_after_secs as f64,
        use_fixed: c.use_fixed,
        fixed_x: if c.use_fixed { saturate(c.fixed_x) } else { 0 },
        fixed_y: if c.use_fixed { saturate(c.fixed_y) } else { 0 },
        human_mode: c.human_mode,
        jitter_px: s.cursor_jitter_px.max(0) as f64,
        // The click region of Settings applies to every run through the
        // engine; the step itself keeps none, as 2.3.7's Basic wrote it.
        use_region: false,
        region: [s.region_x, s.region_y, s.region_w, s.region_h].map(saturate),
        pause_on_focus: false,
        focus_window: String::new(),
        wait_for_image: false,
        image_path: String::new(),
        image_confidence: s.image_trigger_confidence,
        common: Common::default(),
    }
}

fn saturate(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// The script the auto-clicker runs: Start, then one Auto-click.
pub fn clicker_script(c: &ClickerSettings, s: &Settings) -> Script {
    let mut script = Script::blank();
    let id = script.add(Kind::AutoClick(autoclick_step(c, s)), 0.0, 120.0);
    let start = script.nodes[0].id.clone();
    script.connect(&start, Port::Out, &id);
    script
}

/// Whether a script has anything to run: a step besides Start, frames and
/// comments.
pub fn runnable(script: &Script) -> bool {
    script.nodes.iter().any(|n| {
        !matches!(
            n.kind,
            Kind::Start | Kind::Frame(_) | Kind::Note(_) | Kind::Reroute
        )
    })
}

/// The run log's and the editor's "Nothing to run" text.
pub const NOTHING_TO_RUN: &str =
    "Nothing to run. Add a node, record something, or load a script first.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_reaches_the_engine() {
        let s = Settings {
            key_hold_ms: 35,
            smooth_mouse: false,
            mouse_travel_pps: 5000,
            human_mode: true,
            keystroke_blacklist: vec!["f4".into()],
            type_key_positions: "us".into(),
            type_shift_for_capitals: true,
            typing_speed_cps: 22.5,
            keystroke_interval_ms: 120,
            use_region: true,
            region_x: -1920,
            region_y: 10,
            region_w: 800,
            region_h: 600,
            pause_on_focus_loss: true,
            focus_window_title: " Notepad ".into(),
            ..Settings::default()
        };
        let e = engine_settings(&s, 2.5);
        assert_eq!(e.speed, 2.5);
        assert_eq!(e.key_hold_ms, 35.0);
        assert!(!e.smooth_mouse);
        assert_eq!(e.mouse_travel_pps, 5000.0);
        assert!(e.human_mode);
        assert_eq!(e.blacklist, vec!["f4".to_string()]);
        assert_eq!(e.type_key_positions, KeyPositions::Us);
        assert!(e.type_shift_for_capitals);
        assert_eq!(e.type_default_cps, Some(22.5));
        assert_eq!(e.type_min_gap_ms, 120.0);
        assert_eq!(e.click_region, Some([-1920, 10, 800, 600]));
        assert_eq!(e.focus_title, "Notepad");
    }

    #[test]
    fn switched_off_settings_stay_off() {
        let s = Settings {
            use_region: false,
            pause_on_focus_loss: false,
            focus_window_title: "Notepad".into(),
            ..Settings::default()
        };
        let e = engine_settings(&s, 1.0);
        assert_eq!(e.click_region, None);
        assert_eq!(e.focus_title, "");
        assert_eq!(e.type_key_positions, KeyPositions::Layout);
    }

    #[test]
    fn the_drawer_maps_onto_one_auto_click_step() {
        let s = Settings {
            hold_duration_ms: 70,
            randomize_interval: true,
            random_range_ms: 40,
            cursor_jitter_px: 7,
            image_trigger_confidence: 0.9,
            ..Settings::default()
        };
        let c = ClickerSettings {
            interval_ms: 250,
            button: "right".into(),
            human_mode: true,
            limit_mode: "count".into(),
            limit_count: 12,
            use_fixed: true,
            fixed_x: -300,
            fixed_y: 40,
            stop_after_secs: 9,
            ..ClickerSettings::default()
        };
        let a = autoclick_step(&c, &s);
        assert_eq!(a.button, Button::Right);
        assert_eq!(a.click_type, ClickType::Single);
        assert_eq!(a.hold_duration_ms, 70.0);
        assert_eq!(a.interval_ms, 250.0);
        assert_eq!(a.cps, 4.0);
        assert!(!a.max_speed);
        assert!(a.randomize);
        assert_eq!(a.random_range_ms, 40.0);
        assert_eq!(a.click_limit, 12);
        assert_eq!(a.stop_after_secs, 9.0);
        assert!(a.use_fixed);
        assert_eq!((a.fixed_x, a.fixed_y), (-300, 40));
        assert!(a.human_mode);
        assert_eq!(a.jitter_px, 7.0);
        assert!(!a.use_region && !a.pause_on_focus && !a.wait_for_image);
        assert_eq!(a.image_confidence, 0.9);

        // At the cursor the spot is (0, 0); a zero interval is max speed.
        let c = ClickerSettings {
            interval_ms: 0,
            fixed_x: 5,
            ..ClickerSettings::default()
        };
        let a = autoclick_step(&c, &Settings::default());
        assert!(a.max_speed);
        assert_eq!(a.interval_ms, 0.0);
        assert_eq!((a.use_fixed, a.fixed_x, a.fixed_y), (false, 0, 0));
        assert_eq!(a.click_limit, 0);
    }

    #[test]
    fn the_clicker_script_is_start_then_auto_click() {
        let s = clicker_script(&ClickerSettings::default(), &Settings::default());
        assert_eq!(s.nodes.len(), 2);
        let next = s.target(&s.nodes[0].id, Port::Out).unwrap();
        assert!(matches!(s.node(next).unwrap().kind, Kind::AutoClick(_)));
        assert!(runnable(&s));
        assert!(!runnable(&Script::blank()));
    }
}
