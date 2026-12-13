// SPDX-License-Identifier: GPL-3.0-or-later
//! The look, read from `theme.toml`: numbers measured from Macronaut
//! 2.3.7, every one with a pointer to the line it came from. Nothing about
//! colour or geometry is decided in code.

use egui::Color32;
use std::collections::HashMap;

const DESIGN: &str = include_str!("../theme.toml");

pub fn hex(s: &str) -> Color32 {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0xff00ff);
    if s.len() == 8 {
        Color32::from_rgba_unmultiplied((v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8)
    } else {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
}

/// Qt's `QColor.darker(factor)`: value divided by factor/100.
pub fn darker(c: Color32, factor: f32) -> Color32 {
    let k = 100.0 / factor;
    Color32::from_rgb(
        (c.r() as f32 * k) as u8,
        (c.g() as f32 * k) as u8,
        (c.b() as f32 * k) as u8,
    )
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[derive(Clone)]
pub struct Theme {
    pub key: String,
    pub label: String,
    pub light: bool,
    c: HashMap<String, Color32>,
}

impl Theme {
    /// A colour of this theme by its key in the design file.
    pub fn c(&self, key: &str) -> Color32 {
        *self.c.get(key).unwrap_or(&Color32::from_rgb(255, 0, 255))
    }
}

pub struct Design {
    pub themes: Vec<Theme>,
    pub default_theme: String,
    fixed: HashMap<String, Color32>,
    family: HashMap<String, Color32>,
    canvas: HashMap<String, f32>,
    pub tints: Vec<(String, Color32)>,
    pub port_labels: HashMap<String, String>,
    shell: HashMap<String, f32>,
    /// The speed presets of the bottom bar, slowest first.
    pub speed_chips: Vec<f32>,
    /// How far past the end nodes a wire router tries its lanes, nearest
    /// first (`[canvas] route_lane_extras`).
    pub route_lane_extras: Vec<f32>,
}

/// Why the embedded design file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum DesignError {
    /// The file is not valid TOML.
    #[error("theme.toml does not parse: {0}")]
    Parse(#[from] toml::de::Error),
    /// The file defines no theme at all.
    #[error("theme.toml defines no themes")]
    NoThemes,
    /// A number the canvas draws with is missing from `[canvas]`.
    #[error("theme.toml [canvas] has no number '{0}'")]
    MissingNumber(&'static str),
    /// A number the shell draws with is missing from `[shell]`.
    #[error("theme.toml [shell] has no number '{0}'")]
    MissingShellNumber(&'static str),
}

/// Every `[canvas]` number the app reads. `Design::load` refuses a design
/// file that lacks one, so `Design::n` never has to.
pub const CANVAS_NUMBERS: &[&str] = &[
    "grid",
    "grid_min_dot_px",
    "grid_max_step_mult",
    "grid_dot_width_at_step",
    "well_shade_px",
    "well_radius",
    "node_w",
    "header_h",
    "node_h",
    "node_h_per_port",
    "terminal_h",
    "reroute_d",
    "node_radius",
    "node_border_w",
    "node_border_w_selected",
    "terminal_border_darker",
    "reroute_fill_darker",
    "title_x",
    "title_pad_total",
    "port_label_rect_x",
    "port_label_rect_w",
    "badge_rect_y_from_bottom",
    "lod_text",
    "port_r",
    "port_ring_w",
    "edge_w",
    "edge_w_selected",
    "edge_hit_width",
    "bezier_min_dx",
    "bezier_dx_frac",
    "route_stub",
    "route_corner_r",
    "route_gap",
    "temp_wire_w",
    "frame_min_w",
    "frame_min_h",
    "frame_title_h",
    "frame_grip",
    "frame_radius",
    "frame_fill_alpha",
    "frame_fill_alpha_selected",
    "frame_border_w",
    "frame_title_x",
    "frame_wrap_pad",
    "zoom_step",
    "zoom_max",
    "zoom_min_default",
    "zoom_min_hard",
    "zoom_min_fit_factor",
    "fit_padding",
    "fit_max",
    "pan_click_threshold",
    "drag_threshold",
    "rconnect_threshold",
    "marquee_click_max",
    "paste_offset",
    "trash_size",
    "trash_margin",
    "trash_radius",
    "progress_h",
    "progress_cap",
    "shimmer_w_frac",
    "shimmer_hz",
    "anim_interval_ms",
    "held_stripe_w",
    "route_obstacle_pad",
    "route_max_cols",
    "route_reach",
    "route_quick_lane_below",
    "auto_place_dx",
    "frame_note_max_h",
    "scene_grow_margin",
    "scrollbar_thickness",
    "scrollbar_handle_radius",
    "scrollbar_handle_min",
    "thumb_w",
    "thumb_h",
    "thumb_left",
    "thumb_top",
    "thumb_radius",
    "caption_left",
    "caption_h",
];

/// Every `[shell]` number the app reads. `Design::load` refuses a design
/// file that lacks one, so `Design::s` never has to.
pub const SHELL_NUMBERS: &[&str] = &[
    "start_w",
    "start_h",
    "min_w",
    "min_h",
    "window_radius",
    "resize_grip",
    "title_h",
    "action_h",
    "bottom_h",
    "pad",
    "gap_xs",
    "gap_s",
    "gap_m",
    "gap_l",
    "gap_xl",
    "control_h",
    "control_h_big",
    "control_h_mid",
    "radius_card",
    "radius_control",
    "font_body",
    "font_control",
    "font_section",
    "font_primary",
    "font_title",
    "section_letter_spacing",
    "icon",
    "icon_big",
    "logo",
    "title_btn_w",
    "title_icon_btn_w",
    "palette_w",
    "palette_btn_h",
    "palette_stripe_w",
    "palette_gap",
    "clicker_chip_h",
    "clicker_drawer_w",
    "clicker_label_w",
    "clicker_field_w",
    "clicker_field_ms_w",
    "clicker_field_xy_w",
    "clicker_field_count_w",
    "clicker_field_stop_w",
    "runlog_tab_w",
    "runlog_panel_w",
    "speed_chip_w",
    "speed_field_w",
    "shadow_y",
    "shadow_blur",
    "shadow_alpha",
    "hover_lighten",
    "press_darken",
    "focus_ring_w",
    "disabled_alpha",
    "backdrop_alpha",
    "badge_h",
    "hover_s",
    "slide_in_s",
    "slide_out_s",
    "toast_s",
    "toast_fade_s",
    "pulse_period_s",
    "panel_h",
    "confirm_w",
    "toast_h",
    "speed_min",
    "speed_max",
    "speed_step",
    "font_hint",
    "font_heading",
    "icon_small",
    "icon_empty",
    "mark",
    "badge_pad",
    "hover_border",
    "ink_flip_luminance",
    "focus_ring_gap",
    "pulse_alpha_min",
    "pulse_alpha_max",
    "slide_offset",
    "clicker_start_share",
    "compact_h",
    "fold_glow_s",
    "fold_glow_alpha",
    "rename_w",
    "confirm_h",
    "library_key_field_w",
    "library_launcher_key_w",
    "library_region_field_w",
    "library_number_w",
    "library_blacklist_row_h",
    "library_blacklist_buttons_w",
    "library_swatch_h",
    "library_swatch_label_h",
    "library_heading_font",
    "library_viewer_w",
    "library_viewer_h",
    "library_question_w",
    "library_capture_h",
    "library_capture_key_h",
    "library_capture_font",
    "library_help_w",
    "library_help_h",
    "library_panel_w",
    "library_panel_h",
    "library_search_w",
    "library_sort_w",
    "library_row_h",
    "library_menu_w",
    "editors_panel_w",
    "editors_label_w",
    "editors_num_w",
    "editors_dur_w",
    "editors_small_w",
    "editors_combo_w",
    "editors_speed_w",
    "editors_hex_w",
    "editors_preview_w",
    "editors_preview_h",
    "editors_result_h",
    "editors_text_rows",
    "editors_text_rows_max",
    "editors_prompt_w",
    "editors_comment_rows",
    "editors_node_settings_w",
    "editors_node_settings_check_w",
    "runner_flash_s",
    "runner_mark",
    "runner_log_row_h",
    "runner_frame_s",
    "router_node_icon",
    "router_disabled_alpha",
    "router_scene_half",
    "router_menu_w",
    "startup_update_w",
    "startup_heading",
    "startup_notes_h",
    "startup_consent_w",
    "startup_viewer_w",
    "startup_viewer_h",
    "startup_star_w",
    "startup_answer_w",
    "feedback_w",
    "title_pill_h",
    "title_pill_radius",
    "title_pill_dot",
    "feedback_text_h",
    "feedback_thumb_h",
    "screen_dim_region",
    "screen_dim_capture",
    "screen_dim_point",
    "screen_point_text_alpha",
    "screen_region_title_pt",
    "screen_region_label_pt",
    "screen_capture_title_pt",
    "screen_capture_label_pt",
    "screen_point_title_pt",
    "screen_coords_pt",
    "screen_border",
    "screen_label_dx",
    "screen_label_dy",
    "screen_label_min_y",
    "screen_crosshair_gap",
    "screen_chip_pad_x",
    "screen_chip_pad_y",
    "screen_loupe_radius",
    "screen_loupe_zoom",
    "screen_loupe_gap",
    "screen_loupe_text_h",
    "screen_match_box",
    "screen_settle_s",
    "screen_guard_s",
    "polish_button_min_w",
    "polish_highlight",
    "intro_logo",
    "intro_logo_from",
    "intro_logo_in_s",
    "intro_ring_from_s",
    "intro_ring_s",
    "intro_ring_rx",
    "intro_ring_ry_share",
    "intro_ring_tilt",
    "intro_ring_w",
    "intro_satellite_r",
    "intro_dots_from_s",
    "intro_dots_s",
    "intro_dot_pop_s",
    "intro_dots_radius",
    "intro_dot_r",
    "intro_word_from_s",
    "intro_word_s",
    "intro_word_pt",
    "intro_word_spacing",
    "intro_word_gap",
    "intro_word_rise",
    "intro_exit_from_s",
    "intro_exit_s",
    "intro_first_frame_s",
    "settings2_drawer_w",
    "settings2_rail_w",
    "settings2_rail_icon_w",
    "settings2_rail_names_from",
    "settings2_rail_row_h",
    "settings2_label_w",
    "settings2_label_share",
    "settings2_list_rows",
    "settings2_tile_h",
    "settings2_tile_font",
    "settings2_tile_min_w",
    "settings2_history_row_h",
    "settings2_history_min_h",
];

/// A list of numbers in a TOML table, integers read as floats; empty when
/// the key is missing.
fn floats(t: &toml::Table, key: &str) -> Vec<f32> {
    t.get(key)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_float().or(v.as_integer().map(|i| i as f64)))
                .map(|f| f as f32)
                .collect()
        })
        .unwrap_or_default()
}

/// The numbers of one TOML table, integers read as floats.
fn numbers(t: &toml::Table) -> HashMap<String, f32> {
    t.iter()
        .filter_map(|(k, v)| {
            v.as_float()
                .or(v.as_integer().map(|i| i as f64))
                .map(|f| (k.clone(), f as f32))
        })
        .collect()
}

impl Design {
    /// Parse the design file that is compiled into the program.
    pub fn load() -> Result<Design, DesignError> {
        let root: toml::Table = toml::from_str(DESIGN)?;
        let tbl = |name: &str| {
            root.get(name)
                .and_then(|v| v.as_table())
                .cloned()
                .unwrap_or_default()
        };
        let colors = |t: &toml::Table| -> HashMap<String, Color32> {
            t.iter()
                .filter_map(|(k, v)| {
                    v.as_str()
                        .filter(|s| s.starts_with('#'))
                        .map(|s| (k.clone(), hex(s)))
                })
                .collect()
        };
        let meta = tbl("meta");
        let order: Vec<String> = meta
            .get("theme_order")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let all = tbl("themes");
        let themes: Vec<Theme> = order
            .iter()
            .filter_map(|key| {
                let t = all.get(key)?.as_table()?;
                Some(Theme {
                    key: key.clone(),
                    label: t
                        .get("label")
                        .and_then(|v| v.as_str())
                        .unwrap_or(key)
                        .to_string(),
                    light: t.get("light").and_then(|v| v.as_bool()).unwrap_or(false),
                    c: colors(t),
                })
            })
            .collect();
        let canvas_t = tbl("canvas");
        let canvas = numbers(&canvas_t);
        let route_lane_extras = floats(&canvas_t, "route_lane_extras");
        let shell_t = tbl("shell");
        let shell = numbers(&shell_t);
        let speed_chips = floats(&shell_t, "speed_chips");
        let tints = root
            .get("tints")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        let t = t.as_table()?;
                        Some((
                            t.get("name")?.as_str()?.to_string(),
                            hex(t.get("hex")?.as_str()?),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let port_labels = tbl("port_labels")
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
            .collect();
        if themes.is_empty() {
            return Err(DesignError::NoThemes);
        }
        if let Some(missing) = CANVAS_NUMBERS.iter().find(|k| !canvas.contains_key(**k)) {
            return Err(DesignError::MissingNumber(missing));
        }
        if let Some(missing) = SHELL_NUMBERS.iter().find(|k| !shell.contains_key(**k)) {
            return Err(DesignError::MissingShellNumber(missing));
        }
        Ok(Design {
            themes,
            default_theme: meta
                .get("default_theme")
                .and_then(|v| v.as_str())
                .unwrap_or("graphite")
                .to_string(),
            fixed: colors(&tbl("fixed_colors")),
            family: colors(&tbl("family_colors")),
            canvas,
            tints,
            port_labels,
            shell,
            speed_chips,
            route_lane_extras,
        })
    }

    /// The theme with this key, or the first theme when there is none.
    pub fn theme(&self, key: &str) -> &Theme {
        // `load` refuses a design without themes, so index 0 exists.
        self.themes
            .iter()
            .find(|t| t.key == key)
            .unwrap_or(&self.themes[0])
    }

    /// A colour that does not change with the theme.
    pub fn fixed(&self, key: &str) -> Color32 {
        *self
            .fixed
            .get(key)
            .unwrap_or(&Color32::from_rgb(255, 0, 255))
    }

    /// The header colour of a node family.
    pub fn family(&self, key: &str) -> Color32 {
        *self
            .family
            .get(key)
            .unwrap_or(&Color32::from_rgb(255, 0, 255))
    }

    /// A canvas number (geometry or feel) by its key in the design file.
    /// Every key the app uses is listed in `CANVAS_NUMBERS` and checked by
    /// `load`; an unlisted key reads as zero.
    pub fn n(&self, key: &str) -> f32 {
        self.canvas.get(key).copied().unwrap_or(0.0)
    }

    /// A shell number (size, gap, radius, duration) by its key in `[shell]`.
    /// Every key the app uses is listed in `SHELL_NUMBERS` and checked by
    /// `load`; an unlisted key reads as zero.
    pub fn s(&self, key: &str) -> f32 {
        self.shell.get(key).copied().unwrap_or(0.0)
    }
}

/// Dress egui's own widgets (menus, tooltips, scroll bars, text fields) in
/// the theme, with the shell's radii and shadow.
pub fn apply_visuals(ctx: &egui::Context, d: &Design, t: &Theme) {
    let mut v = if t.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = t.c("bg");
    v.window_fill = t.c("panel");
    v.extreme_bg_color = t.c("input_bg");
    v.faint_bg_color = t.c("panel2");
    v.override_text_color = Some(t.c("text"));
    v.window_stroke = egui::Stroke::new(1.0, t.c("border"));
    v.selection.bg_fill = t.c("sel_bg");
    v.selection.stroke = egui::Stroke::new(1.0, t.c("accent"));
    v.hyperlink_color = t.c("accent");
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.c("panel");
    w.noninteractive.bg_stroke = egui::Stroke::new(1.0, t.c("border"));
    w.noninteractive.fg_stroke = egui::Stroke::new(1.0, t.c("text"));
    w.inactive.bg_fill = t.c("panel2");
    w.inactive.weak_bg_fill = t.c("panel2");
    w.inactive.bg_stroke = egui::Stroke::new(1.0, t.c("border"));
    w.inactive.fg_stroke = egui::Stroke::new(1.0, t.c("text"));
    w.hovered.bg_fill = t.c("hover");
    w.hovered.weak_bg_fill = t.c("hover");
    w.hovered.bg_stroke = egui::Stroke::new(1.0, t.c("accent"));
    w.hovered.fg_stroke = egui::Stroke::new(1.0, t.c("text"));
    w.active.bg_fill = t.c("accent_press");
    w.active.weak_bg_fill = t.c("accent_press");
    w.active.bg_stroke = egui::Stroke::new(1.0, t.c("accent"));
    w.active.fg_stroke = egui::Stroke::new(1.0, t.c("accent_text"));
    w.open.bg_fill = t.c("hover");
    w.open.weak_bg_fill = t.c("hover");
    w.open.bg_stroke = egui::Stroke::new(1.0, t.c("accent"));
    let control = egui::CornerRadius::same(d.s("radius_control") as u8);
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = control;
    }
    v.window_corner_radius = egui::CornerRadius::same(d.s("radius_card") as u8);
    v.menu_corner_radius = control;
    v.text_cursor.stroke = egui::Stroke::new(2.0, t.c("accent"));
    let shadow = if t.light {
        egui::Shadow::NONE
    } else {
        egui::Shadow {
            offset: [0, (d.s("shadow_y") / 2.0) as i8],
            blur: (d.s("shadow_blur") / 2.0) as u8,
            spread: 0,
            color: Color32::from_black_alpha((255.0 * d.s("shadow_alpha")) as u8),
        }
    };
    v.popup_shadow = shadow;
    v.window_shadow = shadow;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(d.s("gap_s"), d.s("gap_s"));
        s.spacing.scroll.bar_width = d.s("gap_s") - 2.0;
        s.spacing.scroll.floating = true;
        s.spacing.tooltip_width = 320.0;
        s.interaction.tooltip_delay = 0.35;
        s.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(d.s("font_body")),
        );
        s.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(d.s("font_control")),
        );
        s.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional(d.s("font_section")),
        );
    });
}

/// Segoe UI from the Windows fonts folder, as the Python app's canvas uses,
/// with Segoe's symbol and emoji fonts behind it for the node icons. Falls
/// back to egui's built-in fonts when a file is missing.
pub fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let dir = std::env::var("WINDIR")
        .map(|w| format!("{w}\\Fonts"))
        .unwrap_or_else(|_| "C:\\Windows\\Fonts".into());
    let mut defs = FontDefinitions::default();
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(format!("{dir}\\{file}")) {
            Ok(bytes) => {
                defs.font_data
                    .insert(name.to_string(), FontData::from_owned(bytes).into());
                true
            }
            Err(_) => false,
        }
    };
    let regular = load("segoe", "segoeui.ttf");
    let bold = load("segoe_bold", "segoeuib.ttf");
    let sym = load("segoe_sym", "seguisym.ttf");
    let emoji = load("segoe_emoji", "seguiemj.ttf");
    let fallback: Vec<String> = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut tail: Vec<String> = Vec::new();
    if sym {
        tail.push("segoe_sym".into());
    }
    if emoji {
        tail.push("segoe_emoji".into());
    }
    tail.extend(fallback);
    let mut prop = Vec::new();
    if regular {
        prop.push("segoe".to_string());
    }
    prop.extend(tail.clone());
    let mut b = Vec::new();
    if bold {
        b.push("segoe_bold".to_string());
    } else if regular {
        b.push("segoe".to_string());
    }
    b.extend(tail);
    defs.families.insert(FontFamily::Proportional, prop);
    defs.families.insert(FontFamily::Name("bold".into()), b);
    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_design_file_loads() {
        let d = Design::load().unwrap();
        assert_eq!(d.default_theme, "graphite");
        assert_eq!(d.themes.len(), 9);
        assert_eq!(d.n("grid"), 26.0);
        assert_eq!(d.fixed("port_true"), hex("#22c55e"));
    }

    #[test]
    fn every_number_the_canvas_reads_is_declared() {
        let sources = [
            include_str!("canvas.rs"),
            include_str!("canvas/chrome.rs"),
            include_str!("canvas/draw.rs"),
            include_str!("canvas/edit.rs"),
            include_str!("canvas/geo.rs"),
            include_str!("canvas/input.rs"),
            include_str!("canvas/menu.rs"),
            include_str!("canvas/node.rs"),
            include_str!("canvas/router.rs"),
            include_str!("canvas/routes.rs"),
            include_str!("canvas/run_view.rs"),
        ];
        for source in sources {
            let mut rest = source;
            while let Some(at) = rest.find("d.n(\"") {
                let tail = &rest[at + 5..];
                let key = &tail[..tail.find('"').unwrap()];
                assert!(
                    CANVAS_NUMBERS.contains(&key),
                    "the canvas reads '{key}' but CANVAS_NUMBERS does not list it"
                );
                rest = tail;
            }
        }
    }

    #[test]
    fn every_number_the_shell_reads_is_declared() {
        let sources = [
            include_str!("main.rs"),
            include_str!("ui/mod.rs"),
            include_str!("ui/layout.rs"),
            include_str!("ui/kit.rs"),
            include_str!("ui/kit/buttons.rs"),
            include_str!("ui/kit/choice.rs"),
            include_str!("ui/kit/fields.rs"),
            include_str!("ui/kit/panels.rs"),
            include_str!("ui/titlebar.rs"),
            include_str!("ui/actions.rs"),
            include_str!("ui/palette.rs"),
            include_str!("ui/bottombar.rs"),
            include_str!("ui/clicker.rs"),
            include_str!("ui/runlog.rs"),
            include_str!("ui/runlog/rows.rs"),
            include_str!("canvas/run_view.rs"),
            include_str!("canvas/chrome.rs"),
            include_str!("canvas/draw.rs"),
            include_str!("canvas/menu.rs"),
            include_str!("canvas/node.rs"),
            include_str!("runner/glue.rs"),
            include_str!("ui/overlay.rs"),
            include_str!("ui/toast.rs"),
            include_str!("ui/editors/mod.rs"),
            include_str!("ui/editors/shell.rs"),
            include_str!("ui/editors/widgets.rs"),
            include_str!("ui/editors/duration.rs"),
            include_str!("ui/editors/keys.rs"),
            include_str!("ui/editors/pointer.rs"),
            include_str!("ui/editors/autoclick.rs"),
            include_str!("ui/editors/keyboard.rs"),
            include_str!("ui/editors/detect.rs"),
            include_str!("ui/editors/preview.rs"),
            include_str!("ui/editors/condition.rs"),
            include_str!("ui/editors/flow.rs"),
            include_str!("ui/editors/on_error.rs"),
            include_str!("ui/editors/node_settings.rs"),
            include_str!("ui/editors/prompts.rs"),
        ];
        let mut seen = 0;
        for source in sources {
            for pattern in ["sk.n(\"", ".s(\""] {
                let mut rest = source;
                while let Some(at) = rest.find(pattern) {
                    let tail = &rest[at + pattern.len()..];
                    let key = &tail[..tail.find('"').unwrap()];
                    assert!(
                        SHELL_NUMBERS.contains(&key),
                        "the shell reads '{key}' but SHELL_NUMBERS does not list it"
                    );
                    seen += 1;
                    rest = tail;
                }
            }
        }
        // The scan must be finding the reads, or it proves nothing.
        assert!(seen > 100, "only {seen} shell reads found");
    }

    #[test]
    fn colours_parse_with_and_without_alpha() {
        assert_eq!(hex("#0c0a1e"), Color32::from_rgb(12, 10, 30));
        assert_eq!(hex("#00000078").a(), 0x78);
    }
}
