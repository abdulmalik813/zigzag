//! The Document panel's Auto Start & End controls: a 3×3 grid for where the
//! design starts and another for where it ends, or a point picked on the
//! design itself.
//!
//! The direction arrows are painted as lines instead of Unicode arrow
//! characters, so they render even when the interface font has no arrow
//! glyphs (and automated interface tests never stop on a missing glyph).

use crate::app::{Studio, Tool};
use eframe::egui::{self, vec2};
use zigzag::i18n::tr;
use zigzag::start_end::{Anchor, Side};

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

impl Studio {
    /// The row's controls (the row's own label is the form's).
    pub(crate) fn start_end_row(&mut self, ui: &mut egui::Ui, lid: egui::Id) {
        let mut se = self.ed.doc.settings.start_end;
        let picking = self.ws.view_tools.design_pick;
        let mut pick: Option<Side> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            for side in [Side::Start, Side::End] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                    let title = match side {
                        Side::Start => tr("Start"),
                        Side::End => tr("End"),
                    };
                    ui.label(egui::RichText::new(title).small());
                    for row in 0..3 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for col in 0..3 {
                                let cell = (row * 3 + col) as usize;
                                let on = match side {
                                    Side::Start => se.start == Anchor::Preset(cell as u8),
                                    Side::End => se.end == Anchor::Preset(cell as u8),
                                };
                                let mut button =
                                    egui::Button::new("").small().min_size(vec2(20.0, 20.0));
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
                                let name = tr(CELL_NAMES[cell]);
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        tr(CELL_NAMES[cell]),
                                    )
                                });
                                if resp.on_hover_text(name).clicked() {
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
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let mut pick_button = egui::Button::new(tr("Pick")).small();
                        if picking == Some(side) {
                            pick_button = pick_button.selected(true);
                        }
                        let tip = match side {
                            Side::Start => tr("Click the design to choose where sewing starts"),
                            Side::End => tr("Click the design to choose where sewing ends"),
                        };
                        if ui.add(pick_button).on_hover_text(tip).clicked() {
                            pick = Some(side);
                        }
                        let off_tip = match side {
                            Side::Start => tr("Let the planner choose where sewing starts"),
                            Side::End => tr("Let the planner choose where sewing ends"),
                        };
                        if ui
                            .add(egui::Button::new(tr("Off")).small())
                            .on_hover_text(off_tip)
                            .clicked()
                        {
                            match side {
                                Side::Start => se.start = Anchor::Off,
                                Side::End => se.end = Anchor::Off,
                            }
                        }
                    });
                });
                if side == Side::Start {
                    ui.add_space(8.0);
                }
            }
        })
        .response
        .labelled_by(lid);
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
