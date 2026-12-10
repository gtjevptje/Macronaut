// SPDX-License-Identifier: GPL-3.0-or-later
//! The one-line description a node shows on the canvas and in the run log.

use crate::motion::{MAX_SCROLL_NPS, drag_duration_ms};
use crate::script::*;

/// A duration the way a person says it: "600 ms", "1.5 s", "1 min 30 s", "2 h".
pub fn format_duration(ms: f64) -> String {
    let ms = if ms.is_finite() { ms.max(0.0) } else { 0.0 };
    if ms < 1000.0 {
        return format!("{} ms", ms.round_ties_even() as i64);
    }
    let secs = ms / 1000.0;
    if secs < 60.0 {
        return format!("{} s", trim_zeros(&format!("{secs:.2}")));
    }
    let total = secs.round_ties_even() as i64;
    if total < 3600 {
        let (m, s) = (total / 60, total % 60);
        return if s == 0 {
            format!("{m} min")
        } else {
            format!("{m} min {s} s")
        };
    }
    let (h, m) = (total / 3600, total % 3600 / 60);
    if m == 0 {
        format!("{h} h")
    } else {
        format!("{h} h {m} min")
    }
}

fn trim_zeros(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// A number the short way: 0.4, 10, 2.5.
pub fn short_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        trim_zeros(&format!("{v:.6}"))
    }
}

fn chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn file_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    if name.is_empty() { "image" } else { name }
}

fn mod_prefix(mods: &[Modifier]) -> String {
    let mut m = mods.to_vec();
    m.sort();
    m.dedup();
    m.iter()
        .map(|m| {
            let s = m.as_str();
            format!("{}{}+", s[..1].to_uppercase(), &s[1..])
        })
        .collect()
}

/// A condition in a few words: "NOT image «x.png»", "count >= 3".
pub fn condition(c: &Condition) -> String {
    let neg = if c.negate { "NOT " } else { "" };
    match &c.test {
        Test::Always => "always".into(),
        Test::Never => "never".into(),
        Test::Image(t) => format!("{neg}image «{}»", file_name(&t.image_path)),
        Test::Text(t) => format!("{neg}text \"{}\"", chars(&t.text, 20)),
        Test::Pixel(t) => format!(
            "{neg}pixel ({},{})={}",
            t.x,
            t.y,
            if t.color.is_empty() { "?" } else { &t.color }
        ),
        Test::Window(t) if t.anywhere && t.bring_front => {
            format!("{neg}any window titled {}, brought to the front", t.title)
        }
        Test::Window(t) if t.anywhere => format!("{neg}any window titled {}", t.title),
        Test::Window(t) => {
            format!(
                "{neg}window {}{}{}",
                if t.program.is_empty() {
                    "any"
                } else {
                    &t.program
                },
                if t.class.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", t.class)
                },
                if t.title.is_empty() {
                    String::new()
                } else {
                    format!(" titled {}", t.title)
                }
            ) + match t.maximized {
                Some(true) => ", maximised",
                Some(false) => ", not maximised",
                None => "",
            }
        }
        Test::Var { name, op, value } => {
            format!(
                "{neg}{} {} {}",
                if name.is_empty() { "?" } else { name },
                op.symbol(),
                value
            )
        }
    }
}

/// The one-line description of a node for the canvas and the run log.
pub fn node(n: &Node) -> String {
    match &n.kind {
        Kind::Start => "Start".into(),
        Kind::End => "End".into(),
        Kind::Note(t) => {
            if t.text.is_empty() {
                "Comment".into()
            } else {
                t.text.clone()
            }
        }
        Kind::Frame(f) => {
            if f.title().is_empty() {
                "Comment".into()
            } else {
                f.title().to_string()
            }
        }
        Kind::Reroute => String::new(),
        Kind::Label => format!("Label: {}", n.name),
        Kind::Goto(g) => format!("Go to ➜ {}", g.target),
        Kind::SetVar(s) => format!(
            "{} {} {}",
            if s.var.is_empty() { "?" } else { &s.var },
            s.op.symbol(),
            s.value
        ),
        Kind::If(i) => format!("If {}", condition(&i.condition)),
        Kind::Loop(l) => match l.mode {
            LoopMode::RepeatN => format!("Repeat {}×", l.count),
            LoopMode::Forever => "Loop forever".into(),
            LoopMode::While => format!("While {}", condition(&l.condition)),
            LoopMode::Until => format!("Until {}", condition(&l.condition)),
        },
        Kind::Unset(_) => "not set yet".into(),
        Kind::AutoClick(a) => {
            let spd = if a.max_speed {
                "MAX".to_string()
            } else if a.unit == RateUnit::Sec {
                format!("{}s", short_num(a.interval_ms / 1000.0))
            } else {
                format!("{} CPS", short_num(a.cps))
            };
            let tail = if a.click_limit > 0 {
                format!(" · {}×", a.click_limit)
            } else {
                String::new()
            };
            format!("Auto-click {} · {}{}", a.button.label(), spd, tail)
        }
        Kind::Click(c) => {
            let pre = if c.clicks == 2 { "Double-" } else { "" };
            format!(
                "{}{}{} click ({},{})",
                mod_prefix(&c.mods),
                pre,
                c.button.label(),
                c.x,
                c.y
            )
        }
        Kind::Move(m) => format!("Move to ({},{})", m.x, m.y),
        Kind::Drag(d) => {
            let lead = if d.button == Button::Left {
                "Drag".to_string()
            } else {
                format!("{} drag", d.button.label())
            };
            format!(
                "{}{} ({},{}) → ({},{}) · {} s",
                mod_prefix(&d.mods),
                lead,
                d.x,
                d.y,
                d.to_x,
                d.to_y,
                short_num(drag_duration_ms(d.duration_ms) / 1000.0)
            )
        }
        Kind::Key(k) => {
            let combo = k
                .keys
                .iter()
                .map(|s| s.to_uppercase())
                .collect::<Vec<_>>()
                .join("+");
            match k.mode {
                KeyMode::Down => format!("Hold down: {combo}"),
                KeyMode::Up => {
                    if combo.is_empty() {
                        "Release: all held keys".into()
                    } else {
                        format!("Release: {combo}")
                    }
                }
                _ => {
                    let mut s = format!("Key: {combo}");
                    if k.mode == KeyMode::Hold && k.hold_ms >= 1.0 {
                        s += &format!(" · hold {} s", short_num(k.hold_ms.trunc() / 1000.0));
                    }
                    if k.repeat > 1 {
                        s += &format!(" ×{}", k.repeat);
                    }
                    s
                }
            }
        }
        Kind::Type(t) => {
            let more = if t.text.chars().count() > 24 {
                "…"
            } else {
                ""
            };
            format!("Type: \"{}\"{}", chars(&t.text, 24), more)
        }
        Kind::Scroll(s) => {
            let mut out = format!(
                "{}Scroll {} {}",
                mod_prefix(&s.mods),
                s.direction.arrow(),
                s.amount.max(1)
            );
            if !s.at_cursor {
                out += &format!(" at ({},{})", s.x, s.y);
            }
            let nps = if s.speed_nps.is_finite() {
                s.speed_nps.clamp(0.0, MAX_SCROLL_NPS)
            } else {
                0.0
            };
            if nps > 0.0 {
                out += &format!(" · {}/s", trim_zeros(&format!("{nps:.1}")));
            }
            out
        }
        Kind::Wait(w) => format!("Wait {}", format_duration(w.ms)),
        Kind::DetectImage(d) => {
            let name = file_name(&d.target.image_path);
            if d.then.click {
                format!("Click image «{name}»")
            } else {
                format!("Image «{name}»")
            }
        }
        Kind::DetectText(d) => {
            let t = chars(&d.target.text, 18);
            if d.then.click {
                format!("Click text \"{t}\"")
            } else {
                format!("Text \"{t}\"")
            }
        }
        Kind::DetectPixel(d) => {
            let px = format!(
                "({},{})={}",
                d.target.x,
                d.target.y,
                if d.target.color.is_empty() {
                    "?"
                } else {
                    &d.target.color
                }
            );
            if d.then.click {
                format!("Click pixel {px}")
            } else {
                format!("Pixel {px}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_speech() {
        assert_eq!(format_duration(600.0), "600 ms");
        assert_eq!(format_duration(1500.0), "1.5 s");
        assert_eq!(format_duration(2000.0), "2 s");
        assert_eq!(format_duration(90_000.0), "1 min 30 s");
        assert_eq!(format_duration(600_000.0), "10 min");
        assert_eq!(format_duration(7_200_000.0), "2 h");
        assert_eq!(format_duration(5_400_000.0), "1 h 30 min");
        assert_eq!(format_duration(-4.0), "0 ms");
    }

    fn n(kind: Kind) -> Node {
        Node::new("n9", kind, 0.0, 0.0)
    }

    #[test]
    fn step_summaries() {
        assert_eq!(
            node(&n(Kind::Click(Click {
                x: 640,
                y: 360,
                ..Default::default()
            }))),
            "Left click (640,360)"
        );
        assert_eq!(
            node(&n(Kind::Click(Click {
                x: 1,
                y: 2,
                clicks: 2,
                button: Button::X1,
                mods: vec![Modifier::Shift, Modifier::Ctrl],
                ..Default::default()
            }))),
            "Ctrl+Shift+Double-Back click (1,2)"
        );
        assert_eq!(
            node(&n(Kind::Drag(Drag {
                x: 100,
                y: 200,
                to_x: 300,
                to_y: 200,
                ..Default::default()
            }))),
            "Drag (100,200) → (300,200) · 0.4 s"
        );
        assert_eq!(
            node(&n(Kind::Key(Key {
                keys: vec!["ctrl".into(), "s".into()],
                ..Default::default()
            }))),
            "Key: CTRL+S"
        );
        assert_eq!(
            node(&n(Kind::Key(Key {
                keys: vec!["w".into()],
                mode: KeyMode::Down,
                ..Default::default()
            }))),
            "Hold down: W"
        );
        assert_eq!(
            node(&n(Kind::Key(Key {
                mode: KeyMode::Up,
                ..Default::default()
            }))),
            "Release: all held keys"
        );
        assert_eq!(
            node(&n(Kind::Key(Key {
                keys: vec!["e".into()],
                mode: KeyMode::Hold,
                hold_ms: 1500.0,
                repeat: 3,
                ..Default::default()
            }))),
            "Key: E · hold 1.5 s ×3"
        );
        assert_eq!(
            node(&n(Kind::Wait(Wait {
                ms: 1500.0,
                ..Default::default()
            }))),
            "Wait 1.5 s"
        );
        assert_eq!(node(&n(Kind::Scroll(Scroll::default()))), "Scroll ↓ 3");
        assert_eq!(
            node(&n(Kind::AutoClick(AutoClick::default()))),
            "Auto-click Left · 10 CPS"
        );
        assert_eq!(
            node(&n(Kind::Loop(Loop {
                count: 5,
                ..Default::default()
            }))),
            "Repeat 5×"
        );
        assert_eq!(
            node(&n(Kind::Type(TypeText {
                text: "hello".into(),
                ..Default::default()
            }))),
            "Type: \"hello\""
        );
        assert_eq!(node(&n(Kind::Unset(Unset::default()))), "not set yet");
    }
}
