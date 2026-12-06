// SPDX-License-Identifier: GPL-3.0-or-later
//! The tray icon: a mouse drawn in code, indigo at rest
//! and green while a run goes, its tooltip and menu, and its balloon
//! messages. The texts and enabled states are worked out here without
//! a tray, so tests can check them.

/// The menu, tooltip and colour for one state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuState {
    /// The disabled first line.
    pub status: String,
    /// The Start entry.
    pub start: String,
    /// The Stop entry.
    pub stop: String,
    /// Start can be chosen (nothing runs).
    pub start_enabled: bool,
    /// Stop can be chosen (something runs).
    pub stop_enabled: bool,
    /// The tooltip.
    pub tooltip: String,
    /// The running colour, rather than the idle one.
    pub running: bool,
}

/// The menu while a run goes (`running`) or not, with the Start / Stop
/// hotkey as the window shows it ("F8"; empty for none).
pub fn menu_state(running: bool, hotkey: &str) -> MenuState {
    let tail = if hotkey.is_empty() {
        String::new()
    } else {
        format!("   ({hotkey})")
    };
    let word = if running { "Running" } else { "Idle" };
    MenuState {
        status: format!("● {word}"),
        start: format!("▶  Start{tail}"),
        stop: format!("■  Stop{tail}"),
        start_enabled: !running,
        stop_enabled: running,
        tooltip: format!("Macronaut — {word}"),
        running,
    }
}

/// The menu entry `Show Window`.
pub const SHOW: &str = "Show Window";
/// The menu entry `Quit`.
pub const QUIT: &str = "Quit";
/// The title of every balloon.
pub const TITLE: &str = "Macronaut";
/// The icon's size in pixels.
pub const ICON_PX: u32 = 64;

/// A rounded rectangle's signed distance: negative inside.
fn rounded(px: f32, py: f32, r: [f32; 4], radius: f32) -> f32 {
    let [x, y, w, h] = r;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let qx = (px - cx).abs() - (w / 2.0 - radius);
    let qy = (py - cy).abs() - (h / 2.0 - radius);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

/// The tray mouse as `size` x `size` RGBA: a rounded body in `body` with a
/// 4 % outline, the button split and the wheel in `ink`, transparent
/// around it. Each pixel is sampled 4 x 4 times for smooth edges.
pub fn icon_rgba(body: [u8; 3], ink: [u8; 3], size: u32) -> Vec<u8> {
    let s = size as f32;
    let shell = [0.18 * s, 0.06 * s, 0.64 * s, 0.82 * s];
    let pen = 0.04 * s;
    let wheel = [0.38 * s, 0.14 * s, 0.24 * s, 0.24 * s];
    let split = [0.5 * s - pen / 2.0, 0.06 * s, pen, 0.38 * s];
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    const N: u32 = 4;
    for y in 0..size {
        for x in 0..size {
            let (mut rgb, mut alpha) = ([0.0f32; 3], 0.0f32);
            for sy in 0..N {
                for sx in 0..N {
                    let px = x as f32 + (sx as f32 + 0.5) / N as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / N as f32;
                    let d = rounded(px, py, shell, 0.22 * s);
                    let colour = if rounded(px, py, wheel, 0.08 * s) <= 0.0
                        || (rounded(px, py, split, 0.0) <= 0.0 && d <= 0.0)
                        || (d.abs() <= pen / 2.0)
                    {
                        ink
                    } else if d < 0.0 {
                        body
                    } else {
                        continue;
                    };
                    for (acc, c) in rgb.iter_mut().zip(colour) {
                        *acc += f32::from(c);
                    }
                    alpha += 1.0;
                }
            }
            if alpha == 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                for c in rgb {
                    out.push((c / alpha).round() as u8);
                }
                out.push((alpha / (N * N) as f32 * 255.0).round() as u8);
            }
        }
    }
    out
}

/// Something chosen in the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    /// Start.
    Start,
    /// Stop.
    Stop,
    /// Show Window, or a double-click on the icon.
    Show,
    /// Quit.
    Quit,
}

#[cfg(windows)]
pub use sys::Tray;

#[cfg(windows)]
mod sys {
    use super::{MenuState, QUIT, SHOW, TrayAction};
    use std::sync::mpsc::{Receiver, channel};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

    /// The live tray icon. Dropping it removes the icon.
    pub struct Tray {
        icon: TrayIcon,
        status: MenuItem,
        start: MenuItem,
        stop: MenuItem,
        idle: Icon,
        running: Icon,
        shown: Option<MenuState>,
        rx: Receiver<TrayAction>,
    }

    fn icon(rgba: Vec<u8>) -> Result<Icon, String> {
        Icon::from_rgba(rgba, super::ICON_PX, super::ICON_PX).map_err(|e| e.to_string())
    }

    impl Tray {
        /// Adds the icon. `wake` asks the window for a frame when something
        /// is chosen.
        pub fn new(
            idle: Vec<u8>,
            running: Vec<u8>,
            first: &MenuState,
            wake: impl Fn() + Send + Sync + Clone + 'static,
        ) -> Result<Tray, String> {
            let status = MenuItem::with_id("status", &first.status, false, None);
            let start = MenuItem::with_id("start", &first.start, first.start_enabled, None);
            let stop = MenuItem::with_id("stop", &first.stop, first.stop_enabled, None);
            let show = MenuItem::with_id("show", SHOW, true, None);
            let quit = MenuItem::with_id("quit", QUIT, true, None);
            let menu = Menu::with_items(&[
                &status,
                &PredefinedMenuItem::separator(),
                &start,
                &stop,
                &PredefinedMenuItem::separator(),
                &show,
                &quit,
            ])
            .map_err(|e| e.to_string())?;
            let (idle, running) = (icon(idle)?, icon(running)?);
            let tray = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip(&first.tooltip)
                .with_icon(if first.running {
                    running.clone()
                } else {
                    idle.clone()
                })
                .build()
                .map_err(|e| e.to_string())?;
            let (tx, rx) = channel();
            let menu_tx = tx.clone();
            let menu_wake = wake.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let a = match e.id().0.as_str() {
                    "start" => TrayAction::Start,
                    "stop" => TrayAction::Stop,
                    "show" => TrayAction::Show,
                    "quit" => TrayAction::Quit,
                    _ => return,
                };
                let _ = menu_tx.send(a);
                menu_wake();
            })));
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if matches!(e, TrayIconEvent::DoubleClick { .. }) {
                    let _ = tx.send(TrayAction::Show);
                    wake();
                }
            }));
            Ok(Tray {
                icon: tray,
                status,
                start,
                stop,
                idle,
                running,
                shown: Some(first.clone()),
                rx,
            })
        }

        /// Shows `st` if it differs from what is shown.
        pub fn update(&mut self, st: &MenuState) {
            if self.shown.as_ref() == Some(st) {
                return;
            }
            self.status.set_text(&st.status);
            self.start.set_text(&st.start);
            self.stop.set_text(&st.stop);
            self.start.set_enabled(st.start_enabled);
            self.stop.set_enabled(st.stop_enabled);
            let colour = if st.running {
                &self.running
            } else {
                &self.idle
            };
            if let Err(e) = self.icon.set_icon(Some(colour.clone())) {
                tracing::warn!("the tray icon could not change: {e}");
            }
            if let Err(e) = self.icon.set_tooltip(Some(&st.tooltip)) {
                tracing::warn!("the tray tooltip could not change: {e}");
            }
            self.shown = Some(st.clone());
        }

        /// What was chosen since the last call.
        pub fn take(&self) -> Vec<TrayAction> {
            self.rx.try_iter().collect()
        }

        /// Shows a silent information balloon; false when Windows refused.
        pub fn notify(&self, text: &str) -> bool {
            let hwnd = self.icon.window_handle() as isize;
            macronaut_win::desktop::balloon(hwnd, super::TITLE, text)
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            // The icon's own handler can be set only once per process; its
            // channel is closed with this tray, so it falls silent.
            MenuEvent::set_event_handler(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_follows_the_run() {
        let idle = menu_state(false, "F8");
        assert_eq!(idle.status, "● Idle");
        assert_eq!(idle.start, "▶  Start   (F8)");
        assert_eq!(idle.stop, "■  Stop   (F8)");
        assert!(idle.start_enabled && !idle.stop_enabled);
        assert_eq!(idle.tooltip, "Macronaut — Idle");
        let run = menu_state(true, "Ctrl+F8");
        assert_eq!(run.status, "● Running");
        assert_eq!(run.stop, "■  Stop   (Ctrl+F8)");
        assert!(!run.start_enabled && run.stop_enabled);
        assert_eq!(run.tooltip, "Macronaut — Running");
        assert_eq!(menu_state(false, "").start, "▶  Start");
    }

    fn px(img: &[u8], x: u32, y: u32) -> [u8; 4] {
        let i = ((y * ICON_PX + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    #[test]
    fn the_icon_is_a_mouse_in_the_state_colour() {
        let ink = [0x0e, 0x10, 0x16];
        let idle = icon_rgba([0x63, 0x66, 0xf1], ink, ICON_PX);
        let run = icon_rgba([0x22, 0xc5, 0x5e], ink, ICON_PX);
        assert_eq!(idle.len(), (ICON_PX * ICON_PX * 4) as usize);
        // The lower body is the state colour, the corners are clear, the
        // wheel is ink.
        assert_eq!(px(&idle, 32, 48), [0x63, 0x66, 0xf1, 255]);
        assert_eq!(px(&run, 32, 48), [0x22, 0xc5, 0x5e, 255]);
        assert_eq!(px(&idle, 1, 1)[3], 0);
        assert_eq!(px(&idle, 32, 15), [0x0e, 0x10, 0x16, 255]);
        // The outline is ink too.
        assert_eq!(px(&idle, 11, 30), [0x0e, 0x10, 0x16, 255]);
    }
}
