//! Splitting a large design across a grid of rows and columns (File › Export ›
//! Split Large Design…).
//!
//! The planned stitches are cut to each tile's rectangle: a run that crosses
//! a boundary becomes a run in each tile it enters, with a trim where it
//! enters again. Neighbouring tiles overlap, so the same stitches in the
//! overlap are written to both tiles: that gives some room to hoop and line
//! up the pieces, and the join is sewn twice.
//!
//! Each tile is shifted so the middle of its rectangle is the origin. That
//! keeps the tiles' positions relative to one another: when every tile is
//! hooped at its middle, the pattern lines up. Threads, stitch order and
//! trims between runs are kept as planned.
//!
//! Machine tiles also carry removable alignment stitches (2 mm each): one at
//! the tile's own top-left corner when the split has more than one tile, and
//! one at the top-left corner of each non-empty right or below neighbour.
//! Each stitch starts at that corner and runs into the tile, is sewn first in
//! the first thread color and is trimmed before the design. A mark is left
//! out if its tile is too small to hold the 2 mm stitch from that corner.
//!
//! With `pdf` as the extension, each tile is a to-scale template page: a
//! single-line border round the tile, the stitches in their thread colours,
//! and a square with an X on the previous tile where the next tile starts
//! (the top-left corner of the tile to its right or below).

use crate::design::{Block, Design, Run};
use crate::formats::ExportOptions;
use crate::formats::pdf::{self, Align, Mark, Sheet};
use crate::geom::{Bounds, P};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The most rows or columns a design can be split into.
pub const MAX_SIDE: usize = 20;

/// How a design is split: rows, columns, and the overlap between neighbours
/// in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    pub rows: usize,
    pub cols: usize,
    pub overlap_mm: f64,
}

/// One tile of a split design: its place in the grid and its rectangle in
/// the design's units (0.1 mm), before it is shifted to the origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// 0-based, from the top.
    pub row: usize,
    /// 0-based, from the left.
    pub col: usize,
    pub min: P,
    pub max: P,
}

impl Tile {
    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    /// The middle of the tile: where the origin of its own file goes.
    pub fn center(&self) -> P {
        P::new((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0)
    }
}

/// The whole split: the design's bounds and every tile in row-major order.
#[derive(Clone, Debug)]
pub struct Plan {
    pub bounds: Bounds,
    pub tiles: Vec<Tile>,
}

impl Plan {
    /// A tile's width and height, in design units (0.1 mm).
    pub fn tile_size(&self) -> (f64, f64) {
        self.tiles.first().map_or((0.0, 0.0), |t| (t.width(), t.height()))
    }

    /// The index of the tile at `row` and `col` in [`Plan::tiles`].
    fn index(&self, row: usize, col: usize) -> Option<usize> {
        self.tiles.iter().position(|t| t.row == row && t.col == col)
    }

    /// The tile at `row` and `col`, if it is part of this plan.
    fn tile(&self, row: usize, col: usize) -> Option<&Tile> {
        self.index(row, col).map(|i| &self.tiles[i])
    }
}

/// Which tiles of `plan` have stitches inside them (only those get a file).
fn filled_tiles(design: &Design, plan: &Plan) -> Vec<bool> {
    plan.tiles.iter().map(|t| tile_design(design, t).is_some()).collect()
}

/// What writing the tiles came to.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// Tile files written (not counting `.inf` companions).
    pub written: usize,
    /// Tiles with no stitches inside them; no file is made for those.
    pub skipped: usize,
    /// The tile files written, not including companions.
    pub files: Vec<PathBuf>,
    /// Stopped before every tile was written.
    pub stopped: bool,
}

/// A sensible default grid: the fewest rows and columns whose tiles fit the
/// hoop with the chosen overlap. At most [`MAX_SIDE`] of each.
pub fn default_grid(bounds: Bounds, hoop_mm: (f64, f64), overlap_mm: f64) -> (usize, usize) {
    if bounds.is_empty() {
        return (1, 1);
    }
    let side = |span_mm: f64, hoop_mm: f64| -> usize {
        if span_mm <= hoop_mm + 1e-9 {
            return 1;
        }
        let step = hoop_mm - overlap_mm;
        let n = if step > 1e-9 {
            ((span_mm - overlap_mm) / step).ceil()
        } else {
            (span_mm / hoop_mm.max(1.0)).ceil()
        };
        (n.max(1.0) as usize).min(MAX_SIDE)
    };
    (
        side(bounds.height() / 10.0, hoop_mm.1),
        side(bounds.width() / 10.0, hoop_mm.0),
    )
}

/// Work out the tile rectangles for a split of the planned design.
pub fn plan(design: &Design, split: Split) -> Result<Plan> {
    ensure!(
        (1..=MAX_SIDE).contains(&split.rows) && (1..=MAX_SIDE).contains(&split.cols),
        "rows and columns must be 1 to {MAX_SIDE}"
    );
    ensure!(
        split.overlap_mm.is_finite() && split.overlap_mm >= 0.0,
        "the overlap must be 0 mm or more"
    );
    let bounds = design.bounds();
    ensure!(!bounds.is_empty(), "there are no stitches to split");
    let (w, h) = (bounds.width(), bounds.height());
    let overlap = split.overlap_mm * 10.0;
    if split.cols > 1 {
        ensure!(w > 1e-6, "the design is too narrow to split into columns");
        ensure!(
            overlap < w - 1e-9,
            "the overlap ({} mm) must be less than the design's width ({} mm)",
            split.overlap_mm,
            w / 10.0
        );
    }
    if split.rows > 1 {
        ensure!(h > 1e-6, "the design is too short to split into rows");
        ensure!(
            overlap < h - 1e-9,
            "the overlap ({} mm) must be less than the design's height ({} mm)",
            split.overlap_mm,
            h / 10.0
        );
    }
    let tile_w = (w + (split.cols as f64 - 1.0) * overlap) / split.cols as f64;
    let tile_h = (h + (split.rows as f64 - 1.0) * overlap) / split.rows as f64;
    let pitch_x = tile_w - overlap;
    let pitch_y = tile_h - overlap;
    let mut tiles = Vec::with_capacity(split.rows * split.cols);
    for row in 0..split.rows {
        for col in 0..split.cols {
            let min = P::new(bounds.min.x + col as f64 * pitch_x, bounds.min.y + row as f64 * pitch_y);
            tiles.push(Tile {
                row,
                col,
                min,
                max: P::new(min.x + tile_w, min.y + tile_h),
            });
        }
    }
    Ok(Plan { bounds, tiles })
}

/// A machine file's name for one tile: row and column are 1-based, row 1 is
/// the top row and column 1 is the left column.
pub fn file_name(stem: &str, ext: &str, row: usize, col: usize) -> String {
    format!("{stem}_row{row}_col{col}.{ext}")
}

/// The tile's part of the design, shifted so the tile's middle is at the
/// origin. `None` when no stitch lies inside the tile.
pub fn tile_design(design: &Design, tile: &Tile) -> Option<Design> {
    let center = tile.center();
    let mut out = Design {
        name: design.name.clone(),
        ..Default::default()
    };
    for (bi, block) in design.blocks.iter().enumerate() {
        let mut runs = Vec::new();
        for run in &block.runs {
            for (k, piece) in clip_run(&run.pts, tile.min, tile.max).into_iter().enumerate() {
                let pts = piece.into_iter().map(|p| p - center).collect();
                runs.push(Run {
                    pts,
                    trim_before: if k == 0 { run.trim_before } else { true },
                });
            }
        }
        if !runs.is_empty() {
            let index = out.blocks.len();
            out.blocks.push(Block {
                color: block.color,
                runs,
            });
            if let Some(thread) = design.vp3_threads.get(&bi) {
                out.vp3_threads.insert(index, thread.clone());
            }
            if let Some(step) = design.applique_steps.get(&bi) {
                out.applique_steps.insert(index, *step);
            }
        }
    }
    (!out.blocks.is_empty()).then_some(out)
}

/// Write one file for each tile into `folder`, named [`file_name`]. `ext` is a
/// machine format, or `pdf` for a to-scale template page. Machine tiles get
/// the removable alignment stitches from [`add_alignment_marks`]. A tile with
/// no stitches is skipped. `progress` is called with (tiles done, tiles in all)
/// after each tile, and `stop` is checked before each tile.
pub fn write(
    design: &Design,
    plan: &Plan,
    ext: &str,
    opt: &ExportOptions,
    folder: &Path,
    stem: &str,
    stop: &AtomicBool,
    progress: &dyn Fn(usize, usize),
) -> Result<Outcome> {
    std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    ensure!(folder.is_dir(), "{} isn't a folder", folder.display());
    let total = plan.tiles.len();
    let filled = filled_tiles(design, plan);
    let mut out = Outcome::default();
    for tile in &plan.tiles {
        if stop.load(Ordering::Relaxed) {
            out.stopped = true;
            return Ok(out);
        }
        let Some(mut part) = tile_design(design, tile) else {
            out.skipped += 1;
            progress(out.written + out.skipped, total);
            continue;
        };
        let name = file_name(stem, ext, tile.row + 1, tile.col + 1);
        let path = folder.join(&name);
        if ext.eq_ignore_ascii_case("pdf") {
            let bytes = pdf::write(&tile_sheet(&part, plan, tile, stem, &filled));
            crate::safe_write::write(&path, &bytes)
                .with_context(|| format!("writing {}", path.display()))?;
            out.files.push(path);
        } else {
            add_alignment_marks(&mut part, plan, tile, &filled);
            let made = crate::formats::write_file_with(&part, ext, opt, &path)
                .with_context(|| format!("writing {}", path.display()))?;
            out.files.push(made.into_iter().next().unwrap_or(path));
        }
        out.written += 1;
        progress(out.written + out.skipped, total);
    }
    Ok(out)
}

/// Length of one machine alignment stitch, in millimetres.
const MARK_STITCH_MM: f64 = 2.0;

/// One straight alignment stitch from `at` along unit direction `dir`, if the
/// tile has room for its full [`MARK_STITCH_MM`] length. Keeping it wholly
/// inside the tile keeps tiles that fill their hoop valid.
fn mark_stitch(at: P, dir: P, room: f64) -> Option<Run> {
    let len = MARK_STITCH_MM * 10.0;
    (room + 1e-9 >= len).then(|| Run {
        pts: vec![at, at + dir * len],
        trim_before: true,
    })
}

/// Add removable alignment stitches to a machine tile: one at its own top-left
/// corner when the split has more than one tile (diagonal down-right), one at
/// the top-left corner of a non-empty right neighbour (vertical down), and one
/// at the top-left corner of a non-empty below neighbour (horizontal right).
/// Each starts at its corner and stays inside the tile. The stitches
/// go at the front of the first block (using its first thread color), with
/// trims between them, and the original first run trims after them.
fn add_alignment_marks(part: &mut Design, plan: &Plan, tile: &Tile, filled: &[bool]) {
    let filled_at = |row: usize, col: usize| plan.index(row, col).is_some_and(|i| filled[i]);
    let center = tile.center();
    let diag = std::f64::consts::FRAC_1_SQRT_2;
    let mut marks = Vec::new();
    if plan.tiles.len() > 1
        && let Some(mark) = mark_stitch(
            tile.min - center,
            P::new(diag, diag),
            tile.width().min(tile.height()) / diag,
        )
    {
        marks.push(mark);
    }
    if let Some(next) = plan.tile(tile.row, tile.col + 1)
        && filled_at(next.row, next.col)
        && let Some(mark) = mark_stitch(next.min - center, P::new(0.0, 1.0), tile.height())
    {
        marks.push(mark);
    }
    if let Some(next) = plan.tile(tile.row + 1, tile.col)
        && filled_at(next.row, next.col)
        && let Some(mark) = mark_stitch(next.min - center, P::new(1.0, 0.0), tile.width())
    {
        marks.push(mark);
    }
    let Some(block) = part.blocks.first_mut() else {
        return;
    };
    if marks.is_empty() {
        return;
    }
    if let Some(first) = block.runs.first_mut() {
        first.trim_before = true;
    }
    marks.append(&mut block.runs);
    block.runs = marks;
}

/// The part of a run inside the rectangle `min`–`max`, as one or more runs.
/// A run with one point (a dot) is kept whole when it lies inside.
fn clip_run(pts: &[P], min: P, max: P) -> Vec<Vec<P>> {
    const EPS: f64 = 1e-9;
    if pts.is_empty() {
        return Vec::new();
    }
    if pts.len() == 1 {
        let p = pts[0];
        return (p.x >= min.x - EPS && p.x <= max.x + EPS && p.y >= min.y - EPS && p.y <= max.y + EPS)
            .then(|| vec![vec![p]])
            .unwrap_or_default();
    }
    /// Finish the run being built, if it has a stitch in it.
    fn close(cur: &mut Option<Vec<P>>, out: &mut Vec<Vec<P>>) {
        if let Some(run) = cur.take()
            && run.len() >= 2
            && run.iter().any(|&p| p.dist(run[0]) > 1e-9)
        {
            out.push(run);
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Vec<P>> = None;
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some((t0, t1)) = clip_segment(a, b, min, max) else {
            close(&mut cur, &mut out);
            continue;
        };
        let at = |t: f64| {
            let p = a.lerp(b, t);
            P::new(p.x.clamp(min.x, max.x), p.y.clamp(min.y, max.y))
        };
        let (p0, p1) = (at(t0), at(t1));
        if t0 > EPS {
            // It entered from outside: the thread was cut before this piece.
            close(&mut cur, &mut out);
        }
        let connected = cur.as_ref().and_then(|r| r.last()).is_some_and(|&q| q.dist(p0) <= 1e-7);
        if !connected {
            close(&mut cur, &mut out);
            cur = Some(vec![p0]);
        }
        let run = cur.as_mut().unwrap();
        if run.last().is_none_or(|&q| q.dist(p1) > 1e-9) {
            run.push(p1);
        }
        if t1 < 1.0 - EPS {
            // It left the rectangle: a run that comes back starts afresh.
            close(&mut cur, &mut out);
        }
    }
    close(&mut cur, &mut out);
    out
}

/// Liang–Barsky: the part of the segment `a`–`b` inside the rectangle, as
/// fractions `t0`–`t1` along it. `None` when it doesn't touch the rectangle.
fn clip_segment(a: P, b: P, min: P, max: P) -> Option<(f64, f64)> {
    const EPS: f64 = 1e-12;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - min.x),
        (dx, max.x - a.x),
        (-dy, a.y - min.y),
        (dy, max.y - a.y),
    ] {
        if p.abs() < EPS {
            if q < -EPS {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 + EPS {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 - EPS {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    if t0 > t1 + EPS {
        return None;
    }
    Some((t0.clamp(0.0, 1.0), t1.clamp(0.0, 1.0)))
}

/// Space around the tile on a PDF template page (mm).
const PDF_MARGIN_MM: f64 = 10.0;
/// Room above and below the tile for the header and footer (mm).
const PDF_BAND_MM: f64 = 8.0;
/// The narrowest PDF page, so the header and footer stay readable (mm).
const PDF_MIN_WIDTH_MM: f64 = 100.0;
/// Width of the border round the tile (mm).
const PDF_BORDER_MM: f64 = 0.3;
/// Width of a stitch line on the template (mm).
const PDF_STITCH_MM: f64 = 0.4;
/// Half the side of the square that marks the next tile's start (mm).
const PDF_MARK_HALF_MM: f64 = 3.0;
/// Width of the square and its X (mm).
const PDF_MARK_MM: f64 = 0.25;
/// Header and footer text size (pt).
const PDF_TEXT_PT: f64 = 9.0;

/// A length in millimetres for the page's header, to 0.01 mm.
fn mm_label(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        let s = format!("{r:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A header or footer line, centred, shrunk if it is wider than the room.
fn pdf_caption(text: &str, x: f64, y: f64, room: f64) -> Mark {
    let width = pdf::text_width_mm(text, PDF_TEXT_PT).max(1e-9);
    let size_pt = PDF_TEXT_PT.min(PDF_TEXT_PT * room / width);
    Mark::Text { at: P::new(x, y), size_pt, align: Align::Center, text: text.to_string() }
}

/// The square with an X that marks the next tile's starting point at `c`.
fn next_start_marks(c: P) -> [Mark; 3] {
    let h = PDF_MARK_HALF_MM;
    let corners = [
        c + P::new(-h, -h),
        c + P::new(h, -h),
        c + P::new(h, h),
        c + P::new(-h, h),
    ];
    let line = |pts: Vec<P>, closed: bool| Mark::Line {
        pts,
        closed,
        width_mm: PDF_MARK_MM,
        rgb: [0, 0, 0],
        dash_mm: None,
    };
    [
        line(corners.to_vec(), true),
        line(vec![corners[0], corners[2]], false),
        line(vec![corners[1], corners[3]], false),
    ]
}

/// The to-scale template page for one tile: custom page size, so a print at
/// actual size has the tile's real dimensions. Stitches are mapped at
/// 0.1 mm per design unit; the tile's middle is the page's drawing center.
/// `filled` says which tiles have stitches, to leave out marks for an empty
/// neighbour (no file is written for a tile with no stitches).
fn tile_sheet(part: &Design, plan: &Plan, tile: &Tile, stem: &str, filled: &[bool]) -> Sheet {
    let tw = tile.width() / 10.0;
    let th = tile.height() / 10.0;
    let width_mm = (tw + 2.0 * PDF_MARGIN_MM).max(PDF_MIN_WIDTH_MM);
    let height_mm = th + 2.0 * (PDF_MARGIN_MM + PDF_BAND_MM);
    let left = (width_mm - tw) / 2.0;
    let top = PDF_MARGIN_MM + PDF_BAND_MM;
    let middle = P::new(left + tw / 2.0, top + th / 2.0);
    let on_page = |p: P| middle + P::new(p.x / 10.0, p.y / 10.0);
    let mut marks = Vec::new();
    for block in &part.blocks {
        for run in &block.runs {
            if run.pts.len() == 1 {
                let c = on_page(run.pts[0]);
                let r = PDF_STITCH_MM / 2.0;
                let ring = (0..=12)
                    .map(|i| {
                        let a = std::f64::consts::TAU * i as f64 / 12.0;
                        c + P::new(a.cos(), a.sin()) * r
                    })
                    .collect();
                marks.push(Mark::Fill { rings: vec![ring], rgb: block.color });
            } else if !run.pts.is_empty() {
                marks.push(Mark::Line {
                    pts: run.pts.iter().map(|&p| on_page(p)).collect(),
                    closed: false,
                    width_mm: PDF_STITCH_MM,
                    rgb: block.color,
                    dash_mm: None,
                });
            }
        }
    }
    let lo = P::new(left, top);
    let hi = P::new(left + tw, top + th);
    marks.push(Mark::Line {
        pts: vec![lo, P::new(hi.x, lo.y), hi, P::new(lo.x, hi.y)],
        closed: true,
        width_mm: PDF_BORDER_MM,
        rgb: [0, 0, 0],
        dash_mm: None,
    });
    // A square with an X centred on the next tile's starting point, drawn on
    // this tile. The next tile's top-left corner lies in the overlap strip.
    // Only a neighbour that gets a file is marked.
    for (row, col) in [(tile.row, tile.col + 1), (tile.row + 1, tile.col)] {
        let Some(index) = plan.index(row, col) else {
            continue;
        };
        if !filled[index] {
            continue;
        }
        let next = &plan.tiles[index];
        let local = next.min - tile.center();
        let c = middle + P::new(local.x / 10.0, local.y / 10.0);
        marks.extend(next_start_marks(c));
    }
    let title = format!(
        "{stem} · R{}C{} · {} × {} mm",
        tile.row + 1,
        tile.col + 1,
        mm_label(tw),
        mm_label(th)
    );
    let footer = "Print at actual size (100%). Measure the border to check the scale.";
    let room = width_mm - 2.0 * PDF_MARGIN_MM;
    marks.push(pdf_caption(&title, width_mm / 2.0, PDF_MARGIN_MM + 3.0, room));
    marks.push(pdf_caption(footer, width_mm / 2.0, height_mm - PDF_MARGIN_MM - 0.8, room));
    Sheet { width_mm, height_mm, marks }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::read::read_stitch_file;

    fn two_colour_design() -> Design {
        Design {
            name: "Rose".into(),
            blocks: vec![
                Block {
                    color: [200, 0, 0],
                    runs: vec![Run {
                        pts: vec![P::new(-100.0, 0.0), P::new(100.0, 0.0)],
                        trim_before: false,
                    }],
                },
                Block {
                    color: [0, 0, 200],
                    runs: vec![Run {
                        pts: vec![
                            P::new(-90.0, -40.0),
                            P::new(-90.0, 50.0),
                            P::new(90.0, 50.0),
                            P::new(90.0, -40.0),
                        ],
                        trim_before: true,
                    }],
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn tiles_overlap_and_cover_the_whole_design() {
        let d = two_colour_design();
        let p = plan(
            &d,
            Split {
                rows: 2,
                cols: 2,
                overlap_mm: 2.0,
            },
        )
        .unwrap();
        assert_eq!(p.tiles.len(), 4);
        let (tw, th) = p.tile_size();
        assert!((tw - 110.0).abs() < 1e-9 && (th - 55.0).abs() < 1e-9);
        // Neighbours share 20 units (2 mm) on both axes, and the outer
        // edges reach the design's bounds.
        let at = |r: usize, c: usize| -> Tile { p.tiles[r * 2 + c] };
        assert!((at(0, 0).max.x - at(0, 1).min.x - 20.0).abs() < 1e-9);
        assert!((at(0, 0).max.y - at(1, 0).min.y - 20.0).abs() < 1e-9);
        assert!((at(0, 0).min.x - p.bounds.min.x).abs() < 1e-9);
        assert!((at(1, 1).max.x - p.bounds.max.x).abs() < 1e-9);
        assert!((at(1, 1).max.y - p.bounds.max.y).abs() < 1e-9);
        for t in &p.tiles {
            assert!(t.min.x >= p.bounds.min.x - 1e-9 && t.max.x <= p.bounds.max.x + 1e-9);
            assert!(t.min.y >= p.bounds.min.y - 1e-9 && t.max.y <= p.bounds.max.y + 1e-9);
        }
    }

    #[test]
    fn each_tile_keeps_its_place_colours_and_trims() {
        let mut d = two_colour_design();
        d.blocks.push(Block {
            color: [0, 180, 0],
            runs: vec![Run {
                pts: vec![P::new(-95.0, -35.0), P::new(-80.0, -35.0)],
                trim_before: false,
            }],
        });
        let p = plan(
            &d,
            Split {
                rows: 2,
                cols: 2,
                overlap_mm: 2.0,
            },
        )
        .unwrap();
        let at = |r: usize, c: usize| tile_design(&d, &p.tiles[r * 2 + c]).unwrap();
        for r in 0..2 {
            for c in 0..2 {
                let t = at(r, c);
                assert_eq!(t.blocks[0].color, [200, 0, 0]);
                let red = &t.blocks[0].runs[0];
                assert_eq!(red.pts.len(), 2);
                let len = red.pts[0].dist(red.pts[1]);
                assert!((len - 110.0).abs() < 1e-6, "the red line fills the tile: {len}");
                // Centred on the tile's middle, not the stitches' own box.
                let mid = P::new(
                    (red.pts[0].x + red.pts[1].x) / 2.0,
                    (red.pts[0].y + red.pts[1].y) / 2.0,
                );
                assert!(mid.x.abs() < 1e-6);
                let tile_center = p.tiles[r * 2 + c].center();
                assert!((mid.y + tile_center.y).abs() < 1e-6, "the line stays at its place in the tile");
                // Nothing reaches past the tile's half-size.
                let b = t.bounds();
                assert!(b.min.x >= -55.0 - 1e-6 && b.max.x <= 55.0 + 1e-6);
                assert!(b.min.y >= -27.5 - 1e-6 && b.max.y <= 27.5 + 1e-6);
            }
        }
        // The blue U runs through all four tiles; the green line is only in
        // the top-left one, and the other tiles leave its block out.
        assert_eq!(at(0, 0).blocks.len(), 3);
        assert_eq!(at(0, 1).blocks.len(), 2);
        assert_eq!(at(1, 0).blocks.len(), 2);
        assert_eq!(at(1, 1).blocks.len(), 2);
        assert_eq!(at(0, 0).blocks[2].color, [0, 180, 0]);
        assert!(at(0, 1).blocks.iter().all(|b| b.color != [0, 180, 0]));
        assert!(at(1, 0).blocks.iter().all(|b| b.color != [0, 180, 0]));
        assert!(at(1, 1).blocks.iter().all(|b| b.color != [0, 180, 0]));
        // A blue block that was trimmed from its first thread keeps that.
        assert!(at(0, 0).blocks[1].runs[0].trim_before);
        assert!(at(1, 0).blocks[1].runs[0].trim_before);
        // The top-right tile has only the U's right side there.
        assert_eq!(at(0, 1).blocks[1].runs.len(), 1);
        assert_eq!(at(0, 1).blocks[1].runs[0].pts.len(), 2);
        // The U's bottom right tile has one run: bottom then up the side.
        let blue = &at(1, 1).blocks[1].runs;
        assert_eq!(blue.len(), 1);
        assert_eq!(blue[0].pts.len(), 3);
    }

    #[test]
    fn a_run_that_leaves_and_comes_back_is_cut_and_trimmed() {
        let d = Design {
            name: "Back".into(),
            blocks: vec![Block {
                color: [0, 0, 0],
                runs: vec![Run {
                    pts: vec![
                        P::new(0.0, 0.0),
                        P::new(50.0, 0.0),
                        P::new(50.0, 5.0),
                        P::new(0.0, 5.0),
                    ],
                    trim_before: false,
                }],
            }],
            ..Default::default()
        };
        let tile = Tile {
            row: 0,
            col: 0,
            min: P::new(-10.0, -10.0),
            max: P::new(10.0, 10.0),
        };
        let t = tile_design(&d, &tile).unwrap();
        let runs = &t.blocks[0].runs;
        assert_eq!(runs.len(), 2);
        assert!(!runs[0].trim_before, "the first piece keeps the original start");
        assert!(runs[1].trim_before, "the piece after leaving is trimmed");
        assert_eq!(runs[0].pts, vec![P::new(0.0, 0.0), P::new(10.0, 0.0)]);
        assert_eq!(runs[1].pts, vec![P::new(10.0, 5.0), P::new(0.0, 5.0)]);
        // A dot inside is kept; a tile with no stitches gives None.
        let dot = Design {
            blocks: vec![Block {
                color: [0, 0, 0],
                runs: vec![Run {
                    pts: vec![P::new(1.0, 2.0)],
                    trim_before: false,
                }],
            }],
            ..Default::default()
        };
        let t = tile_design(&dot, &tile).unwrap();
        assert_eq!(t.blocks[0].runs[0].pts, vec![P::new(1.0, 2.0)]);
        let tile2 = Tile {
            row: 0,
            col: 1,
            min: P::new(20.0, 20.0),
            max: P::new(40.0, 40.0),
        };
        assert!(tile_design(&dot, &tile2).is_none());
    }

    #[test]
    fn overlap_and_grid_limits_are_checked() {
        let d = two_colour_design();
        let bad = |rows, cols, overlap_mm| plan(&d, Split { rows, cols, overlap_mm }).unwrap_err().to_string();
        assert!(bad(0, 1, 0.0).contains("1 to 20"));
        assert!(bad(1, 21, 0.0).contains("1 to 20"));
        assert!(bad(1, 2, -1.0).contains("0 mm or more"));
        assert!(bad(1, 2, 20.0).contains("less than the design's width"));
        assert!(bad(2, 1, 9.0).contains("less than the design's height"));
        assert!(plan(&Design::default(), Split { rows: 1, cols: 1, overlap_mm: 0.0 }).is_err());
        // One row or column ignores the overlap and covers the bounds.
        let one = plan(&d, Split { rows: 1, cols: 1, overlap_mm: 50.0 }).unwrap();
        assert_eq!(one.tiles.len(), 1);
        assert!((one.tiles[0].width() - 200.0).abs() < 1e-9);
        assert!((one.tiles[0].height() - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_default_grid_fits_the_hoop() {
        let d = two_colour_design();
        let (rows, cols) = default_grid(d.bounds(), (10.0, 10.0), 2.0);
        // 20 mm wide in 10 mm with 2 mm overlap: 3 columns of 8 mm.
        assert_eq!((rows, cols), (1, 3));
        let p = plan(&d, Split { rows, cols, overlap_mm: 2.0 }).unwrap();
        assert!(p.tile_size().0 <= 100.0 + 1e-9 && p.tile_size().1 <= 100.0 + 1e-9);
        assert_eq!(default_grid(d.bounds(), (100.0, 100.0), 2.0), (1, 1));
        assert_eq!(default_grid(Bounds::empty(), (100.0, 100.0), 2.0), (1, 1));
        let mut wide = Bounds::empty();
        wide.add(P::new(0.0, 0.0));
        wide.add(P::new(9000.0, 10.0));
        assert!(default_grid(wide, (10.0, 10.0), 1.0).1 <= MAX_SIDE);
    }

    #[test]
    fn writing_makes_one_valid_file_for_each_nonempty_tile() {
        let d = two_colour_design();
        let p = plan(
            &d,
            Split {
                rows: 2,
                cols: 2,
                overlap_mm: 2.0,
            },
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("zigzag-split-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir);
        let stop = AtomicBool::new(false);
        let calls = std::cell::RefCell::new(Vec::new());
        let out = write(
            &d,
            &p,
            "pes",
            &ExportOptions::default(),
            &dir,
            "Rose",
            &stop,
            &|done, total| calls.borrow_mut().push((done, total)),
        )
        .unwrap();
        assert_eq!((out.written, out.skipped), (4, 0));
        assert!(!out.stopped);
        assert_eq!(*calls.borrow(), vec![(1, 4), (2, 4), (3, 4), (4, 4)]);
        assert_eq!(out.files.len(), 4);
        for (r, c, marks) in [(1, 1, 3), (1, 2, 2), (2, 1, 2), (2, 2, 1)] {
            let name = file_name("Rose", "pes", r, c);
            let path = dir.join(&name);
            assert!(path.is_file(), "{name}");
            let bytes = std::fs::read(&path).unwrap();
            let read = read_stitch_file(&bytes, "pes").unwrap();
            assert!(!read.blocks.is_empty(), "{name} has stitches");
            // Each mark is a separate run at the front of the first block,
            // with a trim before it, and the design run is trimmed after the
            // last mark. The red line is one run in every tile.
            let first = &read.blocks[0];
            assert_eq!(first.runs.len(), marks + 1, "{name}: {marks} marks and the red line");
            assert!(!first.trims[0], "{name}: first mark starts without a trim");
            assert!(first.trims[1..].iter().all(|&trim| trim), "{name}: marks and design are trimmed");
        }
        // Stopping first leaves every tile unwritten.
        stop.store(true, Ordering::Relaxed);
        let dir2 = std::env::temp_dir().join(format!("zigzag-split-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir2);
        let out = write(&d, &p, "pes", &ExportOptions::default(), &dir2, "Rose", &stop, &|_, _| {}).unwrap();
        assert_eq!(out.written, 0);
        assert!(out.stopped);
        assert!(out.files.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn machine_tiles_get_removable_alignment_stitches_at_shared_corners() {
        let d = two_colour_design();
        let p = plan(&d, Split { rows: 2, cols: 2, overlap_mm: 1.0 }).unwrap();
        let filled = filled_tiles(&d, &p);
        let len = MARK_STITCH_MM * 10.0;
        let diag = std::f64::consts::FRAC_1_SQRT_2;
        let at = |r: usize, c: usize| -> Tile { p.tiles[r * 2 + c] };
        let mut total_marks = 0;
        for (r, c) in [(0usize, 0usize), (0, 1), (1, 0), (1, 1)] {
            let tile = at(r, c);
            let before = tile_design(&d, &tile).unwrap();
            let original_runs = before.blocks[0].runs.clone();
            let blocks_before = before.blocks.len();
            let color_before = before.blocks[0].color;
            let mut part = before;
            add_alignment_marks(&mut part, &p, &tile, &filled);
            let center = tile.center();
            let (tw, th) = (tile.width() / 2.0, tile.height() / 2.0);
            let mut expected = Vec::new();
            // Every tile of a split has its own top-left corner mark.
            let from = tile.min - center;
            expected.push((from, from + P::new(diag, diag) * len));
            if c == 0 {
                let next = at(r, c + 1);
                let from = next.min - center;
                expected.push((from, from + P::new(0.0, 1.0) * len));
            }
            if r == 0 {
                let next = at(r + 1, c);
                let from = next.min - center;
                expected.push((from, from + P::new(1.0, 0.0) * len));
            }
            assert_eq!(part.blocks.len(), blocks_before);
            assert_eq!(part.blocks[0].color, color_before);
            let marks = &part.blocks[0].runs[..expected.len()];
            for (mark, (from, to)) in marks.iter().zip(&expected) {
                assert!(mark.trim_before, "each mark is sewn as its own removable stitch");
                assert_eq!(mark.pts.len(), 2);
                assert!(mark.pts[0].dist(*from) < 1e-6, "{:?} vs {:?}", mark.pts[0], from);
                assert!(mark.pts[1].dist(*to) < 1e-6, "{:?} vs {:?}", mark.pts[1], to);
                assert!((mark.pts[0].dist(mark.pts[1]) - len).abs() < 1e-6);
                for &pt in &mark.pts {
                    assert!(
                        pt.x >= -tw - 1e-6 && pt.x <= tw + 1e-6 && pt.y >= -th - 1e-6 && pt.y <= th + 1e-6,
                        "the mark stays inside the tile: {pt:?}"
                    );
                }
            }
            let rest = &part.blocks[0].runs[expected.len()..];
            assert_eq!(rest.len(), original_runs.len());
            assert!(rest[0].trim_before, "the design is trimmed from the last mark");
            assert_eq!(rest[0].pts, original_runs[0].pts);
            for (got, want) in rest.iter().zip(&original_runs).skip(1) {
                assert_eq!(got.pts, want.pts);
                assert_eq!(got.trim_before, want.trim_before);
            }
            total_marks += expected.len();
        }
        assert_eq!(total_marks, 8);
    }

    #[test]
    fn machine_alignment_marks_keep_the_own_corner_and_skip_empty_neighbours() {
        let d = Design {
            name: "Dots".into(),
            blocks: vec![Block {
                color: [0, 120, 0],
                runs: vec![
                    Run { pts: vec![P::new(-100.0, -100.0)], trim_before: false },
                    Run { pts: vec![P::new(100.0, 100.0)], trim_before: false },
                ],
            }],
            ..Default::default()
        };
        let p = plan(&d, Split { rows: 2, cols: 2, overlap_mm: 0.5 }).unwrap();
        let filled = filled_tiles(&d, &p);
        assert_eq!(filled, vec![true, false, false, true]);
        for index in [0usize, 3] {
            let tile = p.tiles[index];
            let before = tile_design(&d, &tile).unwrap();
            let original = before.blocks[0].runs.clone();
            let mut part = before;
            add_alignment_marks(&mut part, &p, &tile, &filled);
            // Only the tile's own top-left mark: both edge neighbours are
            // empty, and no file is made for them.
            assert_eq!(part.blocks[0].runs.len(), original.len() + 1);
            let mark = &part.blocks[0].runs[0];
            assert_eq!(mark.pts[0], tile.min - tile.center());
            assert!((mark.pts[0].dist(mark.pts[1]) - MARK_STITCH_MM * 10.0).abs() < 1e-6);
            let rest = &part.blocks[0].runs[1..];
            assert!(rest[0].trim_before);
            for (got, want) in rest.iter().zip(&original) {
                assert_eq!(got.pts, want.pts);
            }
            for (got, want) in rest.iter().zip(&original).skip(1) {
                assert_eq!(got.trim_before, want.trim_before);
            }
        }
        // A single-tile split has no alignment marks at all.
        let single = plan(&d, Split { rows: 1, cols: 1, overlap_mm: 0.0 }).unwrap();
        let tile = single.tiles[0];
        let before = tile_design(&d, &tile).unwrap();
        let original = before.blocks[0].runs.clone();
        let mut part = before;
        let filled = filled_tiles(&d, &single);
        add_alignment_marks(&mut part, &single, &tile, &filled);
        assert_eq!(part.blocks[0].runs.len(), original.len());
        for (got, want) in part.blocks[0].runs.iter().zip(&original) {
            assert_eq!(got.pts, want.pts);
            assert_eq!(got.trim_before, want.trim_before);
        }
    }

    #[test]
    fn alignment_marks_are_left_out_when_a_tile_is_too_small() {
        let at = P::new(0.0, 0.0);
        let right = P::new(1.0, 0.0);
        assert!(mark_stitch(at, right, MARK_STITCH_MM * 10.0 - 0.1).is_none());
        let mark = mark_stitch(at, right, MARK_STITCH_MM * 10.0).unwrap();
        assert_eq!(mark.pts, vec![at, P::new(MARK_STITCH_MM * 10.0, 0.0)]);
    }

    #[test]
    fn pdf_tiles_are_to_scale_with_borders_and_next_start_marks() {
        let d = two_colour_design();
        let p = plan(
            &d,
            Split {
                rows: 2,
                cols: 2,
                overlap_mm: 1.0,
            },
        )
        .unwrap();
        let (tw, th) = (p.tile_size().0 / 10.0, p.tile_size().1 / 10.0);
        assert!(p.tile_size().0 <= 110.0, "tile fits with 1 mm overlap");
        let mut checked = 0;
        let filled = filled_tiles(&d, &p);
        for tile in &p.tiles {
            let tile = *tile;
            let part = tile_design(&d, &tile).unwrap();
            let sheet = tile_sheet(&part, &p, &tile, "Rose", &filled);
            let width = (tw + 20.0).max(100.0);
            assert!((sheet.width_mm - width).abs() < 1e-9);
            assert!((sheet.height_mm - (th + 36.0)).abs() < 1e-9);
            let left = (width - tw) / 2.0;
            let top = 18.0;
            // The page's custom size keeps 1:1 scale: check the MediaBox.
            let bytes = pdf::write(&sheet);
            assert!(bytes.starts_with(b"%PDF-1.4"));
            let text = String::from_utf8_lossy(&bytes);
            let box_text = format!(
                "/MediaBox [0 0 {:.2} {:.2}]",
                sheet.width_mm * 72.0 / 25.4,
                sheet.height_mm * 72.0 / 25.4
            );
            assert!(text.contains(&box_text), "{box_text} missing");
            assert!(
                text.contains(&format!("Rose \\267 R{}C{}", tile.row + 1, tile.col + 1)),
                "{text}"
            );
            // One single-line border round the tile.
            let borders: Vec<_> = sheet
                .marks
                .iter()
                .filter_map(|m| match m {
                    Mark::Line { pts, closed, width_mm, rgb, .. }
                        if *closed && pts.len() == 4 && (*width_mm - PDF_BORDER_MM).abs() < 1e-9 && *rgb == [0, 0, 0] =>
                    {
                        Some(pts)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(borders.len(), 1, "R{}C{}", tile.row + 1, tile.col + 1);
            let mut b = Bounds::empty();
            borders[0].iter().for_each(|&q| b.add(q));
            assert!((b.min.x - left).abs() < 1e-9 && (b.max.x - (left + tw)).abs() < 1e-9);
            assert!((b.min.y - top).abs() < 1e-9 && (b.max.y - (top + th)).abs() < 1e-9);
            // Stitches are mapped at 0.1 mm per unit in the tile's thread colors.
            let red = sheet
                .marks
                .iter()
                .find_map(|m| match m {
                    Mark::Line { pts, width_mm, rgb, .. }
                        if (*width_mm - PDF_STITCH_MM).abs() < 1e-9 && *rgb == [200, 0, 0] =>
                    {
                        Some(pts)
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(red.len(), 2);
            let mid_y = top + th / 2.0 + (0.0 - tile.center().y) / 10.0;
            assert!((red[0].y - mid_y).abs() < 1e-9 && (red[1].y - mid_y).abs() < 1e-9);
            // Next-start markers are independently expected in the overlap
            // strips: right neighbour's top-left is the overlap mm inside the
            // right border on the top border; below neighbour's is the overlap
            // mm above the bottom border on the left border.
            let mut expected = Vec::new();
            if tile.col == 0 {
                expected.push(P::new(left + tw - 1.0, top));
            }
            if tile.row == 0 {
                expected.push(P::new(left, top + th - 1.0));
            }
            let mut squares = Vec::new();
            let mut diagonals = 0;
            let mut marker_lines = 0;
            for m in &sheet.marks {
                if let Mark::Line { pts, closed, width_mm, rgb, .. } = m
                    && (*width_mm - PDF_MARK_MM).abs() < 1e-9
                    && *rgb == [0, 0, 0]
                {
                    marker_lines += 1;
                    if *closed {
                        assert_eq!(pts.len(), 4);
                        let min_x = pts.iter().map(|q| q.x).fold(f64::MAX, f64::min);
                        let max_x = pts.iter().map(|q| q.x).fold(f64::MIN, f64::max);
                        let min_y = pts.iter().map(|q| q.y).fold(f64::MAX, f64::min);
                        let max_y = pts.iter().map(|q| q.y).fold(f64::MIN, f64::max);
                        assert!((max_x - min_x - 2.0 * PDF_MARK_HALF_MM).abs() < 1e-9);
                        assert!((max_y - min_y - 2.0 * PDF_MARK_HALF_MM).abs() < 1e-9);
                        let c = P::new(
                            pts.iter().map(|q| q.x).sum::<f64>() / 4.0,
                            pts.iter().map(|q| q.y).sum::<f64>() / 4.0,
                        );
                        squares.push(c);
                    } else {
                        assert_eq!(pts.len(), 2);
                        diagonals += 1;
                    }
                }
            }
            assert_eq!(squares.len(), expected.len());
            assert_eq!(diagonals, expected.len() * 2);
            assert_eq!(marker_lines, expected.len() * 3);
            for (got, want) in squares.iter().zip(&expected) {
                assert!((got.x - want.x).abs() < 1e-9 && (got.y - want.y).abs() < 1e-9, "{got:?} vs {want:?}");
            }
            checked += 1;
        }
        assert_eq!(checked, 4);
        // The last tile has no right or below neighbour, so it has no next-start mark.
        let last = *p.tiles.last().unwrap();
        let sheet = tile_sheet(&tile_design(&d, &last).unwrap(), &p, &last, "Rose", &filled);
        assert!(sheet
            .marks
            .iter()
            .all(|m| !matches!(m, Mark::Line { width_mm, .. } if (*width_mm - PDF_MARK_MM).abs() < 1e-9)));
    }

    #[test]
    fn writing_pdf_makes_one_template_page_for_each_nonempty_tile() {
        let d = two_colour_design();
        let p = plan(&d, Split { rows: 2, cols: 2, overlap_mm: 1.0 }).unwrap();
        let dir = std::env::temp_dir().join(format!("zigzag-split-pdf-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir);
        let stop = AtomicBool::new(false);
        let out = write(&d, &p, "pdf", &ExportOptions::default(), &dir, "Rose", &stop, &|_, _| {}).unwrap();
        assert_eq!((out.written, out.skipped), (4, 0));
        assert_eq!(out.files.len(), 4);
        for (r, c) in [(1, 1), (1, 2), (2, 1), (2, 2)] {
            let path = dir.join(file_name("Rose", "pdf", r, c));
            assert!(path.is_file(), "{}", path.display());
            let bytes = std::fs::read(&path).unwrap();
            assert!(bytes.starts_with(b"%PDF-1.4"), "{}", path.display());
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("Print at actual size"), "{}", path.display());
            assert!(text.contains("Measure the border to check the scale."), "{}", path.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_skips_empty_tiles_and_draws_dots() {
        let d = Design {
            name: "Dots".into(),
            blocks: vec![Block {
                color: [0, 120, 0],
                runs: vec![
                    Run { pts: vec![P::new(-100.0, -100.0)], trim_before: false },
                    Run { pts: vec![P::new(100.0, 100.0)], trim_before: false },
                ],
            }],
            ..Default::default()
        };
        let p = plan(&d, Split { rows: 2, cols: 2, overlap_mm: 0.5 }).unwrap();
        let dir = std::env::temp_dir().join(format!("zigzag-split-pdf-dots-{}-{}", std::process::id(), line!()));
        let _ = std::fs::remove_dir_all(&dir);
        let stop = AtomicBool::new(false);
        let out = write(&d, &p, "pdf", &ExportOptions::default(), &dir, "Dots", &stop, &|_, _| {}).unwrap();
        assert_eq!((out.written, out.skipped), (2, 2));
        assert!(dir.join(file_name("Dots", "pdf", 1, 1)).is_file());
        assert!(dir.join(file_name("Dots", "pdf", 2, 2)).is_file());
        assert!(!dir.join(file_name("Dots", "pdf", 1, 2)).exists());
        assert!(!dir.join(file_name("Dots", "pdf", 2, 1)).exists());
        // A dot becomes a filled circle. The top-left tile's right and below
        // neighbours are empty, so it has no next-start marks despite not
        // being the last tile in the grid.
        let filled = filled_tiles(&d, &p);
        let first = p.tiles[0];
        let sheet = tile_sheet(&tile_design(&d, &first).unwrap(), &p, &first, "Dots", &filled);
        let dots: Vec<_> = sheet
            .marks
            .iter()
            .filter(|m| matches!(m, Mark::Fill { rgb, .. } if *rgb == [0, 120, 0]))
            .collect();
        assert_eq!(dots.len(), 1);
        assert!(sheet
            .marks
            .iter()
            .all(|m| !matches!(m, Mark::Line { width_mm, .. } if (*width_mm - PDF_MARK_MM).abs() < 1e-9)));
        let last = p.tiles[3];
        let sheet = tile_sheet(&tile_design(&d, &last).unwrap(), &p, &last, "Dots", &filled);
        assert_eq!(
            sheet
                .marks
                .iter()
                .filter(|m| matches!(m, Mark::Fill { rgb, .. } if *rgb == [0, 120, 0]))
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tile_keeps_applique_steps_with_its_blocks() {
        use crate::params::AppliqueStep;
        let d = Design {
            name: "Applique".into(),
            blocks: vec![
                Block {
                    color: [255, 0, 0],
                    runs: vec![Run {
                        pts: vec![P::new(-100.0, 0.0), P::new(-50.0, 0.0)],
                        trim_before: false,
                    }],
                },
                Block {
                    color: [0, 0, 255],
                    runs: vec![Run {
                        pts: vec![P::new(-100.0, 20.0), P::new(100.0, 20.0)],
                        trim_before: false,
                    }],
                },
            ],
            applique_steps: [(0, AppliqueStep::Material), (1, AppliqueStep::Cover)].into_iter().collect(),
            ..Default::default()
        };
        let tile = Tile {
            row: 0,
            col: 1,
            min: P::new(0.0, -50.0),
            max: P::new(100.0, 50.0),
        };
        let t = tile_design(&d, &tile).unwrap();
        // The red block is not in this tile; the blue block moves to 0 and
        // keeps its own applique step.
        assert_eq!(t.blocks.len(), 1);
        assert_eq!(t.blocks[0].color, [0, 0, 255]);
        assert_eq!(t.applique_steps.get(&0), Some(&AppliqueStep::Cover));
    }
}
