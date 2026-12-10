// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading any script file: the current format as is, and every file
//! Macronaut 2.x wrote (version 1 step lists, version 2 node graphs, and the
//! hand-edited variants of both) converted to the current format.
//!
//! Script files are plain JSON that people are invited to edit, so the input
//! here is anything. A field that makes no sense falls back to its default
//! and costs only its own setting; only a file that is not a script at all
//! (no nodes list, a node without an id) is refused, with a message that
//! names the file and says nothing was changed.

use crate::script::*;
use crate::value::{Value, parse_num};
use crate::vars::{CmpOp, SetOp, Vars};
use serde_json::{Map, Value as J};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

/// Why a script file could not be opened. Every message names the file and
/// says that nothing was changed, because each one is shown to the user.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LoadError {
    /// The file holds nothing but whitespace.
    #[error(
        "“{file}” is empty. The file is still there, but there is nothing in it to open. Nothing has been changed."
    )]
    Empty {
        /// The file's name, without its folder.
        file: String,
    },
    /// The JSON stops or breaks part-way, as an interrupted save leaves it.
    #[error(
        "“{file}” is not readable as a script — it looks like the file was cut short while being saved \
         ({msg} at character {pos} of {len}). Nothing has been changed; the file is still on disk if you want to look at it."
    )]
    CutShort {
        /// The file's name, without its folder.
        file: String,
        /// What the JSON reader tripped over.
        msg: String,
        /// Where, counted in characters from the start.
        pos: usize,
        /// The file's length in characters.
        len: usize,
    },
    /// Valid JSON whose top level is not an object.
    #[error(
        "“{file}” is valid JSON, but the whole file is {kind} where a script has to be an object — it should start \
         with a “{{” and have \"nodes\" inside it. If this is a list of steps from somewhere else, it is not a script \
         file. Nothing has been changed."
    )]
    NotObject {
        /// The file's name, without its folder.
        file: String,
        /// What the top level is instead, in words.
        kind: &'static str,
    },
    /// An object that is not shaped like a script.
    #[error(
        "“{file}” is valid JSON but is not shaped like a script ({detail}). If you have edited it by hand, that is \
         where to look — {hint}. Nothing has been changed."
    )]
    Shape {
        /// The file's name, without its folder.
        file: String,
        /// What exactly is missing or wrong.
        detail: String,
        /// What a well-formed file needs, for the format the file is in.
        hint: &'static str,
    },
    /// The file could not be read at all, or is not UTF-8 text.
    #[error("“{file}” could not be read ({detail}). Nothing has been changed.")]
    Unreadable {
        /// The file's name, without its folder.
        file: String,
        /// The reason the system gave.
        detail: String,
    },
}

const HINT_OLD: &str =
    "a node needs an \"id\" and a \"type\", and an edge needs \"src\" and \"dst\"";
const HINT_NEW: &str =
    "a node needs an \"id\" and a \"kind\", and a wire needs \"from\", \"port\" and \"to\"";

/// What made an old-format document impossible to convert.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct ShapeError(pub String);

/// Read a script file's text. Returns the script and whether it was in an
/// old format (and so was converted). `file_name` is used in messages only.
pub fn load_any(text: &str, file_name: &str) -> Result<(Script, bool), LoadError> {
    let file = file_name.to_string();
    // Notepad saves UTF-8 with a byte-order mark; it is not part of the JSON.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.trim().is_empty() {
        return Err(LoadError::Empty { file });
    }
    let doc: J = match serde_json::from_str(text) {
        Ok(d) => d,
        Err(e) => {
            let full = e.to_string();
            let msg = full.split(" at line ").next().unwrap_or(&full).to_string();
            let pos = char_offset(text, e.line(), e.column());
            return Err(LoadError::CutShort {
                file,
                msg,
                pos,
                len: text.chars().count(),
            });
        }
    };
    let J::Object(obj) = &doc else {
        return Err(LoadError::NotObject {
            file,
            kind: kind_in_words(&doc),
        });
    };
    if obj.get("format").and_then(J::as_str) == Some(FORMAT) {
        let mut s: Script = serde_json::from_value(doc.clone()).map_err(|e| LoadError::Shape {
            file,
            detail: e.to_string(),
            hint: HINT_NEW,
        })?;
        s.tidy();
        return Ok((s, false));
    }
    let s = convert(&doc).map_err(|e| LoadError::Shape {
        file,
        detail: e.0,
        hint: HINT_OLD,
    })?;
    Ok((s, true))
}

fn kind_in_words(v: &J) -> &'static str {
    match v {
        J::Array(_) => "a list",
        J::String(_) => "a piece of text",
        J::Number(_) => "a number",
        J::Bool(_) => "a true-or-false value",
        J::Null => "null",
        J::Object(_) => "an object",
    }
}

/// The character offset of a 1-based (line, column) position.
fn char_offset(text: &str, line: usize, column: usize) -> usize {
    let mut byte = 0usize;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i + 1 >= line {
            byte += column.saturating_sub(1);
            break;
        }
        byte += l.len();
    }
    let mut b = byte.min(text.len());
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    text.get(..b).map_or(0, |s| s.chars().count())
}

// ---------------------------------------------------------------------------
// Tolerant readers. Each mirrors how Macronaut 2.x read the field, except that
// a value it would have crashed on falls back to the default instead.

fn truthy(v: &J) -> bool {
    match v {
        J::Null => false,
        J::Bool(b) => *b,
        J::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        J::String(s) => !s.is_empty(),
        J::Array(a) => !a.is_empty(),
        J::Object(o) => !o.is_empty(),
    }
}

/// A finite number from a number, a numeric string ("250") or a bool.
fn num(v: &J) -> Option<f64> {
    let f = match v {
        J::Number(n) => n.as_f64(),
        J::String(s) => parse_num(s),
        J::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }?;
    f.is_finite().then_some(f)
}

/// Text from a string or a number; anything else is no text.
fn text_of(v: Option<&J>) -> String {
    match v {
        Some(J::String(s)) => s.clone(),
        Some(J::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A value the way Macronaut 2.x turned it into text for a comparison or a Set.
fn value_text(v: Option<&J>) -> String {
    match v {
        None => String::new(),
        Some(J::String(s)) => s.clone(),
        Some(J::Number(n)) => n.to_string(),
        Some(J::Bool(true)) => "True".into(),
        Some(J::Bool(false)) => "False".into(),
        Some(J::Null) => "None".into(),
        Some(other) => other.to_string(),
    }
}

fn to_i32(f: f64) -> i32 {
    // `as` saturates at the ends of the range.
    f.round() as i32
}
fn to_u32(f: f64) -> u32 {
    f.trunc().max(0.0) as u32
}

/// A step's or a condition's settings.
struct D<'a>(&'a Map<String, J>);

impl D<'_> {
    fn get(&self, k: &str) -> Option<&J> {
        self.0.get(k)
    }
    fn f(&self, k: &str, def: f64) -> f64 {
        self.get(k).map_or(def, |v| num(v).unwrap_or(def))
    }
    fn nonneg(&self, k: &str, def: f64) -> f64 {
        self.f(k, def).max(0.0)
    }
    fn i(&self, k: &str, def: i32) -> i32 {
        self.get(k).and_then(num).map_or(def, to_i32)
    }
    fn u(&self, k: &str, def: u32) -> u32 {
        self.get(k).and_then(num).map_or(def, to_u32)
    }
    fn b(&self, k: &str, def: bool) -> bool {
        self.get(k).map_or(def, truthy)
    }
    fn s(&self, k: &str) -> String {
        text_of(self.get(k))
    }
    fn lower(&self, k: &str) -> String {
        self.s(k).trim().to_ascii_lowercase()
    }
    fn button(&self, k: &str) -> Button {
        self.get(k)
            .and_then(J::as_str)
            .map_or(Button::Left, Button::parse)
    }
    fn region(&self, k: &str) -> Option<Region> {
        let J::Array(a) = self.get(k)? else {
            return None;
        };
        let v: Vec<i32> = a.iter().take(4).filter_map(num).map(to_i32).collect();
        match v.as_slice() {
            [x, y, w, h] if a.len() >= 4 => Some([*x, *y, *w, *h]),
            _ => None,
        }
    }
    /// A list or a single string; filtered to the four modifiers, in a
    /// canonical order. A number or a bool is no modifiers.
    fn mods(&self) -> Vec<Modifier> {
        let mut m: Vec<Modifier> = match self.get("mods") {
            Some(J::String(s)) => Modifier::parse(s).into_iter().collect(),
            Some(J::Array(a)) => a
                .iter()
                .filter_map(J::as_str)
                .filter_map(Modifier::parse)
                .collect(),
            _ => Vec::new(),
        };
        m.sort();
        m.dedup();
        m
    }
    fn color(&self, k: &str) -> String {
        match self.get(k) {
            Some(J::String(s)) => s.trim().to_string(),
            Some(J::Array(a)) if a.len() >= 3 => {
                let c: Vec<u8> = a
                    .iter()
                    .take(3)
                    .map(|v| num(v).unwrap_or(0.0).clamp(0.0, 255.0) as u8)
                    .collect();
                match c.as_slice() {
                    [r, g, b] => format!("#{r:02x}{g:02x}{b:02x}"),
                    _ => String::new(),
                }
            }
            _ => String::new(),
        }
    }
    fn then(&self) -> ThenClick {
        ThenClick {
            click: self.b("click", false),
            button: self.button("button"),
            clicks: self.u("clicks", 1),
            offset_x: self.i("offset_x", 0),
            offset_y: self.i("offset_y", 0),
        }
    }
    fn image(&self) -> ImageTarget {
        ImageTarget {
            image_path: self.s("image_path"),
            confidence: self.f("confidence", 0.8),
            region: self.region("region"),
            timeout_s: self.nonneg("timeout_s", 0.0),
        }
    }
    fn text(&self) -> TextTarget {
        TextTarget {
            text: self.s("text"),
            case_sensitive: self.b("case_sensitive", false),
            min_score: self.f("min_score", 0.5),
            fuzzy: self.b("fuzzy", true),
            region: self.region("region"),
            timeout_s: self.nonneg("timeout_s", 0.0),
            store_var: self.s("store_var"),
            // 2.x had no such option.
            active_window: false,
            window_title: String::new(),
        }
    }
    fn pixel(&self) -> PixelTarget {
        PixelTarget {
            x: self.i("x", 0),
            y: self.i("y", 0),
            color: self.color("color"),
            tolerance: self.u("tolerance", 10),
            timeout_s: self.nonneg("timeout_s", 0.0),
        }
    }
}

fn obj(v: Option<&J>) -> Option<&Map<String, J>> {
    match v {
        Some(J::Object(m)) => Some(m),
        _ => None,
    }
}

/// An old step object (`{"kind", "data", "delay_ms"}`) as a node kind.
fn step_kind(step: Option<&J>, preset: &str) -> Kind {
    let unset = |family: &str| {
        Kind::Unset(Unset {
            family: family.to_string(),
        })
    };
    let Some(st) = obj(step).filter(|m| !m.is_empty()) else {
        return unset(preset);
    };
    let empty = Map::new();
    let d = D(obj(st.get("data")).unwrap_or(&empty));
    let gap = st.get("delay_ms").and_then(num).unwrap_or(0.0).max(0.0);
    let common = Common {
        gap_ms: gap,
        enabled: d.b("enabled", true),
    };
    let kind = st.get("kind").and_then(J::as_str).unwrap_or("");
    match kind {
        "click" => Kind::Click(Click {
            x: d.i("x", 0),
            y: d.i("y", 0),
            button: d.button("button"),
            clicks: d.u("clicks", 1),
            hold: d.b("hold", false),
            hold_ms: d.nonneg("hold_ms", 1000.0),
            mods: d.mods(),
            common,
        }),
        "move" => Kind::Move(Move {
            x: d.i("x", 0),
            y: d.i("y", 0),
            common,
        }),
        "drag" => Kind::Drag(Drag {
            x: d.i("x", 0),
            y: d.i("y", 0),
            to_x: d.i("to_x", 0),
            to_y: d.i("to_y", 0),
            button: d.button("button"),
            duration_ms: d
                .f("duration_ms", crate::motion::DEFAULT_DRAG_MS)
                .clamp(0.0, crate::motion::MAX_DRAG_MS),
            mods: d.mods(),
            common,
        }),
        "scroll" => {
            // Absent is 3; zero, null or unreadable is 1; never below 1.
            let amount = match d.get("amount") {
                None => 3,
                Some(v) => num(v).map_or(1, |f| to_u32(f).max(1)),
            };
            Kind::Scroll(Scroll {
                direction: d
                    .get("direction")
                    .and_then(J::as_str)
                    .map_or(Direction::Down, Direction::parse),
                amount,
                speed_nps: d
                    .f("speed_nps", 0.0)
                    .clamp(0.0, crate::motion::MAX_SCROLL_NPS),
                at_cursor: d.b("at_cursor", true),
                x: d.i("x", 0),
                y: d.i("y", 0),
                mods: d.mods(),
                common,
            })
        }
        "key" | "combo" => {
            let keys = match d.get("keys") {
                Some(J::String(s)) if !s.is_empty() => vec![s.clone()],
                Some(J::Array(a)) => a
                    .iter()
                    .map(|v| text_of(Some(v)))
                    .filter(|s| !s.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            let hold_ms = d.nonneg("hold_ms", 0.0);
            // Files written before the mode field existed: a hold time meant hold.
            let mode = match d.lower("mode").as_str() {
                "tap" => KeyMode::Tap,
                "hold" => KeyMode::Hold,
                "down" => KeyMode::Down,
                "up" => KeyMode::Up,
                _ if hold_ms.trunc() > 0.0 => KeyMode::Hold,
                _ => KeyMode::Tap,
            };
            let repeat = d
                .get("repeat")
                .and_then(num)
                .map_or(1, |f| to_u32(f).max(1));
            Kind::Key(Key {
                keys,
                mode,
                hold_ms,
                repeat,
                common,
            })
        }
        "text" => Kind::Type(TypeText {
            text: d.s("text"),
            send_as: match d.lower("send_as").as_str() {
                "chars" => SendAs::Chars,
                "keys" => SendAs::Keys,
                _ => SendAs::Auto,
            },
            speed_cps: d.nonneg("speed_cps", 0.0),
            key_positions: match d.lower("key_positions").as_str() {
                "layout" => KeyPositions::Layout,
                "us" => KeyPositions::Us,
                _ => KeyPositions::Default,
            },
            common,
        }),
        "wait" => Kind::Wait(Wait {
            ms: d.nonneg("ms", 0.0),
            common,
        }),
        "wait_image" => Kind::DetectImage(DetectImage {
            target: d.image(),
            then: d.then(),
            common,
        }),
        "wait_text" => Kind::DetectText(DetectText {
            target: d.text(),
            then: d.then(),
            common,
        }),
        "wait_pixel" => Kind::DetectPixel(DetectPixel {
            target: d.pixel(),
            then: d.then(),
            common,
        }),
        "autoclick" => {
            let hold_fallback = d.f("hold_ms", 100.0);
            let conf_fallback = d.f("confidence", 0.8);
            let fixed_default = d.get("position").and_then(J::as_str) == Some("fixed");
            let def = AutoClick::default();
            Kind::AutoClick(AutoClick {
                button: d.button("button"),
                click_type: match d.lower("click_type").as_str() {
                    "double" => ClickType::Double,
                    "hold" => ClickType::Hold,
                    _ => ClickType::Single,
                },
                hold_duration_ms: d.nonneg("hold_duration_ms", hold_fallback.max(0.0)),
                unit: if d.lower("unit") == "sec" {
                    RateUnit::Sec
                } else {
                    RateUnit::Cps
                },
                cps: d.nonneg("cps", 10.0),
                interval_ms: d.nonneg("interval_ms", 1000.0),
                max_speed: d.b("max_speed", false),
                randomize: d.b("randomize", false),
                random_range_ms: d.nonneg("random_range_ms", 100.0),
                click_limit: d
                    .get("click_limit")
                    .and_then(num)
                    .map_or(0, |f| f.trunc().max(0.0) as u64),
                stop_after_secs: d.nonneg("stop_after_secs", 0.0),
                use_fixed: d.b("use_fixed", fixed_default),
                fixed_x: d.i("fixed_x", 0),
                fixed_y: d.i("fixed_y", 0),
                human_mode: d.b("human_mode", false),
                jitter_px: d.nonneg("jitter_px", 5.0),
                use_region: d.b("use_region", false),
                region: d.region("region").unwrap_or(def.region),
                pause_on_focus: d.b("pause_on_focus", false),
                focus_window: d.s("focus_window"),
                wait_for_image: d.b("wait_for_image", false),
                image_path: d.s("image_path"),
                image_confidence: d.f("image_confidence", conf_fallback),
                common,
            })
        }
        "" => unset(preset),
        other => unset(other),
    }
}

/// An old `condition` object. Absent or empty means "always"; a type Macronaut 2.x
/// did not know answered false, which is what "never" says.
fn condition(v: Option<&J>) -> Condition {
    let Some(c) = obj(v).filter(|m| !m.is_empty()) else {
        return Condition::default();
    };
    let d = D(c);
    let negate = d.b("negate", false);
    let test = match c.get("type") {
        None => Test::Always,
        Some(J::String(t)) => match t.as_str() {
            "always" => Test::Always,
            "never" => Test::Never,
            "var" => Test::Var {
                name: d.s("name"),
                op: match c.get("op") {
                    None => CmpOp::Eq,
                    Some(J::String(s)) => CmpOp::parse(s),
                    // Macronaut 2.x read every operator it did not know as "not equal".
                    Some(_) => CmpOp::Ne,
                },
                value: value_text(c.get("value")),
            },
            "image" => Test::Image(d.image()),
            "text" => Test::Text(d.text()),
            "pixel" => Test::Pixel(d.pixel()),
            _ => Test::Never,
        },
        Some(_) => Test::Never,
    };
    Condition { negate, test }
}

fn loop_kind(d: &D) -> Loop {
    let mode = match d.get("mode") {
        None => LoopMode::RepeatN,
        Some(J::String(s)) => match s.as_str() {
            "repeat_n" => LoopMode::RepeatN,
            "while" => LoopMode::While,
            "until" => LoopMode::Until,
            // Macronaut 2.x kept going for any mode it did not know.
            _ => LoopMode::Forever,
        },
        Some(_) => LoopMode::Forever,
    };
    let count = match d.get("count") {
        None => 1,
        Some(v) => num(v).map_or(0, |f| f.trunc() as i64),
    };
    // 0, absent or unreadable is the default cap; a negative cap never iterates.
    let max_iters = match d.get("max_iters").and_then(num).map(f64::trunc) {
        Some(f) if f < 0.0 => 0,
        Some(f) if f > 0.0 => f as u64,
        _ => 100_000,
    };
    Loop {
        mode,
        count,
        max_iters,
        condition: condition(d.get("condition")),
    }
}

fn set_var_kind(var: String, d: &D) -> SetVar {
    let value = value_text(d.get("value"));
    let op = match d.get("op") {
        None => SetOp::Set,
        Some(v) => match v.as_str() {
            Some("set") => SetOp::Set,
            Some("add") => SetOp::Add,
            Some("sub") => SetOp::Sub,
            Some("mul") => SetOp::Mul,
            Some("div") => SetOp::Div,
            _ => {
                // Macronaut 2.x, for an operator it did not know, stored the current
                // value back as a number when the operand read as one, and
                // changed nothing otherwise. "+= 0" does the first; "+= text"
                // does the second.
                let unchanged = if parse_num(&value).is_none() && !value.contains('{') {
                    value
                } else {
                    "0".into()
                };
                return SetVar {
                    var,
                    op: SetOp::Add,
                    value: unchanged,
                };
            }
        },
    };
    SetVar { var, op, value }
}

fn on_error(m: &Map<String, J>) -> OnError {
    let d = D(m);
    OnError {
        retries: d.u("retries", 0),
        retry_delay_s: match m.get("retry_delay_s") {
            None => 0.5,
            Some(v) => num(v).unwrap_or(0.0).max(0.0),
        },
        mode: match d.lower("mode").as_str() {
            "skip" | "continue" => ErrorMode::Skip,
            "goto" => ErrorMode::Goto,
            _ => ErrorMode::Stop,
        },
        goto: String::new(),
    }
}

/// Turn any old-format document into a script.
pub fn convert(doc: &J) -> Result<Script, ShapeError> {
    let J::Object(o) = doc else {
        return Err(ShapeError("the file is not an object".into()));
    };
    let version = match o.get("version") {
        None => Some(1.0),
        Some(v) => num(v),
    };
    let is_v1 =
        !o.contains_key("nodes") || (version.is_some_and(|v| v < 2.0) && o.contains_key("steps"));
    let mut s = if is_v1 { from_steps(o) } else { from_graph(o)? };
    s.variables = match o.get("variables") {
        Some(J::Object(m)) => m
            .iter()
            .map(|(k, v)| (k.clone(), Value::from(v.clone())))
            .collect::<Vars>(),
        _ => Vars::new(),
    };
    s.meta = obj(o.get("meta")).cloned().unwrap_or_default();
    let from = version.unwrap_or(if is_v1 { 1.0 } else { 2.0 });
    let from = if from.fract() == 0.0 && from.abs() < 1e15 {
        J::from(from as i64)
    } else {
        serde_json::Number::from_f64(from).map_or(J::from(2), J::Number)
    };
    s.meta.insert("converted_from".into(), from);
    s.tidy();
    Ok(s)
}

/// A version 1 file: a list of steps, run top to bottom.
fn from_steps(o: &Map<String, J>) -> Script {
    let steps: &[J] = match o.get("steps") {
        Some(J::Array(a)) => a,
        _ => &[],
    };
    let mut s = Script::default();
    let mut start = Node::new("n1", Kind::Start, 0.0, 0.0);
    start.name = START_NAME.into();
    s.nodes.push(start);
    let mut prev = "n1".to_string();
    let mut y = 120.0;
    for st in steps {
        let id = s.add(step_kind(Some(st), ""), 0.0, y);
        s.connect(&prev, Port::Out, &id);
        prev = id;
        y += 120.0;
    }
    let end = s.add(Kind::End, 0.0, y);
    s.connect(&prev, Port::Out, &end);
    s
}

struct OldNode {
    id: String,
    ty: String,
    data: Map<String, J>,
    x: f64,
    y: f64,
}

/// A jump that has to land where Macronaut 2.x would have landed it.
struct Jump {
    node: usize,
    on_error: bool,
    to: Option<usize>,
    asked: String,
}

fn id_of(v: Option<&J>, what: &str, key: &str) -> Result<String, ShapeError> {
    match v {
        Some(J::String(s)) => Ok(s.clone()),
        Some(J::Number(n)) => Ok(n.to_string()),
        None => Err(ShapeError(format!("{what} has no \"{key}\""))),
        Some(_) => Err(ShapeError(format!(
            "{what} has an \"{key}\" that is not text"
        ))),
    }
}

/// A version 2 file: nodes and edges.
fn from_graph(o: &Map<String, J>) -> Result<Script, ShapeError> {
    let J::Array(raw_nodes) = o.get("nodes").unwrap_or(&J::Null) else {
        return Err(ShapeError("\"nodes\" is not a list".into()));
    };
    let mut old: Vec<OldNode> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for nd in raw_nodes {
        let J::Object(m) = nd else {
            return Err(ShapeError("a node is not an object".into()));
        };
        let id = id_of(m.get("id"), "a node", "id")?;
        let ty = match m.get("type") {
            None => return Err(ShapeError(format!("node “{id}” has no \"type\""))),
            Some(J::String(t)) => t.clone(),
            Some(other) => other.to_string(),
        };
        let n = OldNode {
            id: id.clone(),
            ty,
            data: obj(m.get("data")).cloned().unwrap_or_default(),
            x: m.get("x").and_then(num).unwrap_or(0.0),
            y: m.get("y").and_then(num).unwrap_or(0.0),
        };
        // A repeated id replaces the earlier node in its place, as Macronaut 2.x did.
        match by_id.get(&id).and_then(|&i| old.get_mut(i)) {
            Some(slot) => *slot = n,
            None => {
                by_id.insert(id, old.len());
                old.push(n);
            }
        }
    }
    let mut edges: Vec<(String, String, String)> = Vec::new();
    match o.get("edges") {
        None | Some(J::Null) => {}
        Some(J::Array(a)) => {
            for e in a {
                let J::Object(m) = e else {
                    return Err(ShapeError("an edge is not an object".into()));
                };
                let src = id_of(m.get("src"), "an edge", "src")?;
                let dst = id_of(m.get("dst"), "an edge", "dst")?;
                let port = match m.get("src_port") {
                    None => "out".to_string(),
                    Some(J::String(p)) => p.clone(),
                    Some(_) => String::new(),
                };
                edges.push((src, port, dst));
            }
        }
        Some(_) => return Err(ShapeError("\"edges\" is not a list".into())),
    }

    // Names as Macronaut 2.x saw them: a Set-variable node's "name" is its variable,
    // but a Go to by name could still land on it.
    let mut pynames: Vec<String> = old.iter().map(|n| text_of(n.data.get("name"))).collect();
    if let Some(i) = old.iter().position(|n| n.ty == "start") {
        let taken = pynames.iter().any(|p| p == START_NAME);
        if let Some(p) = pynames.get_mut(i)
            && p.is_empty()
            && !taken
        {
            *p = START_NAME.into();
        }
    }
    let wired: HashSet<&str> = edges
        .iter()
        .flat_map(|(a, _, b)| [a.as_str(), b.as_str()])
        .collect();

    let mut s = Script::default();
    for (n, pyname) in old.iter().zip(&pynames) {
        let d = D(&n.data);
        let frame = || {
            let w = n.data.get("w").map_or(Some(FRAME_DEFAULT.0), num);
            let h = n.data.get("h").map_or(Some(FRAME_DEFAULT.1), num);
            let (w, h) = match (w, h) {
                (Some(w), Some(h)) => (w, h),
                _ => FRAME_DEFAULT,
            };
            Kind::Frame(Frame {
                text: d.s("text"),
                w: w.max(FRAME_MIN.0),
                h: h.max(FRAME_MIN.1),
            })
        };
        let kind = match n.ty.as_str() {
            "start" => Kind::Start,
            "end" => Kind::End,
            "label" => Kind::Label,
            "reroute" => Kind::Reroute,
            "goto" => Kind::Goto(Goto::default()),
            "if" => Kind::If(If {
                condition: condition(d.get("condition")),
            }),
            "loop" => Kind::Loop(loop_kind(&d)),
            "set_var" => Kind::SetVar(set_var_kind(pyname.clone(), &d)),
            "frame" => frame(),
            // A comment in the middle of a wire passes the run on; one with no
            // wires can do nothing and is a box drawn behind the graph.
            "comment" if wired.contains(n.id.as_str()) => Kind::Note(Note { text: d.s("text") }),
            "comment" => frame(),
            "action" => step_kind(
                d.get("step"),
                d.get("preset_kind").and_then(J::as_str).unwrap_or(""),
            ),
            other => Kind::Note(Note {
                text: other.to_string(),
            }),
        };
        let mut node = Node::new(n.id.clone(), kind, n.x, n.y);
        if n.ty != "set_var" {
            node.name = pyname.clone();
        }
        node.delay_ms = d
            .get("delay_before_ms")
            .and_then(num)
            .unwrap_or(0.0)
            .max(0.0);
        node.color = d.get("color").and_then(J::as_str).map(str::to_string);
        if n.ty == "action" {
            node.on_error = obj(d.get("on_error")).map(on_error);
        }
        s.nodes.push(node);
    }

    // Wires: the first edge on each port is the one Macronaut 2.x followed.
    let mut seen = HashSet::new();
    for (src, port, dst) in &edges {
        if !seen.insert((src.clone(), port.clone())) {
            continue;
        }
        let Some(p) = Port::parse(port) else { continue };
        let offered = s.node(src).is_some_and(|n| n.kind.ports().contains(&p));
        if offered && s.node(dst).is_some() {
            s.wires.push(Wire {
                from: src.clone(),
                port: p,
                to: dst.clone(),
            });
        }
    }

    // Jumps, resolved the way Macronaut 2.x resolved them.
    let find_name = |t: &str| {
        if t.is_empty() {
            None
        } else {
            pynames.iter().position(|p| p == t)
        }
    };
    let find_label = |t: &str| {
        if t.is_empty() {
            None
        } else {
            old.iter()
                .zip(&pynames)
                .position(|(n, p)| n.ty == "label" && p == t)
        }
    };
    let mut jumps = Vec::new();
    for (i, n) in old.iter().enumerate() {
        let d = D(&n.data);
        if n.ty == "goto" {
            let (asked, to) = if d.get("target_name").is_some_and(truthy) {
                let t = d.s("target_name");
                let to = find_name(&t);
                (t, to)
            } else if d.get("target_label").is_some_and(truthy) {
                let t = d.s("target_label");
                let to = find_label(&t);
                (t, to)
            } else {
                let t = d.s("target");
                let to = by_id.get(&t).copied();
                (t, to)
            };
            jumps.push(Jump {
                node: i,
                on_error: false,
                to,
                asked,
            });
        } else if n.ty == "action" {
            let Some(oe) = obj(d.get("on_error")) else {
                continue;
            };
            if D(oe).lower("mode") != "goto" {
                continue;
            }
            let t = if oe.get("goto_name").is_some_and(truthy) {
                text_of(oe.get("goto_name"))
            } else {
                text_of(oe.get("goto_label"))
            };
            let to = find_name(&t).or_else(|| find_label(&t));
            jumps.push(Jump {
                node: i,
                on_error: true,
                to,
                asked: t,
            });
        }
    }
    let reserved: HashSet<String> = jumps
        .iter()
        .filter(|j| j.to.is_none())
        .map(|j| j.asked.clone())
        .collect();
    for j in &jumps {
        let target = match j.to {
            Some(t) => {
                let preferred = match pynames.get(t) {
                    Some(p) if !p.is_empty() => p.clone(),
                    _ => old.get(t).map(|n| n.id.clone()).unwrap_or_default(),
                };
                ensure_named(&mut s.nodes, t, &preferred, &reserved)
            }
            None => {
                // Keep the name that was asked for so the run log can say it,
                // but never one that would now land somewhere.
                let mut t = j.asked.clone();
                while s.index_by_name(&t).is_some() {
                    t.push_str(" (missing)");
                }
                t
            }
        };
        let Some(node) = s.nodes.get_mut(j.node) else {
            continue;
        };
        if j.on_error {
            if let Some(oe) = node.on_error.as_mut() {
                oe.goto = target;
            }
        } else if let Kind::Goto(g) = &mut node.kind {
            g.target = target;
        }
    }
    Ok(s)
}

/// Make node `idx` the first node carrying its name, naming it if needed,
/// and return that name. A new name avoids every other node's name and the
/// names jumps are looking for in vain.
fn ensure_named(
    nodes: &mut [Node],
    idx: usize,
    preferred: &str,
    reserved: &HashSet<String>,
) -> String {
    let current = nodes.get(idx).map(|n| n.name.clone()).unwrap_or_default();
    if !current.is_empty() && nodes.iter().position(|n| n.name == current) == Some(idx) {
        return current;
    }
    let base = if preferred.is_empty() {
        "target"
    } else {
        preferred
    };
    let mut k = 1u64;
    loop {
        let cand = if k == 1 {
            base.to_string()
        } else {
            format!("{base} {k}")
        };
        let taken = reserved.contains(&cand)
            || nodes
                .iter()
                .enumerate()
                .any(|(j, n)| j != idx && n.name == cand);
        if !taken {
            if let Some(n) = nodes.get_mut(idx) {
                n.name = cand.clone();
            }
            return cand;
        }
        k += 1;
    }
}

#[cfg(test)]
mod tests;
