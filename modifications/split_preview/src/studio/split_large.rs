//! File › Export › Split Large Design…: one file for each tile in a grid of
//! rows and columns, with overlapping edges so the tiles can be lined up and
//! joined (see `zigzag::split` for how the stitches are cut). A machine format
//! writes machine files; `pdf` writes a to-scale template page for each tile.
//!
//! The window starts with the fewest rows and columns whose tiles fit the
//! hoop. The files are written on a worker, so the window keeps drawing and
//! can stop between tiles.

use crate::app::Studio;
use crate::personalise::{Job, formats, spawn};
use crate::theme::{caption, pal_ui};
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use zigzag::design::Design;
use zigzag::geom::P;
use zigzag::formats::ExportOptions;
use zigzag::hoop::Hoop;
use zigzag::split::{self, Plan, Split};
use zigzag::{i18n::tr, tr, trn};

/// The overlap the window opens with, millimetres.
const DEFAULT_OVERLAP_MM: f64 = 1.0;

/// The formats the window offers: machine files, and PDF template pages.
fn split_formats() -> impl Iterator<Item = &'static str> {
    formats().chain(std::iter::once("pdf"))
}

/// What the worker says as it goes.
enum Told {
    /// Tiles done, and how many there are.
    Progress(usize, usize),
    /// All of it: what was written, or why not.
    End(Result<split::Outcome, String>),
}

/// The Split Large Design window.
pub struct SplitWindow {
    design: Arc<Design>,
    options: ExportOptions,
    hoop: Hoop,
    pub rows: usize,
    pub columns: usize,
    pub overlap_mm: f64,
    pub format: &'static str,
    pub folder: Option<PathBuf>,
    /// Files already in the folder that this export would replace.
    pub existing: usize,
    /// What the export came to (shown under the form once it's over).
    pub summary: Option<String>,
    exporting: Option<Job<Told>>,
    pub done: usize,
    pub total: usize,
    stem: String,
    /// Upload the exported tiles to Top Wisdom Connect when the export ends.
    upload_after: bool,
    /// Exported tile files with the short names the printer can hold.
    pending_upload: Option<Vec<(PathBuf, String)>>,
    /// The tile chosen in the preview, as an index in `previews`.
    pub selected: usize,
    previews: Vec<PreviewTile>,
    preview_key: Option<(usize, usize, u64, &'static str)>,
    large_preview: Option<(usize, usize, egui::TextureHandle)>,
    preview_serial: u64,
}

/// One non-empty tile shown in the preview, in stitch order.
struct PreviewTile {
    tile_index: usize,
    order: usize,
    row: usize,
    col: usize,
    file: String,
    stitches: usize,
    colors: Vec<[u8; 3]>,
    tile_w: f64,
    tile_h: f64,
    thumb: egui::TextureHandle,
}

impl SplitWindow {
    fn new(
        design: Design,
        options: ExportOptions,
        hoop: Hoop,
        format: &'static str,
        folder: Option<PathBuf>,
        stem: String,
    ) -> Self {
        let (rows, columns) = split::default_grid(design.bounds(), (hoop.w, hoop.h), DEFAULT_OVERLAP_MM);
        let mut w = SplitWindow {
            design: Arc::new(design),
            options,
            hoop,
            rows,
            columns,
            overlap_mm: DEFAULT_OVERLAP_MM,
            format,
            folder,
            existing: 0,
            summary: None,
            exporting: None,
            done: 0,
            total: rows * columns,
            stem,
            upload_after: false,
            pending_upload: None,
            selected: 0,
            previews: Vec::new(),
            preview_key: None,
            large_preview: None,
            preview_serial: 0,
        };
        w.refresh_existing();
        w
    }

    pub fn busy(&self) -> bool {
        self.exporting.is_some()
    }

    /// The split as the window has it now.
    pub fn plan(&self) -> Result<Plan, String> {
        split::plan(
            &self.design,
            Split {
                rows: self.rows,
                cols: self.columns,
                overlap_mm: self.overlap_mm,
            },
        )
        .map_err(|e| format!("{e:#}"))
    }

    /// How many files in the chosen folder would be replaced.
    fn refresh_existing(&mut self) {
        self.existing = 0;
        let (Some(folder), Ok(plan)) = (&self.folder, self.plan()) else {
            return;
        };
        self.existing = plan
            .tiles
            .iter()
            .filter(|t| folder.join(split::file_name(&self.stem, self.format, t.row + 1, t.col + 1)).is_file())
            .count();
    }

    /// What the last export came to isn't what the next will.
    fn forget_export(&mut self) {
        self.summary = None;
        self.refresh_existing();
    }

    /// Build each tile's preview picture when the grid changes.
    fn ensure_previews(&mut self, ctx: &egui::Context) {
        let key = (self.rows, self.columns, self.overlap_mm.to_bits(), self.format);
        if self.preview_key == Some(key) {
            return;
        }
        self.preview_key = Some(key);
        self.previews.clear();
        self.large_preview = None;
        self.preview_serial = self.preview_serial.wrapping_add(1);
        let Ok(plan) = self.plan() else {
            return;
        };
        for (tile_index, tile) in plan.tiles.iter().enumerate() {
            let Some(part) = split::tile_design(&self.design, tile) else {
                continue;
            };
            let order = self.previews.len() + 1;
            let stitches = part.blocks.iter().flat_map(|b| b.runs.iter()).map(|r| r.pts.len()).sum();
            let mut colors: Vec<[u8; 3]> = Vec::new();
            for block in &part.blocks {
                if !colors.contains(&block.color) {
                    colors.push(block.color);
                }
            }
            let image = rasterize_tile(&part, tile.width(), tile.height(), 132, 92);
            let thumb = ctx.load_texture(
                format!("split-thumb-{}-{tile_index}-{order}", self.preview_serial),
                image,
                egui::TextureOptions::LINEAR,
            );
            self.previews.push(PreviewTile {
                tile_index,
                order,
                row: tile.row + 1,
                col: tile.col + 1,
                file: split::file_name(&self.stem, self.format, tile.row + 1, tile.col + 1),
                stitches,
                colors,
                tile_w: tile.width(),
                tile_h: tile.height(),
                thumb,
            });
        }
        if self.selected >= self.previews.len() {
            self.selected = 0;
        }
    }

    /// Build the larger picture of the selected tile.
    fn ensure_large_preview(&mut self, ctx: &egui::Context) {
        let Some(p) = self.previews.get(self.selected) else {
            return;
        };
        if self.large_preview.as_ref().is_some_and(|(s, t, _)| *s == p.order && *t == p.tile_index) {
            return;
        }
        let Ok(plan) = self.plan() else {
            return;
        };
        let Some(tile) = plan.tiles.get(p.tile_index) else {
            return;
        };
        let Some(part) = split::tile_design(&self.design, tile) else {
            return;
        };
        let image = rasterize_tile(&part, tile.width(), tile.height(), 420, 300);
        let tex = ctx.load_texture(
            format!("split-large-{}-{}", self.preview_serial, p.tile_index),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.large_preview = Some((p.order, p.tile_index, tex));
    }

    /// Each frame: take in what the worker has done.
    fn tick(&mut self) {
        let Some(job) = &self.exporting else {
            return;
        };
        loop {
            match job.rx.try_recv() {
                Ok(Told::Progress(done, total)) => {
                    self.done = done;
                    self.total = total;
                }
                Ok(Told::End(r)) => {
                    if self.upload_after
                        && let Ok(outcome) = &r
                        && !outcome.stopped
                        && !outcome.files.is_empty()
                        && let Ok(plan) = self.plan()
                    {
                        let files = printer_files(&outcome.files, &plan, &self.stem, self.format);
                        if !files.is_empty() {
                            self.pending_upload = Some(files);
                        }
                    }
                    self.upload_after = false;
                    self.summary = Some(summary(r));
                    self.exporting = None;
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.summary = Some(tr("it stopped before it was done").to_string());
                    self.exporting = None;
                    return;
                }
            }
        }
    }

    /// Cut the design into its tiles and write their files, on a worker.
    /// With `upload`, the files go to Top Wisdom Connect when the export
    /// ends; Top Wisdom printers take DST, so that export uses DST tiles.
    fn export(&mut self, ctx: &egui::Context, upload: bool) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let Ok(plan) = self.plan() else {
            return;
        };
        if self.busy() {
            return;
        }
        if upload && self.format != "dst" {
            self.format = "dst";
            self.refresh_existing();
        }
        let (design, stem, format, options) = (
            self.design.clone(),
            self.stem.clone(),
            self.format,
            self.options.clone(),
        );
        self.summary = None;
        self.pending_upload = None;
        self.upload_after = upload;
        self.done = 0;
        self.total = plan.tiles.len();
        let job = spawn(ctx, move |send, stop| {
            let said = |done, total| {
                let _ = send(Told::Progress(done, total));
            };
            let r = zigzag::design::caught(|| {
                split::write(&design, &plan, format, &options, &folder, &stem, stop, &said)
                    .map_err(|e| format!("{e:#}"))
            })
            .unwrap_or_else(|e| Err(crate::planner::panic_text(&e)));
            let _ = send(Told::End(r));
        });
        self.exporting = Some(job);
    }
}

/// The exported tile files with short names the printer can hold (its name
/// field takes 8 base characters plus a 3-letter extension). The files on
/// disk keep their longer `{stem}_row{row}_col{col}` names. Top Wisdom
/// printers take DST files.
fn printer_files(files: &[PathBuf], plan: &Plan, stem: &str, format: &str) -> Vec<(PathBuf, String)> {
    files
        .iter()
        .filter_map(|path| {
            let local = path.file_name()?.to_string_lossy();
            let tile = plan.tiles.iter().find(|t| {
                split::file_name(stem, format, t.row + 1, t.col + 1) == local
            })?;
            Some((
                path.clone(),
                format!("R{}C{}.{}", tile.row + 1, tile.col + 1, format),
            ))
        })
        .collect()
}

/// One line saying what an export came to.
fn preview_size(tile_w: f64, tile_h: f64, max_w: f32, max_h: f32) -> egui::Vec2 {
    let scale = (f64::from(max_w) / tile_w.max(1.0)).min(f64::from(max_h) / tile_h.max(1.0));
    egui::Vec2::new((tile_w * scale) as f32, (tile_h * scale) as f32)
}

fn summary(r: Result<split::Outcome, String>) -> String {
    match r {
        Err(e) => tr!("Not written: {error}", error = e),
        Ok(o) if o.stopped && o.written == 0 => tr!("Stopped: nothing was written").to_string(),
        Ok(o) => {
            let mut s = if o.stopped {
                trn!(
                    "Stopped: {n} file was written",
                    "Stopped: {n} files were written",
                    n = o.written
                )
            } else {
                trn!("Wrote {n} file", "Wrote {n} files", n = o.written)
            };
            if o.skipped > 0 {
                s.push_str(" · ");
                s.push_str(&trn!(
                    "{n} empty tile left out",
                    "{n} empty tiles left out",
                    n = o.skipped
                ));
            }
            s
        }
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Draw one tile's clipped stitches into a small white picture.
fn rasterize_tile(part: &Design, tile_w: f64, tile_h: f64, max_w: usize, max_h: usize) -> egui::ColorImage {
    let (w, h) = (max_w.max(8), max_h.max(8));
    let mut pix = vec![egui::Color32::WHITE; w * h];
    if tile_w <= 0.0 || tile_h <= 0.0 {
        return egui::ColorImage::new([w, h], pix);
    }
    let pad = 5.0;
    let scale = ((w as f64 - 2.0 * pad) / tile_w).min((h as f64 - 2.0 * pad) / tile_h);
    let ox = (w as f64 - tile_w * scale) / 2.0;
    let oy = (h as f64 - tile_h * scale) / 2.0;
    let thick = if max_w >= 240 { 2 } else { 1 };
    let plot = |p: P| -> (f64, f64) {
        (ox + (p.x + tile_w / 2.0) * scale, oy + (p.y + tile_h / 2.0) * scale)
    };
    let mut dot = |x: i32, y: i32, rgb: [u8; 3]| {
        let color = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        for dy in -thick..=thick {
            for dx in -thick..=thick {
                if dx * dx + dy * dy <= thick * thick {
                    let (px, py) = (x + dx, y + dy);
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        pix[py as usize * w + px as usize] = color;
                    }
                }
            }
        }
    };
    for block in &part.blocks {
        for run in &block.runs {
            if run.pts.len() == 1 {
                let (x, y) = plot(run.pts[0]);
                dot(x.round() as i32, y.round() as i32, block.color);
            }
            for pair in run.pts.windows(2) {
                let (px0, py0) = plot(pair[0]);
                let (px1, py1) = plot(pair[1]);
                let (mut x0, mut y0) = (px0.round() as i32, py0.round() as i32);
                let (x1, y1) = (px1.round() as i32, py1.round() as i32);
                let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
                let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
                let mut err = dx + dy;
                loop {
                    dot(x0, y0, block.color);
                    if x0 == x1 && y0 == y1 {
                        break;
                    }
                    let e2 = 2 * err;
                    if e2 >= dy {
                        err += dy;
                        x0 += sx;
                    }
                    if e2 <= dx {
                        err += dx;
                        y0 += sy;
                    }
                }
            }
        }
    }
    egui::ColorImage::new([w, h], pix)
}

impl Studio {
    /// Open File › Export › Split Large Design….
    pub fn open_split_window(&mut self) {
        self.plan_now();
        if self.ed.design.blocks.is_empty() {
            self.ws.status = tr("The design has no stitches to split.").into();
            return;
        }
        let format = self
            .machine()
            .and_then(|p| p.format)
            .and_then(|f| formats().find(|e| *e == f))
            .unwrap_or("pes");
        let stem = self.bundle_stem();
        let base = self.doc_dir().or_else(|| self.export_dir());
        let folder = base.map(|d| d.join(format!("{stem} split")));
        let hoop = self.ed.doc.settings.hoop();
        let options = self.ed.doc.settings.export_options();
        self.split_window = Some(SplitWindow::new(self.ed.design.clone(), options, hoop, format, folder, stem));
    }

    /// The Split Large Design window, while it's open.
    pub fn split_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.split_window.take() else {
            return;
        };
        w.tick();
        let (mut close, mut export, mut upload, mut choose) = (false, false, false, false);
        use crate::dialog;
        let modal = dialog::show_with(ctx, egui::Id::unique("split-large-design"), dialog::Place::Top, 22, |ui| {
            ui.set_width(560.0);
            dialog::heading(ui, tr("Split Large Design"));
            dialog::body(
                ui,
                tr("One file for each tile in a grid, with overlapping edges to line up and join. Each tile is centered on the hoop."),
            );
            ui.add_space(8.0);
            let busy = w.busy();
            ui.add_enabled_ui(!busy, |ui| {
                let before = (w.rows, w.columns, w.overlap_mm, w.format);
                crate::theme::form(ui, "split-large-form", |fm| {
                    fm.row(tr("Rows"), |ui, lid| {
                        ui.add(egui::DragValue::new(&mut w.rows).range(1..=split::MAX_SIDE))
                            .labelled_by(lid);
                    });
                    fm.row(tr("Columns"), |ui, lid| {
                        ui.add(egui::DragValue::new(&mut w.columns).range(1..=split::MAX_SIDE))
                            .labelled_by(lid);
                    });
                    fm.row(tr("Overlap"), |ui, lid| {
                        ui.add(crate::units::drag_mm(&mut w.overlap_mm, 0.0..=100.0, 0.5))
                            .labelled_by(lid);
                    });
                    fm.row(tr("Format"), |ui, lid| {
                        egui::ComboBox::from_id_salt("split-large-format")
                            .selected_text(w.format.to_uppercase())
                            .show_ui(ui, |ui| {
                                for f in split_formats() {
                                    ui.selectable_value(&mut w.format, f, f.to_uppercase());
                                }
                            })
                            .response
                            .labelled_by(lid);
                    });
                    fm.row(tr("Folder"), |ui, _| {
                        if ui.button(tr("Choose…")).clicked() {
                            choose = true;
                        }
                        let shown = w
                            .folder
                            .as_ref()
                            .map_or_else(|| tr("None chosen").to_string(), |f| f.display().to_string());
                        ui.add(egui::Label::new(egui::RichText::new(shown).size(12.0)).truncate())
                            .on_hover_text(tr("The files go here, named with their row and column"));
                    });
                });
                if (w.rows, w.columns, w.overlap_mm, w.format) != before {
                    w.forget_export();
                }
            });
            w.ensure_previews(ui.ctx());
            w.ensure_large_preview(ui.ctx());
            if w.format == "pdf" {
                ui.add_space(4.0);
                caption(
                    ui,
                    tr("PDF writes a to-scale template page for each tile: a single-line border, with a square and X on the previous tile where the next tile starts."),
                );
            }
            if !w.previews.is_empty() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.strong(tr("Preview"));
                    caption(ui, tr("Stitch order"));
                });
                if let Some(p) = w.previews.get(w.selected) {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let size = preview_size(p.tile_w, p.tile_h, 190.0, 140.0);
                        let tex = w
                            .large_preview
                            .as_ref()
                            .filter(|(order, tile, _)| *order == p.order && *tile == p.tile_index)
                            .map_or(p.thumb.id(), |(_, _, t)| t.id());
                        ui.add(egui::Image::new((tex, size)));
                        ui.vertical(|ui| {
                            ui.strong(tr!(
                                "Stitch order {order} of {total}",
                                order = p.order,
                                total = w.previews.len()
                            ));
                            caption(ui, tr!("Row {row} · Column {col}", row = p.row, col = p.col));
                            caption(ui, p.file.clone());
                            caption(ui, trn!("{n} stitch", "{n} stitches", n = p.stitches));
                            ui.horizontal(|ui| {
                                for &[r, g, b] in &p.colors {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::Vec2::splat(12.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        rect,
                                        2.0,
                                        egui::Color32::from_rgb(r, g, b),
                                    );
                                }
                            });
                        });
                    });
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut pick = None;
                        for (idx, p) in w.previews.iter().enumerate() {
                            let selected = idx == w.selected;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::Vec2::new(112.0, 104.0),
                                egui::Sense::click(),
                            );
                            let pal = ui.visuals();
                            let fill = if selected {
                                pal.selection.bg_fill
                            } else if resp.hovered() {
                                pal.widgets.hovered.bg_fill
                            } else {
                                pal.extreme_bg_color
                            };
                            let stroke = if selected {
                                pal.selection.stroke
                            } else {
                                pal.widgets.noninteractive.bg_stroke
                            };
                            let painter = ui.painter();
                            painter.rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
                            let pic = egui::Rect::from_min_size(
                                rect.min + egui::vec2(8.0, 24.0),
                                egui::vec2(96.0, 70.0),
                            );
                            painter.rect_filled(pic, 2.0, egui::Color32::WHITE);
                            painter.image(
                                p.thumb.id(),
                                pic,
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                egui::Color32::WHITE,
                            );
                            painter.text(
                                rect.min + egui::vec2(8.0, 5.0),
                                egui::Align2::LEFT_TOP,
                                format!("{}", p.order),
                                egui::FontId::proportional(12.0),
                                pal.text_color(),
                            );
                            painter.text(
                                rect.min + egui::vec2(104.0, 6.0),
                                egui::Align2::RIGHT_TOP,
                                format!("R{} C{}", p.row, p.col),
                                egui::FontId::proportional(10.0),
                                pal.text_color(),
                            );
                            let tip = format!(
                                "{} · {}",
                                p.file,
                                trn!("{n} stitch", "{n} stitches", n = p.stitches)
                            );
                            let clicked = resp.clicked();
                            let _ = resp.on_hover_text(tip);
                            if clicked {
                                pick = Some(idx);
                            }
                        }
                        if let Some(idx) = pick {
                            w.selected = idx;
                            w.large_preview = None;
                        }
                    });
                });
            }
            let made = w.plan();
            let mut can = false;
            match &made {
                Ok(p) => {
                    can = true;
                    let (tw, th) = p.tile_size();
                    ui.add_space(4.0);
                    caption(
                        ui,
                        tr!(
                            "Rows: {rows} · Columns: {cols} · Each tile {size} · Overlap {overlap}",
                            rows = w.rows,
                            cols = w.columns,
                            size = crate::units::fmt_size(tw, th),
                            overlap = crate::units::fmt_mm(w.overlap_mm)
                        ),
                    );
                    if !w.hoop.fits_size(tw / 10.0, th / 10.0, true) {
                        ui.add_space(4.0);
                        crate::theme::callout(
                            ui,
                            pal_ui(ui).warning,
                            crate::icons::Icon::Warning,
                            &tr!(
                                "Tiles are {size}, larger than the hoop ({hoop}): add rows or columns.",
                                size = crate::units::fmt_size(tw, th),
                                hoop = crate::units::fmt_size(w.hoop.w * 10.0, w.hoop.h * 10.0)
                            ),
                        );
                    }
                    if w.existing > 0 {
                        ui.add_space(4.0);
                        caption(
                            ui,
                            trn!(
                                "{n} file in the folder will be replaced",
                                "{n} files in the folder will be replaced",
                                n = w.existing
                            ),
                        );
                    }
                }
                Err(e) => {
                    ui.add_space(4.0);
                    crate::theme::callout(
                        ui,
                        pal_ui(ui).warning,
                        crate::icons::Icon::Warning,
                        &tr!("Can't split: {error}", error = e),
                    );
                }
            }
            if let Some(s) = &w.summary {
                ui.add_space(4.0);
                caption(ui, s.clone());
            } else if busy {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(12.0));
                    caption(ui, tr!("Exported {n} of {total}", n = w.done, total = w.total));
                });
            }
            dialog::buttons(ui, |ui| {
                if busy {
                    if dialog::secondary(ui, tr("Stop")).clicked()
                        && let Some(job) = &w.exporting
                    {
                        job.stop.store(true, Ordering::Relaxed);
                    }
                } else {
                    let can = can && w.folder.is_some();
                    if dialog::primary(ui, tr("Export"), can).clicked() && can {
                        export = true;
                    }
                    let upload_button = if can {
                        dialog::secondary(ui, tr("Upload to Printer"))
                    } else {
                        dialog::primary(ui, tr("Upload to Printer"), false)
                    };
                    if upload_button.clicked() && can {
                        upload = true;
                    }
                    if dialog::secondary(ui, tr("Close")).clicked() {
                        close = true;
                    }
                }
            });
        });
        if modal.should_close() && !w.busy() {
            close = true;
        }
        if close {
            if let Some(s) = &w.summary {
                self.ws.status = s.clone();
            }
            return;
        }
        if upload {
            w.export(ctx, true);
        } else if export {
            w.export(ctx, false);
        }
        if let Some(files) = w.pending_upload.take() {
            if let Some(s) = &w.summary {
                self.ws.status = s.clone();
            }
            self.top_wisdom_upload_files(files, ctx);
            return;
        }
        if choose {
            let req = crate::file_dialog::Request::folder().directory(w.folder.clone().or_else(|| self.doc_dir()));
            self.split_window = Some(w);
            self.file_dialog(req, crate::file_dialog::Then::SplitFolder);
            return;
        }
        self.split_window = Some(w);
    }

    /// The folder chosen for Split Large Design.
    pub(crate) fn split_folder_chosen(&mut self, path: PathBuf) {
        if let Some(w) = &mut self.split_window {
            w.folder = Some(path);
            w.forget_export();
        }
    }

    /// The agent's `export_split`.
    pub(crate) fn tool_export_split(&mut self, args: &serde_json::Value) -> Result<crate::mcp::ToolResult, String> {
        use serde_json::{Value, json};
        // (On the person's own design, not a lesson's copy, as `export_to` does.)
        self.teach_own_design();
        self.require_plan().map_err(|e| format!("{e:#}"))?;
        let hoop = self.ed.doc.settings.hoop();
        let bounds = self.ed.design.bounds();
        if bounds.is_empty() {
            return Err("there are no stitches to split".into());
        }
        let overlap_mm = match args.get("overlap_mm") {
            None => DEFAULT_OVERLAP_MM,
            Some(v) => v
                .as_f64()
                .filter(|x| x.is_finite() && *x >= 0.0)
                .ok_or("overlap_mm must be a number 0 or more")?,
        };
        let (default_rows, default_columns) = split::default_grid(bounds, (hoop.w, hoop.h), overlap_mm);
        let side = |key: &str, default: usize| -> Result<usize, String> {
            match args.get(key) {
                None => Ok(default),
                Some(v) => {
                    let n = v
                        .as_u64()
                        .filter(|n| (1..=split::MAX_SIDE as u64).contains(n))
                        .ok_or_else(|| format!("{key} must be a whole number from 1 to {}", split::MAX_SIDE))?;
                    Ok(n as usize)
                }
            }
        };
        let rows = side("rows", default_rows)?;
        let columns = side("columns", default_columns)?;
        let format = match args.get("format") {
            None => self
                .machine()
                .and_then(|p| p.format)
                .and_then(|f| formats().find(|e| *e == f))
                .unwrap_or("pes"),
            Some(v) => {
                let allowed = || split_formats().collect::<Vec<_>>().join(", ");
                let f = v.as_str().ok_or_else(|| format!("format must be one of {}", allowed()))?;
                split_formats()
                    .find(|e| *e == f)
                    .ok_or_else(|| format!("format must be one of {}", allowed()))?
            }
        };
        let dry_run = match args.get("dry_run") {
            None => false,
            Some(v) => v.as_bool().ok_or("`dry_run` must be true or false")?,
        };
        let plan = split::plan(
            &self.ed.design,
            Split {
                rows,
                cols: columns,
                overlap_mm,
            },
        )
        .map_err(|e| format!("{e:#}"))?;
        let stem = self.bundle_stem();
        let (tw, th) = plan.tile_size();
        let fits_hoop = hoop.fits_size(tw / 10.0, th / 10.0, true);
        let tile_row = |t: &split::Tile, folder: Option<&std::path::Path>| {
            let name = split::file_name(&stem, format, t.row + 1, t.col + 1);
            let mut r = json!({
                "row": t.row + 1,
                "column": t.col + 1,
                "file": name,
            });
            if folder.is_some_and(|d| d.join(&name).is_file()) {
                r["replaces"] = json!(true);
            }
            r
        };
        if dry_run {
            let folder = args
                .get("folder")
                .and_then(Value::as_str)
                .and_then(|p| self.resolve_agent_path(p).ok())
                .map(|(p, _)| p);
            let tiles: Vec<Value> = plan.tiles.iter().map(|t| tile_row(t, folder.as_deref())).collect();
            return Ok(crate::mcp::ToolResult::json(&json!({
                "rows": rows,
                "columns": columns,
                "overlap_mm": overlap_mm,
                "design_mm": [round1(plan.bounds.width() / 10.0), round1(plan.bounds.height() / 10.0)],
                "tile_mm": [round1(tw / 10.0), round1(th / 10.0)],
                "hoop_mm": [hoop.w, hoop.h],
                "fits_hoop": fits_hoop,
                "tiles": tiles,
                "written": 0,
                "dry_run": true
            })));
        }
        let folder = match args.get("folder").and_then(Value::as_str) {
            Some(p) => self.agent_path(p)?,
            None => return Err("folder is required (or dry_run)".into()),
        };
        let out = split::write(
            &self.ed.design,
            &plan,
            format,
            &self.ed.doc.settings.export_options(),
            &folder,
            &stem,
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .map_err(|e| format!("{e:#}"))?;
        self.ws.status = trn!(
            "Exported {n} split file to {folder}",
            "Exported {n} split files to {folder}",
            n = out.written,
            folder = folder.display()
        );
        Ok(crate::mcp::ToolResult::json(&json!({
            "written": out.written,
            "skipped": out.skipped,
            "rows": rows,
            "columns": columns,
            "overlap_mm": overlap_mm,
            "format": format,
            "folder": folder.display().to_string(),
            "tile_mm": [round1(tw / 10.0), round1(th / 10.0)],
            "fits_hoop": fits_hoop,
            "files": out.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Action;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    fn harness() -> Harness<'static, Studio> {
        Harness::builder()
            .with_size(egui::Vec2::new(1400.0, 900.0))
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::with_file(None, None))
    }

    fn rect(s: &mut Studio, width_mm: f64, height_mm: f64) {
        s.ed.doc.name = "Rose".into();
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{width_mm}mm' height='{height_mm}mm' viewBox='0 0 {width_mm} {height_mm}'><rect width='{width_mm}' height='{height_mm}' fill='#c81e3c'/></svg>"
        );
        let r = s.run_tool("add_svg", &json!({ "svg": svg }));
        assert!(!r.is_error, "{r:?}");
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zigzag-split-window-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A 30 × 20 mm design on a 100 × 100 mm hoop.
    fn patch(s: &mut Studio) {
        rect(s, 30.0, 20.0);
    }

    #[test]
    fn the_window_splits_into_rows_and_columns_with_overlap() {
        let mut h = harness();
        h.run_steps(2);
        assert!(!h.state().action_enabled(Action::ExportSplit), "nothing to export yet");
        patch(h.state_mut());
        h.run_steps(2);
        assert!(h.state().action_enabled(Action::ExportSplit));
        h.state_mut().run_action(Action::ExportSplit);
        h.run_steps(2);
        {
            let w = h.state().split_window.as_ref().expect("open");
            assert_eq!((w.rows, w.columns, w.overlap_mm, w.format), (1, 1, 1.0, "pes"));
        }
        let dir = scratch("window");
        let folder = dir.join("Rose split");
        {
            let w = h.state_mut().split_window.as_mut().unwrap();
            w.rows = 2;
            w.columns = 2;
            w.overlap_mm = 5.0;
        }
        h.run_steps(1);
        // The caption and fit line describe the chosen grid.
        h.get_by_label_contains("Rows: 2 · Columns: 2");
        h.state_mut().split_folder_chosen(folder.clone());
        h.run_steps(1);
        let before = h.state().ed.doc.xml.clone();
        h.get_by_label("Export").click();
        for _ in 0..600 {
            if h.state().split_window.as_ref().unwrap().summary.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.run_steps(1);
        }
        let w = h.state().split_window.as_ref().unwrap();
        assert_eq!(w.summary.as_deref(), Some("Wrote 4 files"));
        for (r, c) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            let p = folder.join(format!("Rose_row{r}_col{c}.pes"));
            assert!(p.is_file(), "{}", p.display());
        }
        assert_eq!(h.state().ed.doc.xml, before, "the open design is left as it was");
        // A second look says those files are there and would be replaced.
        h.state_mut().split_window.as_mut().unwrap().summary = None;
        h.state_mut().split_window.as_mut().unwrap().forget_export();
        h.run_steps(1);
        assert_eq!(h.state().split_window.as_ref().unwrap().existing, 4);
        // Exporting again reports the replacements, then Close says so in the status.
        h.get_by_label("Export").click();
        for _ in 0..600 {
            if h.state().split_window.as_ref().unwrap().summary.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.run_steps(1);
        }
        assert_eq!(h.state().split_window.as_ref().unwrap().summary.as_deref(), Some("Wrote 4 files"));
        h.get_by_label("Close").click();
        h.run_steps(2);
        assert!(h.state().split_window.is_none());
        assert!(h.state().ws.status.contains("Wrote 4 files"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_window_previews_tiles_in_stitch_order_before_export() {
        let mut h = harness();
        h.run_steps(2);
        patch(h.state_mut());
        h.run_steps(2);
        h.state_mut().run_action(Action::ExportSplit);
        h.run_steps(2);
        let dir = scratch("preview");
        let folder = dir.join("Rose split");
        {
            let w = h.state().split_window.as_ref().unwrap();
            assert_eq!(w.previews.len(), 1);
            let p = &w.previews[0];
            assert_eq!((p.order, p.row, p.col), (1, 1, 1));
            assert_eq!(p.file, "Rose_row1_col1.pes");
            assert!(p.stitches > 0 && !p.colors.is_empty());
            assert!(!folder.exists(), "preview writing nothing before Export");
        }
        h.get_by_label_contains("Stitch order 1 of 1");
        {
            let w = h.state_mut().split_window.as_mut().unwrap();
            w.rows = 2;
            w.columns = 2;
            w.overlap_mm = 5.0;
        }
        h.state_mut().split_folder_chosen(folder.clone());
        h.run_steps(2);
        {
            let w = h.state().split_window.as_ref().unwrap();
            let order: Vec<_> = w.previews.iter().map(|p| (p.order, p.row, p.col, p.file.clone())).collect();
            assert_eq!(
                order,
                [
                    (1, 1, 1, "Rose_row1_col1.pes".to_string()),
                    (2, 1, 2, "Rose_row1_col2.pes".to_string()),
                    (3, 2, 1, "Rose_row2_col1.pes".to_string()),
                    (4, 2, 2, "Rose_row2_col2.pes".to_string()),
                ]
            );
            assert!(!folder.exists(), "preview writing nothing before Export");
        }
        {
            let w = h.state_mut().split_window.as_mut().unwrap();
            w.selected = 2;
        }
        h.run_steps(2);
        {
            let w = h.state().split_window.as_ref().unwrap();
            assert!(w.large_preview.is_some());
            assert_eq!(w.selected, 2);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uploading_the_split_folder_exports_dst_tiles_with_short_printer_names() {
        let mut s = Studio::with_file(None, None);
        patch(&mut s);
        let dir = scratch("upload-folder");
        let folder = dir.join("folder").join("xxx");
        s.open_split_window();
        {
            let w = s.split_window.as_mut().unwrap();
            assert_eq!(w.format, "pes", "the window opens with PES");
            w.rows = 2;
            w.columns = 2;
            w.overlap_mm = 5.0;
        }
        s.split_folder_chosen(folder.clone());
        let ctx = egui::Context::default();
        s.split_window.as_mut().unwrap().export(&ctx, true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            s.split_window.as_mut().unwrap().tick();
            if s.split_window.as_ref().unwrap().pending_upload.is_some() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the export did not finish");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let w = s.split_window.as_ref().unwrap();
        assert_eq!(w.format, "dst", "Top Wisdom printers take DST tiles");
        let files = w.pending_upload.as_ref().unwrap();
        let names: Vec<&str> = files.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["R1C1.dst", "R1C2.dst", "R2C1.dst", "R2C2.dst"]);
        for (path, _) in files {
            assert!(path.is_file(), "{}", path.display());
            assert!(
                path.file_name().unwrap().to_string_lossy().starts_with("Rose_row"),
                "the folder keeps the long tile names: {}",
                path.display()
            );
            assert_eq!(path.extension().unwrap(), "dst");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_upload_button_starts_the_export_for_the_printer() {
        let mut h = harness();
        h.run_steps(2);
        patch(h.state_mut());
        h.run_steps(2);
        h.state_mut().run_action(Action::ExportSplit);
        h.run_steps(2);
        let dir = scratch("upload-button");
        let folder = dir.join("folder").join("xxx");
        h.state_mut().split_folder_chosen(folder);
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Upload to Printer")
            .click();
        h.run_steps(1);
        let w = h.state().split_window.as_ref().expect("open");
        assert!(w.busy(), "the button starts the tile export");
        assert!(w.upload_after, "the export sends its files to the printer");
        h.state_mut().split_window = None;
        std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_large_design_defaults_to_a_grid_that_fits_the_hoop() {
        let mut s = Studio::with_file(None, None);
        // 200 × 90 mm on a 100 × 100 mm hoop with 1 mm overlap: three
        // columns of about 67.33 mm and one row.
        rect(&mut s, 200.0, 90.0);
        s.ed.doc.settings.set_hoop(Hoop::rect(100.0, 100.0), None);
        s.open_split_window();
        let w = s.split_window.as_ref().expect("open");
        assert_eq!((w.rows, w.columns, w.overlap_mm), (1, 3, 1.0));
        let p = w.plan().unwrap();
        let (tw, th) = p.tile_size();
        assert!(tw <= 1000.0 + 1e-6 && th <= 1000.0 + 1e-6, "fits the hoop: {tw} × {th}");
        assert!(tw > 660.0 && tw < 690.0, "about a third of the width plus overlap: {tw}");
        assert!(th > 850.0, "one row keeps its height: {th}");
        // A design that fits the hoop is one tile.
        let mut s = Studio::with_file(None, None);
        patch(&mut s);
        s.open_split_window();
        let w = s.split_window.as_ref().unwrap();
        assert_eq!((w.rows, w.columns), (1, 1));
    }

    #[test]
    fn the_window_exports_pdf_template_tiles_and_marks_next_starts() {
        let mut s = Studio::with_file(None, None);
        patch(&mut s);
        assert!(split_formats().any(|f| f == "pdf"), "PDF is offered in the Format list");
        s.open_split_window();
        {
            let w = s.split_window.as_mut().unwrap();
            assert_eq!(w.overlap_mm, 1.0);
            w.rows = 2;
            w.columns = 2;
            w.format = "pdf";
        }
        let dir = scratch("pdf");
        let folder = dir.join("Rose split");
        s.split_folder_chosen(folder.clone());
        let ctx = egui::Context::default();
        s.split_window.as_mut().unwrap().export(&ctx, false);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            s.split_window.as_mut().unwrap().tick();
            if s.split_window.as_ref().unwrap().summary.is_some() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the export did not finish");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let w = s.split_window.as_ref().unwrap();
        assert_eq!(w.summary.as_deref(), Some("Wrote 4 files"));
        let plan = w.plan().unwrap();
        let (tw, th) = plan.tile_size();
        let page_w = (tw / 10.0 + 20.0).max(100.0);
        let page_h = th / 10.0 + 36.0;
        let pdf_box = format!(
            "/MediaBox [0 0 {:.2} {:.2}]",
            page_w * 72.0 / 25.4,
            page_h * 72.0 / 25.4
        );
        for (r, c) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            let p = folder.join(format!("Rose_row{r}_col{c}.pdf"));
            assert!(p.is_file(), "{}", p.display());
            let bytes = std::fs::read(&p).unwrap();
            assert!(bytes.starts_with(b"%PDF-1.4"), "{}", p.display());
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains(&pdf_box), "{pdf_box} missing in {}", p.display());
            assert!(
                text.contains(&format!("Rose \\267 R{r}C{c}")),
                "{}",
                p.display()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_agent_splits_a_design_and_can_ask_first() {
        let mut s = Studio::with_file(None, None);
        patch(&mut s);
        let text = |r: &crate::mcp::ToolResult| {
            r.content
                .iter()
                .filter_map(|c| match c {
                    crate::mcp::Content::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .collect::<String>()
        };
        let r = s.run_tool("export_split", &json!({ "rows": 2, "columns": 3, "overlap_mm": 5.0, "dry_run": true }));
        assert!(!r.is_error && text(&r).contains("Rose_row1_col1.pes") && text(&r).contains("tile_mm"), "{}", text(&r));
        let r = s.run_tool("export_split", &json!({ "format": "pdf", "dry_run": true }));
        assert!(!r.is_error && text(&r).contains("Rose_row1_col1.pdf"), "{}", text(&r));
        let v: serde_json::Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["overlap_mm"], 1.0, "the agent's default overlap is 1 mm");
        let dir = scratch("agent");
        let pdf_dir = dir.join("Rose split pdf");
        let r = s.run_tool(
            "export_split",
            &json!({ "rows": 1, "columns": 2, "format": "pdf", "folder": pdf_dir.to_str().unwrap() }),
        );
        assert!(!r.is_error, "{}", text(&r));
        for c in 1..=2 {
            let p = pdf_dir.join(format!("Rose_row1_col{c}.pdf"));
            assert!(p.is_file(), "{}", p.display());
            assert!(std::fs::read(&p).unwrap().starts_with(b"%PDF-1.4"));
        }
        let folder = dir.join("Rose split");
        let r = s.run_tool(
            "export_split",
            &json!({ "rows": 2, "columns": 3, "overlap_mm": 5.0, "folder": folder.to_str().unwrap() }),
        );
        assert!(!r.is_error, "{}", text(&r));
        let v: serde_json::Value = serde_json::from_str(&text(&r)).unwrap();
        assert_eq!(v["written"], 6, "{}", text(&r));
        for r in 1..=2 {
            for c in 1..=3 {
                assert!(folder.join(format!("Rose_row{r}_col{c}.pes")).is_file(), "row {r} col {c}");
            }
        }
        let r = s.run_tool("export_split", &json!({ "folder": folder.to_str().unwrap(), "format": "bmp" }));
        assert!(r.is_error && text(&r).contains("format must be one of"), "{}", text(&r));
        assert!(text(&r).contains("pdf"), "{}", text(&r));
        let r = s.run_tool("export_split", &json!({ "dry_run": "true" }));
        assert!(r.is_error && text(&r).contains("`dry_run` must be true or false"), "{}", text(&r));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
