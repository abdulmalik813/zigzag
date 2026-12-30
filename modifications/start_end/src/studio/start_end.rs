//! The Document panel's Auto Start & End controls: a 3×3 grid for where the
//! design starts and another for where it ends, or a point picked on the
//! design itself.
//!
//! The direction arrows are painted as lines instead of Unicode arrow
//! characters, so they render even when the interface font has no arrow
//! glyphs (and automated interface tests never stop on a missing glyph).

use crate::app::{Studio, Tool};
use eframe::egui::{self, vec2};
use zigzag::{i18n::tr, tr};
use zigzag::start_end::{Anchor, Side};

const CELL: f32 = 20.0;
const CELL_GAP: f32 = 2.0;
const GRID_W: f32 = 3.0 * CELL + 2.0 * CELL_GAP;
const BUTTON_GAP: f32 = 4.0;
const COLUMN_GAP: f32 = 8.0;
/// Spare room for button padding and rounding when deciding whether the two
/// sides fit side by side.
const LAYOUT_SLACK: f32 = 8.0;

const CELL_NAMES: [&str; 9] = [
    "Top left",
    "Top centre",
    "Top right",
    "Middle left",
    "Center",
    "Middle right",
    "Bottom left",
    "Bottom centre",
    "Bottom right",
];

fn paint_arrow(painter: &egui::Painter, rect: egui::Rect, cell: usize, ink: egui::Color32) {
    let centre = rect.center();
    let col = (cell % 3) as f32 - 1.0;
    let row = (cell / 3) as f32 - 1.0;
    if col == 0.0 && row == 0.0 {
        painter.circle_filled(centre, 1.8, ink);
        return;
    }
    let dir = vec2(col, row).normalized();
    let tail = centre - dir * 4.6;
    let tip = centre + dir * 4.6;
    let stroke = egui::Stroke::new(1.6, ink);
    painter.line_segment([tail, tip], stroke);
    let back = tip - dir * 2.4;
    let side = vec2(-dir.y, dir.x) * 1.9;
    painter.line_segment([tip, back + side], stroke);
    painter.line_segment([tip, back - side], stroke);
}

/// How wide one Start or End column needs to be: its title, its 3×3 grid,
/// or its Pick and Auto buttons side by side, whichever is widest.
fn side_width(ui: &egui::Ui, title: &str) -> f32 {
    let text_w = |text: &str, font: egui::FontId| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE)
            .size()
            .x
    };
    let small = egui::TextStyle::Small.resolve(ui.style());
    // (A button draws its text in the body style; its frame adds the
    // button padding on both sides.)
    let button = egui::TextStyle::Body.resolve(ui.style());
    let padding = 2.0 * ui.spacing().button_padding.x;
    let buttons = text_w(&tr("Pick"), button.clone()) + padding
        + BUTTON_GAP
        + text_w(&tr("Auto"), button)
        + padding;
    GRID_W.max(text_w(title, small)).max(buttons)
}

impl Studio {
    /// The row's controls (the row's own label is the form's).
    pub(crate) fn start_end_row(&mut self, ui: &mut egui::Ui, lid: egui::Id) {
        let mut se = self.ed.doc.settings.start_end;
        let picking = self.ws.view_tools.design_pick;
        let mut pick: Option<Side> = None;
        let start_title = tr!("Start point");
        let end_title = tr!("End point");
        // (Two grids side by side need more width than the narrowest dock
        // gives a row, so they stack when the row is too narrow for both,
        // in this font and language.)
        let needed =
            side_width(ui, start_title) + COLUMN_GAP + side_width(ui, end_title) + LAYOUT_SLACK;
        let two_up = ui.available_width() >= needed;
        let mut draw_side = |ui: &mut egui::Ui, side: Side, pick: &mut Option<Side>| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                let title = match side {
                    Side::Start => start_title,
                    Side::End => end_title,
                };
                ui.label(egui::RichText::new(title).small());
                for row in 0..3 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = CELL_GAP;
                        for col in 0..3 {
                            let cell = (row * 3 + col) as usize;
                            let on = match side {
                                Side::Start => se.start == Anchor::Preset(cell as u8),
                                Side::End => se.end == Anchor::Preset(cell as u8),
                            };
                            let mut button =
                                egui::Button::new("").small().min_size(vec2(CELL, CELL));
                            if on {
                                button = button.selected(true);
                            }
                            let resp = ui.add(button);
                            let ink = if on {
                                crate::theme::on_color(ui.visuals().selection.bg_fill)
                            } else {
                                ui.style().interact(&resp).fg_stroke.color
                            };
                            paint_arrow(ui.painter(), resp.rect, cell, ink);
                            let name = tr!(
                                "{side} at {place}",
                                side = title,
                                place = tr(CELL_NAMES[cell])
                            );
                            resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    name.clone(),
                                )
                            });
                            if resp.on_hover_text(&name).clicked() {
                                let anchor = if on {
                                    Anchor::Off
                                } else {
                                    Anchor::Preset(cell as u8)
                                };
                                match side {
                                    Side::Start => se.start = anchor,
                                    Side::End => se.end = anchor,
                                }
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(BUTTON_GAP, 2.0);
                    let mut pick_button = egui::Button::new(tr("Pick")).small();
                    if picking == Some(side) {
                        pick_button = pick_button.selected(true);
                    }
                    let tip = match side {
                        Side::Start => tr("Click the design to choose where sewing starts"),
                        Side::End => tr("Click the design to choose where sewing ends"),
                    };
                    let pick_resp = ui.add(pick_button).on_hover_text(tip);
                    // (Named for its side, so the two Pick buttons differ,
                    // and any other Pick or Auto button on screen stays
                    // its own.)
                    pick_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            tr!("{side}: {action}", side = title, action = tr("Pick")),
                        )
                    });
                    if pick_resp.clicked() {
                        *pick = Some(side);
                    }
                    let auto_tip = match side {
                        Side::Start => tr("Let the planner choose where sewing starts"),
                        Side::End => tr("Let the planner choose where sewing ends"),
                    };
                    let auto_resp = ui
                        .add(egui::Button::new(tr("Auto")).small())
                        .on_hover_text(auto_tip);
                    auto_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            tr!("{side}: {action}", side = title, action = tr("Auto")),
                        )
                    });
                    if auto_resp.clicked() {
                        match side {
                            Side::Start => se.start = Anchor::Off,
                            Side::End => se.end = Anchor::Off,
                        }
                    }
                });
            });
        };
        if two_up {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(COLUMN_GAP, 4.0);
                draw_side(ui, Side::Start, &mut pick);
                draw_side(ui, Side::End, &mut pick);
            });
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                draw_side(ui, Side::Start, &mut pick);
                draw_side(ui, Side::End, &mut pick);
            });
        }
        ui.response().labelled_by(lid);
        if se != self.ed.doc.settings.start_end {
            self.ed.doc.settings.start_end = se;
        }
        if let Some(side) = pick {
            self.set_tool(Tool::Select);
            self.ws.view_tools.marker_pick = None;
            self.ws.view_tools.design_pick = Some(side);
            self.ws.status = match side {
                Side::Start => tr("Click on the design where sewing should start. Esc cancels."),
                Side::End => tr("Click on the design where sewing should finish. Esc cancels."),
            }
            .into();
        }
    }
}
