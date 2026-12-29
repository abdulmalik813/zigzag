//! Picking the design's Auto Start & End point on the canvas, and drawing the
//! chosen start and end points (and the connecting runs they add on export).

use crate::editor::Editor;
use crate::editor::input::CanvasInput;
use crate::editor::overlay::Overlay;
use crate::editor::workspace::Workspace;
use crate::geom::P;
use crate::start_end::{Anchor, Side, StartEnd};
use crate::i18n::tr;
use epaint::emath::{Pos2, Rect};
use epaint::{Color32, Shape, Stroke};

impl Workspace {
    /// A click on the canvas while the Document panel waits for a design
    /// start or end point. True while it is waiting (the click is spent).
    pub fn design_pick_canvas(
        &mut self,
        ed: &mut Editor,
        input: &CanvasInput,
        rect: Rect,
    ) -> bool {
        let Some(side) = self.view_tools.design_pick else {
            return false;
        };
        if input.escape {
            self.view_tools.design_pick = None;
            self.status = tr("Cancelled.").into();
            self.repaint = true;
            return true;
        }
        self.want_cursor(crate::editor::cursor::Glyph::Cross(None));
        if input.clicked() || input.drag_started_by(crate::editor::input::Button::Primary) {
            if let Some(pos) = input.press_origin.or(input.interact_pointer_pos())
                && rect.contains(pos)
            {
                let q = self.view.to_design(rect, pos);
                if q.x.is_finite() && q.y.is_finite() {
                    let anchor = Anchor::Point(P::new(q.x.round(), q.y.round()));
                    let se = &mut ed.doc.settings.start_end;
                    match side {
                        Side::Start => se.start = anchor,
                        Side::End => se.end = anchor,
                    }
                    self.view_tools.design_pick = None;
                    self.status = match side {
                        Side::Start => tr("Sewing starts there. Pick on the design again to move it."),
                        Side::End => tr("Sewing ends there. Pick on the design again to move it."),
                    }
                    .into();
                    self.repaint = true;
                }
            }
        }
        true
    }

    /// The design's chosen start and end points on the canvas, with the
    /// running stitches export adds to join them to the design.
    pub fn draw_design_start_end(&self, ed: &Editor, overlay: &mut Overlay, rect: Rect) {
        let se: StartEnd = ed.doc.settings.start_end;
        if se.is_off() {
            return;
        }
        let d = &ed.design;
        let bounds = d.bounds();
        let (start, end) = se.resolve(bounds);
        let first = d.blocks.iter().flat_map(|b| &b.runs).find_map(|r| r.pts.first().copied());
        let last = d.blocks.iter().rev().flat_map(|b| b.runs.iter().rev()).find_map(|r| r.pts.last().copied());
        let green = Color32::from_rgb(30, 160, 80);
        let red = Color32::from_rgb(210, 55, 45);
        let line = |overlay: &mut Overlay, pts: Vec<P>, c: Color32| {
            let pts: Vec<Pos2> = pts.into_iter().map(|q| self.view.to_screen(rect, q)).collect();
            if pts.len() > 1 {
                overlay.add(Shape::line(pts, Stroke::new(1.5, c.gamma_multiply(0.75))));
            }
        };
        if let (Some(a), Some(f)) = (start, first)
            && a.dist(f) >= 1e-6
        {
            let mut pts = vec![a];
            pts.extend(crate::start_end::between(a, f));
            pts.push(f);
            line(overlay, pts, green);
        }
        if let (Some(e), Some(l)) = (end, last)
            && e.dist(l) >= 1e-6
        {
            let mut pts = vec![l];
            pts.extend(crate::start_end::between(l, e));
            pts.push(e);
            line(overlay, pts, red);
        }
        let dot = |overlay: &mut Overlay, at: P, c: Color32, end: bool| {
            let s = self.view.to_screen(rect, at);
            overlay.circle_filled(s, 6.0, Color32::WHITE);
            overlay.circle_filled(s, 4.5, c);
            if end {
                overlay.rect_filled(Rect::from_center_size(s, epaint::vec2(3.5, 3.5)), 0.0, Color32::WHITE);
            }
        };
        if let Some(a) = start {
            dot(overlay, a, green, false);
        }
        if let Some(e) = end {
            dot(overlay, e, red, true);
        }
    }
}
