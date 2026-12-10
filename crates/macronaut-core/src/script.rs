// SPDX-License-Identifier: GPL-3.0-or-later
//! The script format, version 3: a graph of nodes joined by wires.
//!
//! One node is one step. Its `kind` says what it does and the fields beside
//! it are that kind's settings; there is no nested "step" object and no
//! field whose absence means something. Files written by Macronaut 2.x
//! (versions 1 and 2) are read by `convert`.

use crate::vars::{CmpOp, SetOp, Vars};
use serde::{Deserialize, Serialize};

/// The `format` value that marks a file as a Macronaut script.
pub const FORMAT: &str = "macronaut-script";
/// The format version this crate writes.
pub const VERSION: u32 = 3;

/// The smallest a frame may be: width, height.
pub const FRAME_MIN: (f64, f64) = (180.0, 120.0);
/// A new frame's size: width, height.
pub const FRAME_DEFAULT: (f64, f64) = (420.0, 260.0);
/// The Start node's default name, so a Go to can jump back to the beginning.
pub const START_NAME: &str = "start";

/// Free-form JSON kept as it was read.
pub type Extra = serde_json::Map<String, serde_json::Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A script: nodes joined by wires, plus the variables a run starts with.
pub struct Script {
    /// Always `FORMAT`.
    pub format: String,
    /// The format version the file was written in.
    pub version: u32,
    #[serde(default)]
    /// The steps, in file order. The order decides which node a run starts at when there is no Start, and which node a name finds first.
    pub nodes: Vec<Node>,
    #[serde(default)]
    /// Which port of which node leads where.
    pub wires: Vec<Wire>,
    #[serde(default, skip_serializing_if = "Vars::is_empty")]
    /// The variables a run starts with.
    pub variables: Vars,
    #[serde(default, skip_serializing_if = "Extra::is_empty")]
    /// Anything else the file carries, kept as it was.
    pub meta: Extra,
}

impl Default for Script {
    fn default() -> Self {
        Script {
            format: FORMAT.to_string(),
            version: VERSION,
            nodes: Vec::new(),
            wires: Vec::new(),
            variables: Vars::new(),
            meta: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// One step of a script.
pub struct Node {
    /// Unique within the script; wires refer to it.
    pub id: String,
    /// Where the node sits on the canvas: [x, y].
    #[serde(default)]
    pub pos: [f64; 2],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    /// The name the user gave it; Go to jumps by name.
    pub name: String,
    /// A header tint the user picked, "#rrggbb". Stored as "tint": a Detect
    /// pixel node's own `color` (what it looks for) sits at the same level.
    #[serde(default, rename = "tint", skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// "Delay before": a fixed pause before the node runs. Not applied to
    /// Start, Click, Auto-click and Move.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// What a failed step does when its error port is not wired.
    pub on_error: Option<OnError>,
    #[serde(flatten)]
    /// What the node does, and its settings.
    pub kind: Kind,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn is_true(v: &bool) -> bool {
    *v
}
fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn half() -> f64 {
    0.5
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A connection from one node's output port to another node.
pub struct Wire {
    /// The id of the node the wire leaves.
    pub from: String,
    #[serde(default)]
    /// The port it leaves by.
    pub port: Port,
    /// The id of the node it enters.
    pub to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// An output port. Each port holds at most one wire.
pub enum Port {
    #[default]
    /// The way on.
    Out,
    /// An If's yes.
    True,
    /// An If's no.
    False,
    /// A Loop's way into its body.
    Body,
    /// A Loop's way out when it is finished.
    Done,
    /// A Detect's way out when it did not find its target.
    Error,
}

impl Port {
    /// The port's name in the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Port::Out => "out",
            Port::True => "true",
            Port::False => "false",
            Port::Body => "body",
            Port::Done => "done",
            Port::Error => "error",
        }
    }
    /// Read a port's name; `None` for one that does not exist.
    pub fn parse(s: &str) -> Option<Port> {
        Some(match s {
            "out" => Port::Out,
            "true" => Port::True,
            "false" => Port::False,
            "body" => Port::Body,
            "done" => Port::Done,
            "error" => Port::Error,
            _ => return None,
        })
    }
}

/// What a failed step does when its error port is not wired.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnError {
    #[serde(default)]
    /// How many times to try again before giving up.
    pub retries: u32,
    #[serde(default = "half")]
    /// The pause between tries, in seconds.
    pub retry_delay_s: f64,
    #[serde(default)]
    /// What to do once the tries are used up.
    pub mode: ErrorMode,
    /// The node name to jump to when `mode` is `goto`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goto: String,
}
impl Default for OnError {
    fn default() -> Self {
        OnError {
            retries: 0,
            retry_delay_s: 0.5,
            mode: ErrorMode::Stop,
            goto: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// What a failed step does when its error port is not wired.
pub enum ErrorMode {
    #[default]
    /// End the run as an error.
    Stop,
    /// Carry on out of the `out` port.
    Skip,
    /// Jump to the node named in `goto`.
    Goto,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
/// What a node does. The JSON tag is `kind`; the variant's settings sit beside it.
pub enum Kind {
    /// Where a run begins.
    Start,
    /// Ends the run.
    End,
    /// A mouse click.
    Click(Click),
    /// Clicks over and over until a limit, a time-out or Stop.
    AutoClick(AutoClick),
    /// Moves the pointer.
    Move(Move),
    /// Presses, moves and releases a mouse button.
    Drag(Drag),
    /// Turns the mouse wheel.
    Scroll(Scroll),
    /// Presses, holds or releases keys.
    Key(Key),
    /// Types text.
    Type(TypeText),
    /// Waits a fixed time.
    Wait(Wait),
    /// Waits for an image on the screen.
    DetectImage(DetectImage),
    /// Waits for text on the screen.
    DetectText(DetectText),
    /// Waits for a pixel colour on the screen.
    DetectPixel(DetectPixel),
    /// Branches on a condition.
    If(If),
    /// Repeats its body.
    Loop(Loop),
    /// Sets or changes a variable.
    SetVar(SetVar),
    /// A place a Go to can jump to by name.
    Label,
    /// Jumps to the node with a name.
    Goto(Goto),
    /// A bend in a wire; passes the run on.
    Reroute,
    /// A titled box drawn behind the graph. Not part of the run.
    Frame(Frame),
    /// A wired note from old scripts: passes straight through.
    Note(Note),
    /// A node dropped on the canvas whose settings were never filled in.
    Unset(Unset),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// A mouse button.
pub enum Button {
    #[default]
    /// The left button.
    Left,
    /// The right button.
    Right,
    /// The wheel button.
    Middle,
    /// The thumb button Windows calls Back.
    X1,
    /// The thumb button Windows calls Forward.
    X2,
}
impl Button {
    /// The button's name as a person says it.
    pub fn label(self) -> &'static str {
        match self {
            Button::Left => "Left",
            Button::Right => "Right",
            Button::Middle => "Middle",
            Button::X1 => "Back",
            Button::X2 => "Forward",
        }
    }
    /// Read a button's name; anything unknown is the left button.
    pub fn parse(s: &str) -> Button {
        match s.trim().to_ascii_lowercase().as_str() {
            "right" => Button::Right,
            "middle" => Button::Middle,
            "x1" => Button::X1,
            "x2" => Button::X2,
            _ => Button::Left,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
/// A modifier key held over a pointer step. Declared in the canonical order.
pub enum Modifier {
    /// Control.
    Ctrl,
    /// Alt.
    Alt,
    /// Shift.
    Shift,
    /// The Windows key.
    Win,
}
impl Modifier {
    /// The modifier's name in the file.
    pub fn as_str(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Alt => "alt",
            Modifier::Shift => "shift",
            Modifier::Win => "win",
        }
    }
    /// Read a modifier's name, ignoring case and spaces.
    pub fn parse(s: &str) -> Option<Modifier> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "ctrl" => Modifier::Ctrl,
            "alt" => Modifier::Alt,
            "shift" => Modifier::Shift,
            "win" => Modifier::Win,
            _ => return None,
        })
    }
}

/// Settings every step that acts shares.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Common {
    /// The recorded gap before this step. Scaled by the run's speed, and the
    /// pointer's glide to the step's target is paid out of it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_ms: f64,
    /// A disabled step is skipped and counts as done.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}
impl Default for Common {
    fn default() -> Self {
        Common {
            gap_ms: 0.0,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A mouse click at a point.
pub struct Click {
    #[serde(default)]
    /// Where, in logical pixels.
    pub x: i32,
    #[serde(default)]
    /// Where, in logical pixels.
    pub y: i32,
    #[serde(default)]
    /// Which button.
    pub button: Button,
    #[serde(default = "one")]
    /// How many clicks back to back; 2 is a double-click.
    pub clicks: u32,
    /// Press, keep the button down for `hold_ms`, release.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hold: bool,
    #[serde(default = "thousand", skip_serializing_if = "is_thousand")]
    /// How long a held click keeps the button down.
    pub hold_ms: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Modifiers held over the click.
    pub mods: Vec<Modifier>,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
fn is_thousand(v: &f64) -> bool {
    *v == 1000.0
}
impl Default for Click {
    fn default() -> Self {
        Click {
            x: 0,
            y: 0,
            button: Button::Left,
            clicks: 1,
            hold: false,
            hold_ms: 1000.0,
            mods: vec![],
            common: Common::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// The unit an Auto-click shows its rate in.
pub enum RateUnit {
    #[default]
    /// Clicks per second.
    Cps,
    /// Seconds between clicks.
    Sec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// What one Auto-click click is.
pub enum ClickType {
    #[default]
    /// A single click.
    Single,
    /// A double click.
    Double,
    /// A press held for `hold_duration_ms`.
    Hold,
}

/// Clicks over and over until a limit, a time-out or Stop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoClick {
    /// Which button.
    pub button: Button,
    /// What one click is.
    pub click_type: ClickType,
    /// How long a `hold` click keeps the button down.
    pub hold_duration_ms: f64,
    /// The unit the node shows its rate in.
    pub unit: RateUnit,
    /// The rate the node shows; the interval is what runs.
    pub cps: f64,
    /// The time between clicks.
    pub interval_ms: f64,
    /// Click as fast as the engine can.
    pub max_speed: bool,
    /// Vary each interval by up to this much either way.
    pub randomize: bool,
    /// How far either way each interval may vary.
    pub random_range_ms: f64,
    /// Stop after this many clicks; 0 is no limit.
    pub click_limit: u64,
    /// Stop after this many seconds; 0 is no limit.
    pub stop_after_secs: f64,
    /// Click at (`fixed_x`, `fixed_y`) instead of where the pointer is.
    pub use_fixed: bool,
    /// Where to click when `use_fixed` is on.
    pub fixed_x: i32,
    /// Where to click when `use_fixed` is on.
    pub fixed_y: i32,
    /// Vary position, rhythm and hold the way a hand does.
    pub human_mode: bool,
    /// How far human mode moves each click, in pixels.
    pub jitter_px: f64,
    /// Keep every click inside `region`.
    pub use_region: bool,
    /// The area clicks stay inside: x, y, width, height.
    pub region: Region,
    /// Pause while the window named in `focus_window` is not in front.
    pub pause_on_focus: bool,
    /// Part of the window title to wait for.
    pub focus_window: String,
    /// Only click while `image_path` is on the screen.
    pub wait_for_image: bool,
    /// The image to wait for.
    pub image_path: String,
    /// How close a match must be, 0 to 1.
    pub image_confidence: f64,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
impl Default for AutoClick {
    fn default() -> Self {
        AutoClick {
            button: Button::Left,
            click_type: ClickType::Single,
            hold_duration_ms: 100.0,
            unit: RateUnit::Cps,
            cps: 10.0,
            interval_ms: 1000.0,
            max_speed: false,
            randomize: false,
            random_range_ms: 100.0,
            click_limit: 0,
            stop_after_secs: 0.0,
            use_fixed: false,
            fixed_x: 0,
            fixed_y: 0,
            human_mode: false,
            jitter_px: 5.0,
            use_region: false,
            region: [0, 0, 1920, 1080],
            pause_on_focus: false,
            focus_window: String::new(),
            wait_for_image: false,
            image_path: String::new(),
            image_confidence: 0.8,
            common: Common::default(),
        }
    }
}
fn thousand() -> f64 {
    1000.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Moves the pointer to a point.
pub struct Move {
    #[serde(default)]
    /// Where, in logical pixels.
    pub x: i32,
    #[serde(default)]
    /// Where, in logical pixels.
    pub y: i32,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// Press at one point, travel, release at another.
pub struct Drag {
    #[serde(default)]
    /// Where the press happens.
    pub x: i32,
    #[serde(default)]
    /// Where the press happens.
    pub y: i32,
    #[serde(default)]
    /// Where the release happens.
    pub to_x: i32,
    #[serde(default)]
    /// Where the release happens.
    pub to_y: i32,
    #[serde(default)]
    /// Which button.
    pub button: Button,
    /// How long the pointer travels. Real time: the run's speed leaves it be.
    #[serde(default = "drag_ms")]
    pub duration_ms: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Modifiers held over the drag.
    pub mods: Vec<Modifier>,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
fn drag_ms() -> f64 {
    crate::motion::DEFAULT_DRAG_MS
}
impl Default for Drag {
    fn default() -> Self {
        Drag {
            x: 0,
            y: 0,
            to_x: 0,
            to_y: 0,
            button: Button::Left,
            duration_ms: drag_ms(),
            mods: vec![],
            common: Common::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// Which way a wheel turns.
pub enum Direction {
    /// Away from the user.
    Up,
    #[default]
    /// Towards the user.
    Down,
    /// Tilted left.
    Left,
    /// Tilted right.
    Right,
}
impl Direction {
    /// (dx, dy) of one notch: +y is up, +x is right, as Windows has it.
    pub fn vector(self) -> (i32, i32) {
        match self {
            Direction::Up => (0, 1),
            Direction::Down => (0, -1),
            Direction::Right => (1, 0),
            Direction::Left => (-1, 0),
        }
    }
    /// An arrow for the summary.
    pub fn arrow(self) -> &'static str {
        match self {
            Direction::Up => "↑",
            Direction::Down => "↓",
            Direction::Left => "←",
            Direction::Right => "→",
        }
    }
    /// Read a direction; anything unknown is down.
    pub fn parse(s: &str) -> Direction {
        match s.trim().to_ascii_lowercase().as_str() {
            "up" => Direction::Up,
            "left" => Direction::Left,
            "right" => Direction::Right,
            _ => Direction::Down,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// Turns the mouse wheel.
pub struct Scroll {
    #[serde(default)]
    /// Which way.
    pub direction: Direction,
    /// Wheel notches, at least 1.
    #[serde(default = "three")]
    pub amount: u32,
    /// Notches per second; 0 is as fast as they can be sent.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub speed_nps: f64,
    #[serde(default = "yes")]
    /// Scroll where the pointer is, rather than at `x`, `y`.
    pub at_cursor: bool,
    #[serde(default)]
    /// Where to scroll when not at the pointer.
    pub x: i32,
    #[serde(default)]
    /// Where to scroll when not at the pointer.
    pub y: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Modifiers held over the scroll.
    pub mods: Vec<Modifier>,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
fn three() -> u32 {
    3
}
impl Default for Scroll {
    fn default() -> Self {
        Scroll {
            direction: Direction::Down,
            amount: 3,
            speed_nps: 0.0,
            at_cursor: true,
            x: 0,
            y: 0,
            mods: vec![],
            common: Common::default(),
        }
    }
}

/// How a key step presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeyMode {
    /// Press, hold long enough to be seen, release.
    #[default]
    Tap,
    /// Press, wait `hold_ms`, release.
    Hold,
    /// Press and move on; released by an `Up` or when the run ends.
    Down,
    /// Release these keys; no keys means everything held.
    Up,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// Presses, holds or releases keys.
pub struct Key {
    #[serde(default)]
    /// The keys, by name; together they are a combination.
    pub keys: Vec<String>,
    #[serde(default)]
    /// How it presses.
    pub mode: KeyMode,
    #[serde(default, skip_serializing_if = "is_zero")]
    /// How long `Hold` keeps them down.
    pub hold_ms: f64,
    #[serde(default = "one")]
    /// How many times to press; at least 1.
    pub repeat: u32,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
impl Default for Key {
    fn default() -> Self {
        Key {
            keys: vec![],
            mode: KeyMode::Tap,
            hold_ms: 0.0,
            repeat: 1,
            common: Common::default(),
        }
    }
}

/// How a Type step delivers its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SendAs {
    /// Whatever the input backend does by default.
    #[default]
    Auto,
    /// Unicode characters: any layout, ordinary windows.
    Chars,
    /// Real key presses: games.
    Keys,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Types text.
pub struct TypeText {
    #[serde(default)]
    /// The text; `{name}` puts in a variable's value.
    pub text: String,
    #[serde(default)]
    /// How the text is delivered.
    pub send_as: SendAs,
    /// Characters per second; 0 is the safe pace.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub speed_cps: f64,
    /// Which keys `send_as: keys` presses for a character.
    #[serde(default, skip_serializing_if = "KeyPositions::is_default")]
    pub key_positions: KeyPositions,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// Which keys `send_as: keys` presses for a character.
pub enum KeyPositions {
    /// Follow the app setting.
    #[default]
    Default,
    /// The keys the current keyboard layout puts the character on.
    Layout,
    /// The keys a US keyboard puts it on.
    Us,
}
impl KeyPositions {
    fn is_default(&self) -> bool {
        *self == KeyPositions::Default
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Waits a fixed time.
pub struct Wait {
    #[serde(default)]
    /// How long, in milliseconds. Real time: the run's speed leaves it be.
    pub ms: f64,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}

/// A region of the screen in logical pixels: x, y, width, height.
pub type Region = [i32; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// An image to find on the screen.
pub struct ImageTarget {
    #[serde(default)]
    /// The image file.
    pub image_path: String,
    #[serde(default = "conf")]
    /// How close a match must be, 0 to 1.
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Look only here, when given.
    pub region: Option<Region>,
    /// How long to keep looking, in seconds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timeout_s: f64,
}
fn conf() -> f64 {
    0.8
}
impl Default for ImageTarget {
    fn default() -> Self {
        ImageTarget {
            image_path: String::new(),
            confidence: 0.8,
            region: None,
            timeout_s: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// Text to find on the screen.
pub struct TextTarget {
    #[serde(default)]
    /// The text; `{name}` puts in a variable's value.
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    /// Whether case must match.
    pub case_sensitive: bool,
    #[serde(default = "half")]
    /// How close a fuzzy match must be, 0 to 1.
    pub min_score: f64,
    #[serde(default = "yes")]
    /// Accept near matches.
    pub fuzzy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Look only here, when given.
    pub region: Option<Region>,
    #[serde(default, skip_serializing_if = "is_zero")]
    /// How long to keep looking, in seconds; 0 is until found or stopped.
    pub timeout_s: f64,
    /// Put the text that was read into this variable.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub store_var: String,
    /// Look only inside the window in front (and then not at `region`), so
    /// the same words on another monitor or window never count.
    #[serde(default, skip_serializing_if = "is_false")]
    pub active_window: bool,
    /// With `active_window`: read only while the window in front's title
    /// names this (see [`title_names`]), so an old page of the same site
    /// in another window never counts, and a click goes only into it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window_title: String,
}
impl Default for TextTarget {
    fn default() -> Self {
        TextTarget {
            text: String::new(),
            case_sensitive: false,
            min_score: 0.5,
            fuzzy: true,
            region: None,
            timeout_s: 0.0,
            store_var: String::new(),
            active_window: false,
            window_title: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A pixel colour to find on the screen.
pub struct PixelTarget {
    #[serde(default)]
    /// Where, in screenshot pixels.
    pub x: i32,
    #[serde(default)]
    /// Where, in screenshot pixels.
    pub y: i32,
    /// "#rrggbb".
    #[serde(default)]
    pub color: String,
    #[serde(default = "tol")]
    /// How far each channel may differ.
    pub tolerance: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    /// How long to keep looking, in seconds; 0 is until found or stopped.
    pub timeout_s: f64,
}
fn tol() -> u32 {
    10
}
impl Default for PixelTarget {
    fn default() -> Self {
        PixelTarget {
            x: 0,
            y: 0,
            color: String::new(),
            tolerance: 10,
            timeout_s: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Which window must be in front. Program and class read the same in every
/// Windows language and theme, unlike titles and button labels.
pub struct WindowTarget {
    #[serde(default)]
    /// The program's file name, such as `notepad.exe`; case is ignored.
    /// Empty: any program.
    pub program: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    /// The window class, such as `#32770` for a dialog box; case is
    /// ignored. Empty: any window of the program.
    pub class: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    /// How long to keep looking, in seconds; 0 looks once.
    pub timeout_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Whether the window must be maximised (`Some(true)`), must not be
    /// (`Some(false)`), or either (`None`).
    pub maximized: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    /// A name the window's title must hold as a whole name (see
    /// [`title_names`]), such as `owner/repo` for a GitHub page. Empty: any
    /// title.
    pub title: String,
    #[serde(default, skip_serializing_if = "is_false")]
    /// Look at every visible window, not only the one in front. Then only
    /// the title counts: program, class and size are not looked at.
    pub anywhere: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    /// With `anywhere` and a title: bring the window it names to the front
    /// (restored when minimised), and answer yes only once it is in front.
    pub bring_front: bool,
}

/// Whether `title` holds `name` as a whole name, case ignored: the
/// characters next to it are not letters, digits, `-`, `_` or `.`. So
/// `owner/repo` is named by "GitHub - owner/repo: ..." and by a browser's
/// "github.com/owner/repo", never by "owner/repo-rs". An empty name names
/// nothing.
pub fn title_names(title: &str, name: &str) -> bool {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return false;
    }
    let hay = title.to_lowercase();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let mut from = 0;
    while let Some(at) = hay.get(from..).and_then(|h| h.find(&name)) {
        let start = from + at;
        let end = start + name.len();
        let before = hay.get(..start).and_then(|h| h.chars().next_back());
        let after = hay.get(end..).and_then(|h| h.chars().next());
        if !before.is_some_and(part) && !after.is_some_and(part) {
            return true;
        }
        from = start
            + hay
                .get(start..)
                .and_then(|h| h.chars().next())
                .map_or(1, char::len_utf8);
    }
    false
}

impl WindowTarget {
    /// Whether a window that is `maximized` (`None`: unknown) answers the
    /// size this target asks for. Unknown never answers a size.
    pub fn size_matches(&self, maximized: Option<bool>) -> bool {
        match self.maximized {
            None => true,
            Some(want) => maximized == Some(want),
        }
    }

    /// Whether a window titled `title` (`None`: unreadable) answers the
    /// title this target asks for. No title asked: any window does.
    pub fn title_matches(&self, title: Option<&str>) -> bool {
        self.title.trim().is_empty() || title.is_some_and(|t| title_names(t, &self.title))
    }

    /// Whether a window of `program` and `class` answers this target.
    pub fn matches(&self, program: &str, class: &str) -> bool {
        let same = |want: &str, got: &str| {
            let want = want.trim();
            want.is_empty() || want.eq_ignore_ascii_case(got.trim())
        };
        same(&self.program, program) && same(&self.class, class)
    }
}

/// What a Detect node does once it has found its target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThenClick {
    #[serde(default, skip_serializing_if = "is_false")]
    /// Click what was found.
    pub click: bool,
    #[serde(default)]
    /// Which button.
    pub button: Button,
    #[serde(default = "one")]
    /// How many clicks.
    pub clicks: u32,
    /// Click this far from the centre of what was found.
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub offset_x: i32,
    #[serde(default, skip_serializing_if = "is_zero_i")]
    /// Click this far below the centre of what was found.
    pub offset_y: i32,
}
fn is_zero_i(v: &i32) -> bool {
    *v == 0
}
impl Default for ThenClick {
    fn default() -> Self {
        ThenClick {
            click: false,
            button: Button::Left,
            clicks: 1,
            offset_x: 0,
            offset_y: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Waits for an image on the screen.
pub struct DetectImage {
    #[serde(flatten)]
    /// What to look for.
    pub target: ImageTarget,
    #[serde(flatten)]
    /// What to do once found.
    pub then: ThenClick,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Waits for text on the screen.
pub struct DetectText {
    #[serde(flatten)]
    /// What to look for.
    pub target: TextTarget,
    #[serde(flatten)]
    /// What to do once found.
    pub then: ThenClick,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Waits for a pixel colour on the screen.
pub struct DetectPixel {
    #[serde(flatten)]
    /// What to look for.
    pub target: PixelTarget,
    #[serde(flatten)]
    /// What to do once found.
    pub then: ThenClick,
    #[serde(flatten)]
    /// Settings every acting step shares.
    pub common: Common,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// A yes-or-no question an If or a Loop asks.
pub struct Condition {
    #[serde(default, skip_serializing_if = "is_false")]
    /// Turn the answer around, after it is found.
    pub negate: bool,
    #[serde(flatten)]
    /// The question.
    pub test: Test,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
/// What a condition checks.
pub enum Test {
    #[default]
    /// Always yes.
    Always,
    /// Always no.
    Never,
    /// Compares a variable with a value.
    Var {
        #[serde(default)]
        /// The variable.
        name: String,
        #[serde(default)]
        /// How to compare.
        op: CmpOp,
        #[serde(default)]
        /// What to compare with; may hold `{name}` tokens.
        value: String,
    },
    /// Whether an image is on the screen.
    Image(ImageTarget),
    /// Whether text is on the screen.
    Text(TextTarget),
    /// Whether a pixel has a colour. Looks once: its time-out is not used.
    Pixel(PixelTarget),
    /// Whether a given program's window is in front.
    Window(WindowTarget),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Branches on a condition.
pub struct If {
    #[serde(default)]
    /// The question.
    pub condition: Condition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
/// How a Loop decides to run its body again.
pub enum LoopMode {
    #[default]
    /// A fixed number of times.
    RepeatN,
    /// Until `max_iters` or Stop.
    Forever,
    /// While the condition holds.
    While,
    /// Until the condition holds.
    Until,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// Repeats its body: the body's last node wires back to the Loop.
pub struct Loop {
    #[serde(default)]
    /// How it decides.
    pub mode: LoopMode,
    #[serde(default = "one_i")]
    /// How many times, for `RepeatN`; 0 or less runs the body never.
    pub count: i64,
    #[serde(default = "max_iters")]
    /// A hard cap on passes, whatever the mode.
    pub max_iters: u64,
    #[serde(default)]
    /// The question, for `While` and `Until`.
    pub condition: Condition,
}
fn one_i() -> i64 {
    1
}
fn max_iters() -> u64 {
    100_000
}
impl Default for Loop {
    fn default() -> Self {
        Loop {
            mode: LoopMode::RepeatN,
            count: 1,
            max_iters: 100_000,
            condition: Condition::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Sets or changes a variable.
pub struct SetVar {
    #[serde(default)]
    /// The variable; an empty name does nothing.
    pub var: String,
    #[serde(default)]
    /// What to do to it.
    pub op: SetOp,
    #[serde(default)]
    /// The value or operand; may hold `{name}` tokens.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// Jumps to the node with a name.
pub struct Goto {
    /// The name of the node to jump to.
    #[serde(default)]
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A titled box drawn behind the graph.
pub struct Frame {
    #[serde(default)]
    /// The first line is the title, the rest the body.
    pub text: String,
    /// Width on the canvas.
    pub w: f64,
    /// Height on the canvas.
    pub h: f64,
}
impl Default for Frame {
    fn default() -> Self {
        Frame {
            text: String::new(),
            w: FRAME_DEFAULT.0,
            h: FRAME_DEFAULT.1,
        }
    }
}
impl Frame {
    /// First line of the text.
    pub fn title(&self) -> &str {
        self.text.lines().next().unwrap_or("").trim()
    }
    /// Everything after the first line.
    pub fn body(&self) -> &str {
        match self.text.split_once('\n') {
            Some((_, rest)) => rest.trim(),
            None => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
/// A wired note: passes the run straight on.
pub struct Note {
    #[serde(default)]
    /// The note's text.
    pub text: String,
}

/// The palette family a not-yet-configured node was dropped as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Unset {
    #[serde(default)]
    /// The palette family it was dropped as.
    pub family: String,
}

/// The palette family a node belongs to; decides its header colour and title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Start.
    Start,
    /// End.
    End,
    /// Mouse steps.
    Click,
    /// Keyboard steps.
    Type,
    /// Wait.
    Wait,
    /// Detect steps.
    Detect,
    /// If.
    If,
    /// Loop.
    Loop,
    /// Go to.
    Goto,
    /// Set variable.
    SetVar,
    /// Label.
    Label,
    /// Note.
    Note,
    /// Reroute.
    Reroute,
    /// Frame.
    Frame,
}

impl Kind {
    /// The palette family the node belongs to.
    pub fn family(&self) -> Family {
        match self {
            Kind::Start => Family::Start,
            Kind::End => Family::End,
            Kind::Click(_)
            | Kind::AutoClick(_)
            | Kind::Move(_)
            | Kind::Drag(_)
            | Kind::Scroll(_) => Family::Click,
            Kind::Key(_) | Kind::Type(_) => Family::Type,
            Kind::Wait(_) => Family::Wait,
            Kind::DetectImage(_) | Kind::DetectText(_) | Kind::DetectPixel(_) => Family::Detect,
            Kind::If(_) => Family::If,
            Kind::Loop(_) => Family::Loop,
            Kind::Goto(_) => Family::Goto,
            Kind::SetVar(_) => Family::SetVar,
            Kind::Label => Family::Label,
            Kind::Note(_) => Family::Note,
            Kind::Reroute => Family::Reroute,
            Kind::Frame(_) => Family::Frame,
            Kind::Unset(u) => match u.family.as_str() {
                "type" | "key" | "text" | "combo" => Family::Type,
                "wait" => Family::Wait,
                "detect" | "wait_image" | "wait_text" | "wait_pixel" => Family::Detect,
                _ => Family::Click,
            },
        }
    }

    /// The output ports this node offers, top to bottom.
    pub fn ports(&self) -> &'static [Port] {
        match self {
            Kind::End | Kind::Goto(_) | Kind::Frame(_) => &[],
            Kind::If(_) => &[Port::True, Port::False],
            Kind::Loop(_) => &[Port::Body, Port::Done],
            Kind::DetectImage(_) | Kind::DetectText(_) | Kind::DetectPixel(_) => {
                &[Port::Out, Port::Error]
            }
            Kind::Unset(_) if self.family() == Family::Detect => &[Port::Out, Port::Error],
            _ => &[Port::Out],
        }
    }

    /// Whether a wire can enter the node.
    pub fn has_input(&self) -> bool {
        !matches!(self, Kind::Start | Kind::Frame(_))
    }

    /// A step that acts on the mouse, keyboard or screen.
    pub fn is_action(&self) -> bool {
        self.common().is_some() || matches!(self, Kind::Unset(_))
    }

    /// Does something at run time; Start, End, Label and the drawing kinds do not.
    pub fn is_work(&self) -> bool {
        self.is_action()
            || matches!(
                self,
                Kind::If(_) | Kind::Loop(_) | Kind::SetVar(_) | Kind::Goto(_)
            )
    }

    /// Whether the node's "Delay before" fires.
    pub fn delay_applies(&self) -> bool {
        !matches!(
            self,
            Kind::Start | Kind::Click(_) | Kind::AutoClick(_) | Kind::Move(_)
        )
    }

    /// The settings every acting step shares, for the kinds that act.
    pub fn common(&self) -> Option<&Common> {
        Some(match self {
            Kind::Click(k) => &k.common,
            Kind::AutoClick(k) => &k.common,
            Kind::Move(k) => &k.common,
            Kind::Drag(k) => &k.common,
            Kind::Scroll(k) => &k.common,
            Kind::Key(k) => &k.common,
            Kind::Type(k) => &k.common,
            Kind::Wait(k) => &k.common,
            Kind::DetectImage(k) => &k.common,
            Kind::DetectText(k) => &k.common,
            Kind::DetectPixel(k) => &k.common,
            _ => return None,
        })
    }

    /// The shared settings, to change them.
    pub fn common_mut(&mut self) -> Option<&mut Common> {
        Some(match self {
            Kind::Click(k) => &mut k.common,
            Kind::AutoClick(k) => &mut k.common,
            Kind::Move(k) => &mut k.common,
            Kind::Drag(k) => &mut k.common,
            Kind::Scroll(k) => &mut k.common,
            Kind::Key(k) => &mut k.common,
            Kind::Type(k) => &mut k.common,
            Kind::Wait(k) => &mut k.common,
            Kind::DetectImage(k) => &mut k.common,
            Kind::DetectText(k) => &mut k.common,
            Kind::DetectPixel(k) => &mut k.common,
            _ => return None,
        })
    }
}

impl Node {
    /// A node with default extras (no name, tint, delay or error plan).
    pub fn new(id: impl Into<String>, kind: Kind, x: f64, y: f64) -> Node {
        Node {
            id: id.into(),
            pos: [x, y],
            name: String::new(),
            color: None,
            delay_ms: 0.0,
            on_error: None,
            kind,
        }
    }
}

impl Script {
    /// An empty script: a Start node and nothing else.
    pub fn blank() -> Script {
        let mut s = Script::default();
        let mut start = Node::new("n1", Kind::Start, 0.0, 0.0);
        start.name = START_NAME.to_string();
        s.nodes.push(start);
        s
    }

    /// The node with this id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// The node with this id, to change it.
    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// A node id nothing else uses.
    pub fn new_id(&self) -> String {
        let mut max = 0u64;
        for n in &self.nodes {
            let digits: String = n.id.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<u64>() {
                max = max.max(v);
            }
        }
        loop {
            max += 1;
            let id = format!("n{max}");
            if self.node(&id).is_none() {
                return id;
            }
        }
    }

    /// Add a node with a fresh id and return the id.
    pub fn add(&mut self, kind: Kind, x: f64, y: f64) -> String {
        let id = self.new_id();
        self.nodes.push(Node::new(id.clone(), kind, x, y));
        id
    }

    /// Remove a node and every wire touching it.
    pub fn remove_node(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        self.wires.retain(|w| w.from != id && w.to != id);
    }

    /// Wire `from`'s `port` to `to`. A port has one wire: this replaces it.
    pub fn connect(&mut self, from: &str, port: Port, to: &str) {
        self.wires.retain(|w| !(w.from == from && w.port == port));
        self.wires.push(Wire {
            from: from.to_string(),
            port,
            to: to.to_string(),
        });
    }

    /// Where `from`'s `port` leads, if it is wired.
    pub fn target(&self, from: &str, port: Port) -> Option<&str> {
        self.wires
            .iter()
            .find(|w| w.from == from && w.port == port)
            .map(|w| w.to.as_str())
    }

    /// Where a run begins: the Start node, else a node nothing points at,
    /// else the first node.
    pub fn start(&self) -> Option<&Node> {
        if let Some(n) = self.nodes.iter().find(|n| matches!(n.kind, Kind::Start)) {
            return Some(n);
        }
        self.nodes
            .iter()
            .find(|n| !matches!(n.kind, Kind::Frame(_)) && !self.wires.iter().any(|w| w.to == n.id))
            .or(self.nodes.first())
    }

    /// The first node carrying this name.
    pub fn find_by_name(&self, name: &str) -> Option<&Node> {
        if name.is_empty() {
            return None;
        }
        self.nodes.iter().find(|n| n.name == name)
    }

    /// True when at least one node does something.
    pub fn has_work(&self) -> bool {
        self.nodes.iter().any(|n| n.kind.is_work())
    }

    /// Drop wires whose ends are gone or that leave a port their node does not
    /// offer, keep one wire per port (the first), and give Start its default
    /// name.
    pub fn tidy(&mut self) {
        let ports: std::collections::HashMap<&str, &'static [Port]> = self
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n.kind.ports()))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let wires = std::mem::take(&mut self.wires);
        let kept: Vec<Wire> = wires
            .into_iter()
            .filter(|w| {
                ports
                    .get(w.from.as_str())
                    .is_some_and(|p| p.contains(&w.port))
                    && ports.contains_key(w.to.as_str())
                    && seen.insert((w.from.clone(), w.port))
            })
            .collect();
        self.wires = kept;
        // Only the first Start counts: it is the one a run begins at.
        if !self.nodes.iter().any(|n| n.name == START_NAME)
            && let Some(s) = self
                .nodes
                .iter_mut()
                .find(|n| matches!(n.kind, Kind::Start))
            && s.name.is_empty()
        {
            s.name = START_NAME.to_string();
        }
    }

    /// The first node whose name is `name`, by index.
    pub fn index_by_name(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            return None;
        }
        self.nodes.iter().position(|n| n.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_survives_a_round_trip() {
        let mut s = Script::blank();
        let c = s.add(
            Kind::Click(Click {
                x: 5,
                y: 6,
                ..Default::default()
            }),
            260.0,
            0.0,
        );
        let d = s.add(
            Kind::DetectText(DetectText {
                target: TextTarget {
                    text: "Victory".into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            520.0,
            0.0,
        );
        let l = s.add(
            Kind::Loop(Loop {
                count: 3,
                ..Default::default()
            }),
            780.0,
            0.0,
        );
        let i = s.add(
            Kind::If(If {
                condition: Condition {
                    negate: true,
                    test: Test::Var {
                        name: "n".into(),
                        op: CmpOp::Ge,
                        value: "2".into(),
                    },
                },
            }),
            900.0,
            0.0,
        );
        s.add(
            Kind::AutoClick(AutoClick {
                click_limit: 9,
                ..Default::default()
            }),
            0.0,
            104.0,
        );
        s.add(
            Kind::Type(TypeText {
                text: "hi".into(),
                send_as: SendAs::Keys,
                ..Default::default()
            }),
            0.0,
            208.0,
        );
        s.add(
            Kind::DetectImage(DetectImage {
                then: ThenClick {
                    click: true,
                    clicks: 2,
                    ..Default::default()
                },
                ..Default::default()
            }),
            0.0,
            312.0,
        );
        s.connect("n1", Port::Out, &c);
        s.connect(&c, Port::Out, &d);
        s.connect(&d, Port::Error, &l);
        s.connect(&l, Port::Done, &i);
        s.variables.insert("n".into(), crate::value::Value::Int(2));
        let text = serde_json::to_string_pretty(&s).unwrap();
        let back: Script = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert!(text.contains("\"kind\": \"detect_text\""));
        assert!(text.contains("\"format\": \"macronaut-script\""));
    }

    #[test]
    fn a_pixel_nodes_colour_and_its_header_tint_are_kept_apart() {
        let mut n = Node::new(
            "n1",
            Kind::DetectPixel(DetectPixel {
                target: PixelTarget {
                    color: "#010203".into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        n.color = Some("#ff0000".into());
        let text = serde_json::to_string(&n).unwrap_or_default();
        let back: Option<Node> = serde_json::from_str(&text).ok();
        assert_eq!(back, Some(n));
    }

    #[test]
    fn a_port_holds_one_wire() {
        let mut s = Script::blank();
        let a = s.add(Kind::End, 0.0, 0.0);
        let b = s.add(Kind::End, 0.0, 0.0);
        s.connect("n1", Port::Out, &a);
        s.connect("n1", Port::Out, &b);
        assert_eq!(s.wires.len(), 1);
        assert_eq!(s.target("n1", Port::Out), Some(b.as_str()));
    }

    #[test]
    fn only_detect_nodes_offer_an_error_port() {
        assert_eq!(Kind::Click(Click::default()).ports(), &[Port::Out]);
        assert_eq!(
            Kind::DetectPixel(DetectPixel::default()).ports(),
            &[Port::Out, Port::Error]
        );
        assert_eq!(Kind::If(If::default()).ports(), &[Port::True, Port::False]);
        assert!(Kind::Goto(Goto::default()).ports().is_empty());
    }

    #[test]
    fn tidy_prunes_orphan_wires_and_names_start() {
        let mut s = Script::blank();
        s.nodes[0].name.clear();
        s.wires.push(Wire {
            from: "n1".into(),
            port: Port::Out,
            to: "gone".into(),
        });
        s.tidy();
        assert!(s.wires.is_empty());
        assert_eq!(s.nodes[0].name, "start");
    }

    #[test]
    fn tidy_drops_a_wire_off_a_port_the_node_lacks_and_keeps_the_first_per_port() {
        // T9 / T57: an error wire on a Click came from an older version.
        let mut s = Script::blank();
        let c = s.add(Kind::Click(Click::default()), 0.0, 0.0);
        let a = s.add(Kind::End, 0.0, 0.0);
        let b = s.add(Kind::End, 0.0, 0.0);
        s.wires.push(Wire {
            from: c.clone(),
            port: Port::Error,
            to: a.clone(),
        });
        s.wires.push(Wire {
            from: c.clone(),
            port: Port::Out,
            to: a.clone(),
        });
        s.wires.push(Wire {
            from: c.clone(),
            port: Port::Out,
            to: b.clone(),
        });
        s.tidy();
        assert_eq!(
            s.wires,
            vec![Wire {
                from: c,
                port: Port::Out,
                to: a
            }]
        );
    }

    #[test]
    fn only_the_first_start_is_named() {
        let mut s = Script::default();
        let mut a = Node::new("n1", Kind::Start, 0.0, 0.0);
        a.name = "begin".into();
        s.nodes.push(a);
        s.nodes.push(Node::new("n2", Kind::Start, 0.0, 0.0));
        s.tidy();
        assert_eq!(s.nodes[1].name, "");
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn a_title_names_a_page_only_as_a_whole_name() {
        let want = "gtjevptje/Macronaut";
        for yes in [
            "GitHub - gtjevptje/Macronaut: Free auto clicker - Google Chrome",
            "GitHub - gtjevptje/Macronaut - Personal - Microsoft Edge",
            "github.com/gtjevptje/macronaut — Mozilla Firefox",
            "gtjevptje/Macronaut",
        ] {
            assert!(title_names(yes, want), "{yes}");
        }
        for no in [
            "GitHub - gtjevptje/Macronaut-fork: private - Google Chrome",
            "GitHub - gtjevptje/Macronaut.old",
            "GitHub - xgtjevptje/Macronaut",
            "Macronaut · Star Macronaut",
            "",
        ] {
            assert!(!title_names(no, want), "{no}");
        }
        assert!(!title_names("anything", ""), "an empty name names nothing");
    }

    #[test]
    fn a_window_target_asks_for_a_title_only_when_given_one() {
        let any = WindowTarget::default();
        assert!(any.title_matches(Some("Notepad")));
        assert!(any.title_matches(None));
        let page = WindowTarget {
            title: "gtjevptje/Macronaut".into(),
            ..WindowTarget::default()
        };
        assert!(page.title_matches(Some("GitHub - gtjevptje/Macronaut: x")));
        assert!(!page.title_matches(Some("GitHub - gtjevptje/Macronaut-fork")));
        assert!(!page.title_matches(None), "no title never answers a title");
    }

    #[test]
    fn the_new_fields_stay_out_of_files_that_do_not_use_them() {
        let j = serde_json::to_string(&WindowTarget::default()).unwrap();
        assert!(!j.contains("title") && !j.contains("anywhere"), "{j}");
        let j = serde_json::to_string(&TextTarget::default()).unwrap();
        assert!(!j.contains("window_title"), "{j}");
    }
}
