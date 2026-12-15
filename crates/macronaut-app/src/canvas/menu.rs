// SPDX-License-Identifier: GPL-3.0-or-later
//! The right-click menus of a wire, a comment box, a bend, a node and the
//! empty canvas, with 2.3.7's entries and shortcuts. [`Canvas::menu_items`]
//! says what a menu holds and [`Canvas::apply`] does an entry, so both can
//! be tested without drawing a menu.

use super::geo::Geo;
use super::{Canvas, MenuTarget, Request, edit};
use crate::theme::Design;
use crate::ui::palette;
use egui::{Pos2, Rect, vec2};
use macronaut_core::script::{Kind, Port, Script};
use std::collections::BTreeSet;

/// What a menu entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Put a bend in a wire at a point.
    AddReroute(String, Port, Pos2),
    /// Delete a wire.
    DeleteWire(String, Port),
    /// Open a node's editor (a comment box's text).
    Edit(String),
    /// Ask for a node's name.
    Name(String),
    /// Tint the selection; `None` is the type's own colour.
    Tint(Option<String>),
    /// Duplicate the selection.
    Duplicate,
    /// Copy the selection.
    Copy,
    /// Paste what was copied.
    Paste,
    /// Ask for a node's Delay before.
    Delay(String),
    /// Open a step's error handling.
    ErrorHandling(String),
    /// Delete one node (only that node, whatever else is selected).
    DeleteNode(String),
    /// Add the palette's node number `.0` at a point.
    AddNode(usize, Pos2),
    /// Add the palette's node number `.0` at a point, wired from a node's
    /// port (a wire dropped on empty canvas).
    AddWired(usize, String, Port, Pos2),
    /// A comment box round the selected steps.
    CommentAround,
    /// A new comment box at a point, asking for its text.
    CommentBox(Pos2),
    /// Fit the whole script in view.
    Fit,
}

/// One line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// An entry: label, shortcut text, action.
    Entry(String, &'static str, Action),
    /// The tint submenu, with this label.
    Colour(String),
    /// The Add node submenu, adding at this point.
    AddNode(Pos2),
    /// A step of the add-step menu: palette index and what picking it does.
    Step(usize, Action),
    /// A divider.
    Separator,
}

fn entry(label: impl Into<String>, shortcut: &'static str, action: Action) -> Item {
    Item::Entry(label.into(), shortcut, action)
}

/// The palette buttons that add a step (every one but Comment), in order.
fn steps() -> impl Iterator<Item = usize> {
    (0..palette::ITEMS.len()).filter(|i| !matches!(palette::kind_for(*i), Kind::Frame(_)))
}

/// The entries of an add-step menu: each label with its letter
/// underlined and its Ctrl+Shift shortcut on the right. Typing a letter
/// (no Ctrl) while the menu shows picks that step.
fn step_entries(ui: &mut egui::Ui, steps: &[(usize, Action)], chosen: &mut Option<Action>) {
    for (i, action) in steps {
        let item = &palette::ITEMS[*i];
        let mut b = egui::Button::new(underlined(ui, item.label, item.letter));
        if let Some(s) = palette::shortcut_text(*i) {
            b = b.shortcut_text(s);
        }
        if ui.add(b).clicked() {
            *chosen = Some(action.clone());
            ui.close();
        }
    }
    if chosen.is_some() {
        return;
    }
    let typed = ui.input_mut(|input| {
        steps
            .iter()
            .find(|(i, _)| {
                palette::ITEMS[*i]
                    .letter
                    .and_then(|l| egui::Key::from_name(&l.to_string()))
                    .is_some_and(|k| input.consume_key(egui::Modifiers::NONE, k))
            })
            .map(|(_, a)| a.clone())
    });
    if let Some(action) = typed {
        *chosen = Some(action);
        ui.close();
    }
}

/// `label` with the first `letter` (any case) underlined.
fn underlined(ui: &egui::Ui, label: &str, letter: Option<char>) -> egui::WidgetText {
    let Some(at) = letter.and_then(|l| label.find(|c: char| c.eq_ignore_ascii_case(&l))) else {
        return label.into();
    };
    let end = at + label[at..].chars().next().map_or(0, char::len_utf8);
    let plain = egui::TextFormat {
        font_id: egui::TextStyle::Button.resolve(ui.style()),
        color: egui::Color32::PLACEHOLDER,
        ..Default::default()
    };
    let under = egui::TextFormat {
        underline: egui::Stroke::new(1.0, egui::Color32::PLACEHOLDER),
        ..plain.clone()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(&label[..at], 0.0, plain.clone());
    job.append(&label[at..end], 0.0, under);
    job.append(&label[end..], 0.0, plain);
    job.into()
}

impl Canvas {
    /// The lines of the menu for `target`. A node menu acts on the
    /// selection when the node is part of it, and on the node alone when
    /// it is not, so this may change the selection.
    pub(super) fn menu_items(&mut self, target: &MenuTarget, script: &Script) -> Vec<Item> {
        match target {
            MenuTarget::Wire(from, port, at) => vec![
                entry(
                    "Add reroute point",
                    "double-click",
                    Action::AddReroute(from.clone(), *port, *at),
                ),
                entry(
                    "Delete connection",
                    "",
                    Action::DeleteWire(from.clone(), *port),
                ),
            ],
            MenuTarget::Frame(id) => {
                self.menu_selection(id);
                vec![
                    entry(
                        "Edit text\u{2026}",
                        "double-click",
                        Action::Edit(id.clone()),
                    ),
                    Item::Colour("Colour".into()),
                    Item::Separator,
                    entry("Duplicate", "Ctrl+D", Action::Duplicate),
                    entry("Copy", "Ctrl+C", Action::Copy),
                    Item::Separator,
                    entry(
                        "Delete comment (keeps what's inside)",
                        "",
                        Action::DeleteNode(id.clone()),
                    ),
                ]
            }
            MenuTarget::Node(id) => {
                let Some(kind) = script.node(id).map(|n| n.kind.clone()) else {
                    return Vec::new();
                };
                let count = self.menu_selection(id);
                let suffix = if count > 1 {
                    format!(" ({count} nodes)")
                } else {
                    String::new()
                };
                if matches!(kind, Kind::Reroute) {
                    return vec![
                        entry(
                            "Remove bend (rejoin the wire)",
                            "double-click",
                            Action::DeleteNode(id.clone()),
                        ),
                        Item::Colour(format!("Colour{suffix}")),
                    ];
                }
                let mut items = Vec::new();
                if !matches!(kind, Kind::Start | Kind::End) {
                    items.push(entry(
                        "Edit\u{2026}",
                        "double-click",
                        Action::Edit(id.clone()),
                    ));
                }
                items.push(entry("Name\u{2026}", "", Action::Name(id.clone())));
                items.push(Item::Colour(format!("Colour{suffix}")));
                items.push(Item::Separator);
                items.push(entry(
                    format!("Duplicate{suffix}"),
                    "Ctrl+D",
                    Action::Duplicate,
                ));
                items.push(entry(format!("Copy{suffix}"), "Ctrl+C", Action::Copy));
                if self.clipboard.is_some() {
                    items.push(entry("Paste", "Ctrl+V", Action::Paste));
                }
                items.push(Item::Separator);
                if kind.delay_applies() {
                    items.push(entry("Delay before\u{2026}", "", Action::Delay(id.clone())));
                }
                if kind.is_action() {
                    items.push(entry(
                        "Error handling\u{2026}",
                        "",
                        Action::ErrorHandling(id.clone()),
                    ));
                }
                if !matches!(kind, Kind::Start) {
                    items.push(entry("Delete node", "", Action::DeleteNode(id.clone())));
                }
                items
            }
            MenuTarget::Wired(from, port, at) => steps()
                .map(|i| Item::Step(i, Action::AddWired(i, from.clone(), *port, *at)))
                .collect(),
            MenuTarget::Canvas(at) => {
                let mut items = vec![Item::AddNode(*at), Item::Separator];
                if self.has_steps_selected(script) {
                    items.push(entry(
                        "Comment around selection",
                        "C",
                        Action::CommentAround,
                    ));
                }
                items.push(entry("Comment box", "", Action::CommentBox(*at)));
                if self.clipboard.is_some() {
                    items.push(entry("Paste", "Ctrl+V", Action::Paste));
                }
                items.push(entry("Fit to view", "", Action::Fit));
                items
            }
        }
    }

    /// Does what a menu entry says.
    pub(super) fn apply(&mut self, action: Action, script: &mut Script, d: &Design) {
        let geo = Geo { d };
        match action {
            Action::AddReroute(from, port, at) => {
                if let Some(id) = edit::insert_reroute(script, &from, port, at, &geo) {
                    self.selected = BTreeSet::from([id]);
                    self.selected_wires.clear();
                }
            }
            Action::DeleteWire(from, port) => {
                script.wires.retain(|w| !(w.from == from && w.port == port));
                self.selected_wires
                    .retain(|(f, p)| !(*f == from && *p == port));
            }
            Action::Edit(id) => self.requests.push(Request::Edit { id, fresh: false }),
            Action::Name(id) => self.requests.push(Request::Name(id)),
            Action::Delay(id) => self.requests.push(Request::Delay(id)),
            Action::ErrorHandling(id) => self.requests.push(Request::ErrorHandling(id)),
            Action::Tint(hex) => edit::set_tint(script, &self.selected, hex.as_deref()),
            Action::Duplicate => self.duplicate(script, &geo),
            Action::Copy => {
                // The menu has no context to reach the system clipboard
                // from; the block is kept in this window.
                self.clipboard = edit::copy(script, &self.selected).or(self.clipboard.take());
            }
            Action::Paste => self.paste(script, &geo),
            Action::DeleteNode(id) => {
                edit::delete(script, &BTreeSet::from([id.clone()]), &[]);
                self.selected.remove(&id);
            }
            Action::AddNode(index, at) => {
                self.place(script, palette::kind_for(index), at, d);
            }
            Action::AddWired(index, from, port, at) => {
                let id = edit::add_after(script, palette::kind_for(index), None, Some(at), &geo);
                edit::toggle_wire(script, &from, port, &id);
                self.last_added = Some(id.clone());
                self.select_only(&id);
            }
            Action::CommentAround => self.comment_around_selection(script, &geo),
            Action::CommentBox(at) => {
                self.add(
                    script,
                    Kind::Frame(macronaut_core::script::Frame::default()),
                    Some(at),
                    d,
                );
            }
            Action::Fit => self.fit_pending = true,
        }
    }

    /// Shows the menu of the last right-click, if one is open, and does
    /// what is chosen in it.
    pub(super) fn context_menu(
        &mut self,
        resp: &egui::Response,
        view: Rect,
        script: &mut Script,
        geo: &Geo,
    ) {
        self.menu_shown = false;
        let mut open_now = resp.secondary_clicked() || std::mem::take(&mut self.open_menu_now);
        if let Some(id) = self.menu_of.take()
            && let Some(n) = script.node(&id)
        {
            self.menu = Some(MenuTarget::Node(id));
            self.menu_at = self.to_screen(view, geo.rect(n).center());
            open_now = true;
        }
        if let Some(id) = self.add_menu_after.take()
            && let Some(n) = script.node(&id)
        {
            let r = geo.rect(n);
            let at = Pos2::new(r.max.x + 0.5 * r.width(), r.center().y);
            self.menu = Some(MenuTarget::Wired(id, Port::Out, at));
            self.menu_at = self.to_screen(view, at);
            open_now = true;
        }
        if self.suppress_menu {
            return;
        }
        let Some(target) = self.menu.clone() else {
            return;
        };
        let set = if open_now {
            Some(egui::SetOpenCommand::Bool(true))
        } else if resp.clicked() {
            Some(egui::SetOpenCommand::Bool(false))
        } else {
            None
        };
        let d = geo.d;
        let items = self.menu_items(&target, script);
        let mut chosen: Option<Action> = None;
        let mut copy_text: Option<String> = None;
        let shown = egui::Popup::menu(resp)
            .open_memory(set)
            .at_position(self.menu_at)
            .show(|ui| {
                ui.set_min_width(d.s("router_menu_w"));
                for item in &items {
                    match item {
                        Item::Separator => {
                            ui.separator();
                        }
                        Item::Entry(label, shortcut, action) => {
                            let mut b = egui::Button::new(label.as_str());
                            if !shortcut.is_empty() {
                                b = b.shortcut_text(*shortcut);
                            }
                            if ui.add(b).clicked() {
                                if *action == Action::Copy {
                                    copy_text =
                                        edit::copy(script, &self.selected).map(|c| c.to_text());
                                }
                                chosen = Some(action.clone());
                                ui.close();
                            }
                        }
                        Item::Colour(label) => {
                            ui.menu_button(label.as_str(), |ui| {
                                if ui.button("Default (by type)").clicked() {
                                    chosen = Some(Action::Tint(None));
                                    ui.close();
                                }
                                ui.separator();
                                for (name, color) in &d.tints {
                                    let r = ui.button(format!("      {name}"));
                                    let c = r.rect.left_center() + vec2(14.0, 0.0);
                                    ui.painter().circle_filled(c, 5.0, *color);
                                    if r.clicked() {
                                        let hex = format!(
                                            "#{:02x}{:02x}{:02x}",
                                            color.r(),
                                            color.g(),
                                            color.b()
                                        );
                                        chosen = Some(Action::Tint(Some(hex)));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        Item::Step(..) => {}
                        Item::AddNode(at) => {
                            ui.menu_button("Add node", |ui| {
                                let list: Vec<(usize, Action)> =
                                    steps().map(|i| (i, Action::AddNode(i, *at))).collect();
                                step_entries(ui, &list, &mut chosen);
                            });
                        }
                    }
                }
                let list: Vec<(usize, Action)> = items
                    .iter()
                    .filter_map(|i| match i {
                        Item::Step(index, action) => Some((*index, action.clone())),
                        _ => None,
                    })
                    .collect();
                if !list.is_empty() {
                    step_entries(ui, &list, &mut chosen);
                }
            });
        self.menu_shown = shown.is_some() && chosen.is_none();
        if let Some(text) = copy_text {
            resp.ctx.copy_text(text);
        }
        if let Some(action) = chosen {
            self.apply(action, script, d);
        }
    }
}
