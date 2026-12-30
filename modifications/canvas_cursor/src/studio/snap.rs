//! Smart guides: see `zigzag::editor::snap`. The studio tells the
//! workspace its grid, the smart-guides setting and whether a lesson's
//! teacher is placing points exactly, then asks it.

use crate::app::Studio;
use zigzag::tr;
use eframe::egui::{self, Rect};

pub use zigzag::editor::snap::Guides;

impl Studio {
    /// How points are caught now (see `Guides`).
    pub(crate) fn guides(&self) -> Guides {
        Guides {
            grid: (self.ws.view_tools.grid && self.prefs.snap_to_grid)
                .then(|| crate::view_tools::grid_steps(&self.ws.view).0),
            smart: self.prefs.smart_guides,
            pen_smart: self.prefs.pen_smart_guides,
            pen_grid: self.prefs.pen_grid,
            exact: self.teach.acting(),
            free: !self.teach.acting() && self.free_held,
        }
    }

    /// Tell the workspace what the window knows that the tools go by,
    /// before it's asked anything.
    pub(crate) fn tell_ws(&self) {
        self.ws.set_unavailable(self.images.unavailable_sources());
        self.ws.set_guides(self.guides());
        self.ws.set_window(zigzag::editor::workspace::Window {
            shows_shapes: self.shows_shapes(),
            preview_thread_mm: Some(self.prefs.preview_thread_mm),
            hoop_hidden: !self.prefs.show_hoop,
            stitches_can_wait: self.stitches_can_wait(),
            playing: self.playing,
            edit_connections: self.prefs.edit_connections,
            edit_direction: self.prefs.edit_direction,
            distorting: self.layout.distort_dialog.is_some(),
            lock_aspect: self.layout.lock_aspect,
            pointer: self.egui_ctx.as_ref().and_then(|c| c.pointer_latest_pos()),
            typing: self.lettering.typing.is_some(),
            touch: self.egui_ctx.as_ref().is_some_and(crate::dock::touch_screen),
            hidden_text: self.hidden_text(),
            tab: self.session.rec,
            teaching: self.prefs.teaching,
            typing_uid: self.lettering.typing.as_ref().map(|t| t.uid),
            remote_caller: matches!(self.agent.caller, crate::tools::Caller::Remote(_)),
        });
    }

    /// Do what the workspace asked of the window while it worked: change
    /// tool (the window's part of it), follow a plan it made.
    pub(crate) fn after_ws(&mut self) {
        if let Some(t) = self.ws.tool_request.take() {
            self.set_tool(t);
        }
        if let Some(planned) = self.ws.planned.take() {
            self.after_plan(planned);
        }
        if std::mem::take(&mut self.ws.fit_request) {
            self.request_fit();
        }
        if let Some(g) = self.ws.entered_group.take() {
            self.layout.expanded.insert(g.clone());
            self.ws.status = tr!(
                "Editing group \"{group}\". Press Esc or double-click empty canvas to leave it.",
                group = self.group_label(&g)
            );
            self.layout.group_status = Some(self.ws.status.clone());
        }
        if let Some(i) = self.ws.trace_request.take() {
            self.edit_trace(i);
        }
        if let Some((i, p)) = self.ws.text_request.take() {
            self.edit_text_at(i, p);
        }
        if std::mem::take(&mut self.ws.text_changed) {
            self.lettering.edit = None;
        }
        if std::mem::take(&mut self.ws.left_isolation) {
            self.clear_group_status();
        }
    }

    /// Show the system cursor a tool in the core asked for, and draw
    /// another frame if it's part way through something that moves.
    pub(crate) fn apply_ws_cursor(&mut self, ctx: &egui::Context) {
        use zigzag::editor::workspace::SystemCursor;
        if let Some(c) = self.ws.system_cursor.take() {
            if self.canvas_active {
                ctx.set_cursor_icon(match c {
                    SystemCursor::PointingHand => egui::CursorIcon::PointingHand,
                    SystemCursor::Grab => egui::CursorIcon::Grab,
                    SystemCursor::Grabbing => egui::CursorIcon::Grabbing,
                    SystemCursor::Handle(h) => Self::handle_cursor(h),
                });
            }
        }
        if std::mem::take(&mut self.ws.repaint) {
            ctx.request_repaint();
        }
    }

    /// Snap distance in design units (6 screen points).
    pub fn snap_tol(&self) -> f64 {
        self.ws.snap_tol()
    }

    /// Draw this frame's snap (guide lines, a mark and the label).
    pub fn draw_snap(&self, painter: &egui::Painter, rect: Rect) {
        let mut overlay = zigzag::editor::overlay::Overlay::default();
        self.ws.draw_snap(rect, &mut overlay);
        crate::canvas::paint_overlay(painter, overlay);
    }

}

#[cfg(test)]
mod tests {
    use crate::app::{Studio, Tool};
    use eframe::egui::{self, Key, Pos2, Vec2};
    use egui_kittest::Harness;

    fn studio() -> Harness<'static, Studio> {
        let mut h = Harness::builder()
            .with_size(Vec2::new(1400.0, 900.0))
            .build_ui_state(
                |ui, s: &mut Studio| s.frame(ui),
                Studio::with_file(None, None),
            );
        h.state_mut().dock.task_bar = false;
        h.run_steps(2);
        h
    }

    /// A point off the canvas, in the panel beside it.
    fn off_canvas(h: &Harness<'_, Studio>) -> Pos2 {
        let canvas = h.state().ws.canvas_rect;
        let off = Pos2::new((canvas.left() - 6.0).max(2.0), canvas.center().y);
        assert!(!canvas.contains(off), "the panel point must be off the canvas");
        off
    }

    #[test]
    fn tool_cursors_change_only_over_the_canvas() {
        use egui::CursorIcon;
        for (tool, on_canvas) in [
            (Tool::Text, CursorIcon::Text),
            (Tool::Hand, CursorIcon::Grab),
            (Tool::Pen, CursorIcon::None),
            (Tool::Measure, CursorIcon::None),
        ] {
            let mut h = studio();
            let on = h.state().ws.canvas_rect.center();
            let off = off_canvas(&h);
            h.state_mut().set_tool(tool);
            h.hover_at(on);
            h.run_steps(3);
            assert_eq!(
                h.output().platform_output.cursor_icon, on_canvas,
                "{tool:?} over the canvas"
            );
            h.hover_at(off);
            h.run_steps(3);
            let panel = h.output().platform_output.cursor_icon;
            assert_ne!(
                panel, on_canvas,
                "{tool:?} keeps its canvas cursor off the canvas"
            );
            if tool == Tool::Hand {
                assert!(
                    panel != CursorIcon::Grab && panel != CursorIcon::Grabbing,
                    "the Hand cursor is not shown over a panel: {panel:?}"
                );
            }
        }
    }

    #[test]
    fn space_pan_cursor_changes_only_over_the_canvas() {
        use egui::CursorIcon;
        let mut h = studio();
        let on = h.state().ws.canvas_rect.center();
        let off = off_canvas(&h);
        h.state_mut().set_tool(Tool::Select);
        h.hover_at(on);
        h.key_down(Key::Space);
        h.run_steps(2);
        assert_eq!(
            h.output().platform_output.cursor_icon,
            CursorIcon::Grab,
            "Space over the canvas"
        );
        h.hover_at(off);
        h.run_steps(2);
        let panel = h.output().platform_output.cursor_icon;
        assert!(
            panel != CursorIcon::Grab && panel != CursorIcon::Grabbing,
            "Space does not grab over a panel: {panel:?}"
        );
        h.key_up(Key::Space);
        h.run_steps(1);
    }

    #[test]
    fn space_pan_cursor_stays_off_the_ruler_strip() {
        use egui::CursorIcon;
        let mut h = studio();
        let outer = h.state().ws.canvas_rect;
        h.state_mut().ws.view_tools.rulers = true;
        h.run_steps(3);
        let canvas = h.state().ws.canvas_rect;
        assert!(canvas.top() > outer.top(), "the rulers took their strip");
        let strip = Pos2::new(canvas.center().x, (canvas.top() + outer.top()) / 2.0);
        assert!(
            outer.contains(strip) && !canvas.contains(strip),
            "the test point is on the ruler strip: {strip:?}"
        );
        h.hover_at(canvas.center());
        h.key_down(Key::Space);
        h.run_steps(2);
        assert_eq!(
            h.output().platform_output.cursor_icon,
            CursorIcon::Grab,
            "Space over the canvas"
        );
        h.hover_at(strip);
        h.run_steps(2);
        let ruler = h.output().platform_output.cursor_icon;
        assert!(
            ruler != CursorIcon::Grab && ruler != CursorIcon::Grabbing,
            "Space does not grab over the ruler strip: {ruler:?}"
        );
        h.key_up(Key::Space);
        h.run_steps(1);
    }

    #[test]
    fn a_drag_from_the_canvas_keeps_its_cursor_over_a_panel() {
        use egui::CursorIcon;
        let mut h = studio();
        let on = h.state().ws.canvas_rect.center();
        let off = off_canvas(&h);
        h.state_mut().set_tool(Tool::Hand);
        h.hover_at(on);
        h.run_steps(2);
        assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::Grab);
        h.drag_at(on);
        h.run_steps(1);
        h.hover_at(off);
        h.run_steps(2);
        assert_eq!(
            h.output().platform_output.cursor_icon,
            CursorIcon::Grabbing,
            "a canvas drag keeps grabbing over a panel"
        );
        h.drop_at(off);
        h.run_steps(2);
        let panel = h.output().platform_output.cursor_icon;
        assert!(
            panel != CursorIcon::Grab && panel != CursorIcon::Grabbing,
            "the Hand cursor is not shown after release over a panel: {panel:?}"
        );
    }
}
