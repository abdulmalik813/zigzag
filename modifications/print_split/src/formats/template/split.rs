//! Splitting a large Print Template across several sheets of the chosen
//! paper, with an overlap between neighbouring sheets.
//!
//! Each sheet keeps the paper's real size, so printing at actual size gives
//! 1:1 scale. The design's stitches and outline follow the same lines,
//! rulers and center cross as the single-page template. The design's
//! sewing start (from Start & End, or the first stitch when that is Off) is
//! marked with a small cross and circle on each sheet that contains it.

use super::{
    BLACK, OVERLAP_MAX_MM, PAPER_MARGIN_MM, Paper, SILHOUETTE, SheetError, Stitches, TemplateOptions,
    body, caption, extent, outline, room, shift,
};
use crate::formats::pdf::{Mark, Sheet};
use crate::geom::{Bounds, P, Polyline};

/// The most rows or columns a design may be split into.
const MAX_SIDE: usize = 20;
/// Room kept around a tile's frame for its center cross, arrows and rulers
/// (mm). Chosen so a tile that fits these limits keeps both rulers.
const RESERVE_X_MM: f64 = 34.0;
const RESERVE_Y_MM: f64 = 28.0;
/// Width of the tile border and of the clipped outline line (mm).
const BORDER_MM: f64 = 0.3;
/// Width of a stitch line on a page (mm).
const STITCH_MM: f64 = 0.4;
const OUTLINE_PAD_MM: f64 = 0.2;
/// Radius and arm lengths of the start-point mark (mm).
const START_RADIUS_MM: f64 = 3.0;
const START_ARM_MM: f64 = 5.0;
const START_WIDTH_MM: f64 = 0.6;
const START_CIRCLE_MM: f64 = 0.3;

/// Where the pages are cut: same rows and columns for every tile.
#[derive(Clone, Copy)]
struct Fit {
    landscape: bool,
    rows: usize,
    cols: usize,
    tile_w: f64,
    tile_h: f64,
}

/// A rectangle of the design, in mm from the hoop's centre.
#[derive(Clone, Copy)]
struct Tile {
    min: P,
    max: P,
}

impl Tile {
    fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    fn center(&self) -> P {
        P::new((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0)
    }
}

/// The clipped stitches of one non-empty tile, already shifted so the
/// tile's center is the origin.
struct TilePage {
    tile: Tile,
    lines: Vec<([u8; 3], Polyline)>,
    dots: Vec<([u8; 3], P)>,
    outline: Vec<Polyline>,
}

/// How many pages a span needs at `overlap`, if it fits within the limit.
fn grid_count(span: f64, capacity: f64, overlap: f64) -> Option<usize> {
    if span <= capacity + 1e-9 {
        return Some(1);
    }
    if overlap >= capacity - 1e-9 {
        return None;
    }
    let n = ((span - overlap) / (capacity - overlap)).ceil() as usize;
    (1..=MAX_SIDE).contains(&n).then_some(n)
}

/// The best paper direction: the one with fewer pages, upright on a tie.
fn fit(paper: Paper, span_w: f64, span_h: f64, overlap: f64) -> Option<Fit> {
    let mut best: Option<Fit> = None;
    for landscape in [false, true] {
        let (_, _, uw, uh) = room(paper, landscape);
        let cap_w = (uw - RESERVE_X_MM).max(1.0);
        let cap_h = (uh - RESERVE_Y_MM).max(1.0);
        let (Some(cols), Some(rows)) =
            (grid_count(span_w, cap_w, overlap), grid_count(span_h, cap_h, overlap))
        else {
            continue;
        };
        let tile_w = (span_w + (cols as f64 - 1.0) * overlap) / cols as f64;
        let tile_h = (span_h + (rows as f64 - 1.0) * overlap) / rows as f64;
        let pages = rows * cols;
        if best.as_ref().is_none_or(|b| pages < b.rows * b.cols) {
            best = Some(Fit {
                landscape,
                rows,
                cols,
                tile_w,
                tile_h,
            });
        }
    }
    best
}

/// The part of a run inside the rectangle `min`–`max`, as one or more runs.
/// A single-point run (a dot) is kept whole when it lies inside.
fn clip_run(pts: &[P], min: P, max: P) -> Vec<Vec<P>> {
    const EPS: f64 = 1e-9;
    if pts.is_empty() {
        return Vec::new();
    }
    if pts.len() == 1 {
        let p = pts[0];
        return (p.x >= min.x - EPS
            && p.x <= max.x + EPS
            && p.y >= min.y - EPS
            && p.y <= max.y + EPS)
            .then(|| vec![vec![p]])
            .unwrap_or_default();
    }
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
        let connected = cur
            .as_ref()
            .and_then(|r| r.last())
            .is_some_and(|&q| q.dist(p0) <= 1e-7);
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
/// fractions `t0`–`t1` along it. `None` when it does not touch the rectangle.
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

fn circle(c: P, r: f64) -> Polyline {
    (0..24)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / 24.0;
            c + P::new(a.cos(), a.sin()) * r
        })
        .collect()
}

/// The small cross and circle that mark the design's sewing start.
fn start_marks(c: P) -> Vec<Mark> {
    let line = |a: P, b: P, width_mm: f64| Mark::Line {
        pts: vec![a, b],
        closed: false,
        width_mm,
        rgb: BLACK,
        dash_mm: None,
    };
    vec![
        line(c - P::new(START_ARM_MM, 0.0), c + P::new(START_ARM_MM, 0.0), START_WIDTH_MM),
        line(c - P::new(0.0, START_ARM_MM), c + P::new(0.0, START_ARM_MM), START_WIDTH_MM),
        Mark::Line {
            pts: circle(c, START_RADIUS_MM),
            closed: true,
            width_mm: START_CIRCLE_MM,
            rgb: BLACK,
            dash_mm: None,
        },
    ]
}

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

/// Build one tile's page at real size, or None if it cannot fit its paper.
fn tile_sheet(
    tp: &TilePage,
    o: &TemplateOptions,
    paper: Paper,
    landscape: bool,
    start: Option<P>,
    page_no: usize,
    total: usize,
) -> Option<Sheet> {
    let (w, h, uw, uh) = room(paper, landscape);
    let (tw, th) = (tp.tile.width(), tp.tile.height());
    let bounds = Bounds {
        min: P::new(-tw / 2.0, -th / 2.0),
        max: P::new(tw / 2.0, th / 2.0),
    };
    let st = Stitches {
        area: Vec::new(),
        lines: tp.lines.clone(),
        bounds,
        first: None,
    };
    let build = |hr: bool, vr: bool| {
        let mut marks = body(&st, &[], true, 0.0, hr, vr);
        let lo = bounds.min;
        let hi = bounds.max;
        marks.push(Mark::Line {
            pts: vec![lo, P::new(hi.x, lo.y), hi, P::new(lo.x, hi.y)],
            closed: true,
            width_mm: BORDER_MM,
            rgb: BLACK,
            dash_mm: None,
        });
        for ring in &tp.outline {
            if ring.len() >= 2 {
                marks.push(Mark::Line {
                    pts: ring.clone(),
                    closed: false,
                    width_mm: BORDER_MM,
                    rgb: BLACK,
                    dash_mm: None,
                });
            }
        }
        for (rgb, at) in &tp.dots {
            marks.push(Mark::Line {
                pts: circle(*at, STITCH_MM / 4.0),
                closed: true,
                width_mm: STITCH_MM / 2.0,
                rgb: *rgb,
                dash_mm: None,
            });
        }
        if let Some(sp) = start
            && sp.x >= tp.tile.min.x - 1e-6
            && sp.x <= tp.tile.max.x + 1e-6
            && sp.y >= tp.tile.min.y - 1e-6
            && sp.y <= tp.tile.max.y + 1e-6
        {
            marks.extend(start_marks(sp - tp.tile.center()));
        }
        (extent(&marks), marks)
    };
    let (full, _) = build(true, true);
    let (hr, vr) = (full.height() <= uh + 1e-9, full.width() <= uw + 1e-9);
    if !hr && !vr {
        return None;
    }
    let (e, mut marks) = build(hr, vr);
    if e.width() > uw + 1e-9 || e.height() > uh + 1e-9 {
        return None;
    }
    let d = P::new(w / 2.0, h / 2.0) - e.center();
    marks.iter_mut().for_each(|m| shift(m, d));
    let header = format!(
        "{} · {page_no}/{total} · {} × {} mm",
        o.header,
        mm_label(tw),
        mm_label(th)
    );
    let room_w = w - 2.0 * PAPER_MARGIN_MM;
    if !header.trim().is_empty() {
        marks.push(caption(&header, w / 2.0, PAPER_MARGIN_MM + 3.0, room_w));
    }
    if !o.footer.trim().is_empty() {
        marks.push(caption(&o.footer, w / 2.0, h - PAPER_MARGIN_MM - 0.8, room_w));
    }
    Some(Sheet {
        width_mm: w,
        height_mm: h,
        marks,
    })
}

/// Cut `st` into paper-sized pages, with `overlap_mm` shared between
/// neighbouring pages. Empty tiles are left out.
pub(super) fn pages(
    st: &Stitches,
    o: &TemplateOptions,
    overlap_mm: f64,
) -> Result<Vec<Sheet>, SheetError> {
    if !overlap_mm.is_finite() || !(0.0..=OVERLAP_MAX_MM).contains(&overlap_mm) {
        return Err(SheetError::SplitOverlap);
    }
    let start = o.start.or(st.first).filter(|p| p.x.is_finite() && p.y.is_finite());
    let rings = outline(&st.area, st.bounds, o.shape, o.margin_mm);
    let mut bounds = st.bounds;
    for ring in &rings {
        for &p in ring {
            bounds.add(p);
        }
    }
    if let Some(p) = start {
        bounds.add(p);
    }
    if !rings.is_empty() {
        bounds.add(bounds.min - P::new(OUTLINE_PAD_MM, OUTLINE_PAD_MM));
        bounds.add(bounds.max + P::new(OUTLINE_PAD_MM, OUTLINE_PAD_MM));
    }
    let (span_w, span_h) = (bounds.width(), bounds.height());
    let fit = fit(o.paper, span_w, span_h, overlap_mm).ok_or(SheetError::SplitTooLarge)?;
    let pitch_x = fit.tile_w - overlap_mm;
    let pitch_y = fit.tile_h - overlap_mm;
    let mut tiles: Vec<TilePage> = Vec::new();
    for row in 0..fit.rows {
        for col in 0..fit.cols {
            let min = P::new(bounds.min.x + col as f64 * pitch_x, bounds.min.y + row as f64 * pitch_y);
            let tile = Tile {
                min,
                max: P::new(min.x + fit.tile_w, min.y + fit.tile_h),
            };
            let center = tile.center();
            let mut lines = Vec::new();
            let mut dots = Vec::new();
            for (rgb, pts) in &st.lines {
                let color = if o.colors { *rgb } else { SILHOUETTE };
                for piece in clip_run(pts, tile.min, tile.max) {
                    if piece.len() == 1 {
                        dots.push((color, piece[0] - center));
                    } else if piece.len() >= 2 {
                        lines.push((color, piece.into_iter().map(|p| p - center).collect()));
                    }
                }
            }
            let has_start = start.is_some_and(|sp| {
                sp.x >= tile.min.x - 1e-6
                    && sp.x <= tile.max.x + 1e-6
                    && sp.y >= tile.min.y - 1e-6
                    && sp.y <= tile.max.y + 1e-6
            });
            if lines.is_empty() && dots.is_empty() && !has_start {
                continue;
            }
            let mut cut_outline = Vec::new();
            for ring in &rings {
                let mut pts = ring.clone();
                if pts.len() > 2 && pts.first() != pts.last() {
                    pts.push(pts[0]);
                }
                for piece in clip_run(&pts, tile.min, tile.max) {
                    if piece.len() >= 2 {
                        cut_outline.push(piece.into_iter().map(|p| p - center).collect());
                    }
                }
            }
            tiles.push(TilePage {
                tile,
                lines,
                dots,
                outline: cut_outline,
            });
        }
    }
    if tiles.is_empty() {
        return Err(SheetError::Empty);
    }
    let total = tiles.len();
    let mut sheets = Vec::with_capacity(total);
    for (i, tp) in tiles.iter().enumerate() {
        let sheet = tile_sheet(tp, o, o.paper, fit.landscape, start, i + 1, total)
            .ok_or(SheetError::SplitTooLarge)?;
        sheets.push(sheet);
    }
    Ok(sheets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::{Block, Design, Run};
    use crate::formats::template::{
        Outline, Paper, SheetError, SplitPages, Stitches, TemplateOptions,
    };

    fn design(runs: Vec<Vec<(f64, f64)>>) -> Design {
        Design {
            blocks: vec![Block {
                color: [200, 0, 0],
                runs: runs
                    .into_iter()
                    .map(|r| Run {
                        pts: r.into_iter().map(|(x, y)| P::new(x * 10.0, y * 10.0)).collect(),
                        trim_before: false,
                    })
                    .collect(),
            }],
            ..Design::default()
        }
    }

    fn options(start: Option<P>) -> TemplateOptions {
        TemplateOptions {
            shape: Outline::Rectangle,
            margin_mm: 2.0,
            paper: Paper::A4,
            colors: true,
            start,
            header: "Rose".into(),
            footer: "Foot".into(),
        }
    }

    fn big_design() -> Design {
        design(vec![
            vec![(260.0, 100.0), (0.0, 100.0)],
            vec![(0.0, 0.0), (0.0, 200.0)],
        ])
    }

    fn start_markers(sheet: &Sheet) -> usize {
        sheet
            .marks
            .iter()
            .filter(|m| matches!(m, Mark::Line { width_mm, .. } if (width_mm - START_WIDTH_MM).abs() < 1e-9))
            .count()
    }

    #[test]
    fn a_large_design_splits_with_overlap_between_pages() {
        let st = Stitches::of(&big_design());
        let o = options(None);
        let sheets = super::super::pages(&st, &o, Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        assert_eq!(sheets.len(), 2);
        for sheet in &sheets {
            assert_eq!((sheet.width_mm, sheet.height_mm), Paper::A4.size_mm());
        }
        let pad = 2.0 + OUTLINE_PAD_MM;
        let fit = fit(Paper::A4, 260.0 + 2.0 * pad, 200.0 + 2.0 * pad, 5.0).unwrap();
        assert_eq!((fit.rows, fit.cols), (1, 2));
        let pitch = fit.tile_w - 5.0;
        let first = Tile { min: P::new(-pad, 100.0), max: P::new(-pad + fit.tile_w, 100.0) };
        let second = Tile {
            min: P::new(-pad + pitch, 100.0),
            max: P::new(-pad + pitch + fit.tile_w, 100.0),
        };
        assert!((first.max.x - second.min.x - 5.0).abs() < 1e-9);
        assert!((second.max.x - (260.0 + pad)).abs() < 1e-9);
    }

    #[test]
    fn the_start_cross_marks_the_chosen_start_or_the_first_stitch() {
        // First stitch at x=260: it falls in the second tile.
        let d = big_design();
        let st = Stitches::of(&d);
        let sheets = super::super::pages(&st, &options(None), Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        assert_eq!(sheets.len(), 2);
        assert_eq!(start_markers(&sheets[0]), 0);
        assert_eq!(start_markers(&sheets[1]), 2);

        // A chosen Start point overrides the first stitch and lands on tile one.
        let chosen = options(Some(P::new(0.0, 100.0)));
        let sheets = super::super::pages(&st, &chosen, Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        assert_eq!(start_markers(&sheets[0]), 2);
        assert_eq!(start_markers(&sheets[1]), 0);
    }

    #[test]
    fn split_pages_keep_the_outline_and_a_start_outside_the_stitches() {
        let o = options(None);
        let st = Stitches::of(&big_design());
        let sheets = super::super::pages(&st, &o, Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        for sheet in [sheets.first().unwrap(), sheets.last().unwrap()] {
            assert!(sheet.marks.iter().any(|m| matches!(
                m,
                Mark::Line { closed: false, width_mm, .. } if (width_mm - BORDER_MM).abs() < 1e-9
            )));
        }

        // A start point far outside a vertical design sits alone in its tile.
        let tall = Stitches::of(&design(vec![vec![(260.0, 0.0), (260.0, 400.0)]]));
        let chosen = options(Some(P::new(-100.0, 100.0)));
        let sheets = super::super::pages(&tall, &chosen, Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        assert!(sheets.iter().any(|s| start_markers(s) == 2), "start cross missing");
    }

    #[test]
    fn a_design_that_fits_other_paper_is_not_split() {
        let d = design(vec![vec![(0.0, 0.0), (175.0, 200.0)]]);
        let st = Stitches::of(&d);
        let a4 = options(None);
        assert_eq!(
            super::super::pages(&st, &a4, Some(SplitPages { overlap_mm: 5.0 })).err(),
            Some(SheetError::DoesNotFit { paper: Paper::A4, fits: Some(Paper::Letter) })
        );
        let mut letter = a4;
        letter.paper = Paper::Letter;
        assert_eq!(super::super::pages(&st, &letter, Some(SplitPages { overlap_mm: 5.0 })).unwrap().len(), 1);
    }

    #[test]
    fn split_overlap_limits_are_checked() {
        let st = Stitches::of(&big_design());
        let o = options(None);
        assert!(matches!(
            super::super::pages(&st, &o, Some(SplitPages { overlap_mm: -1.0 })),
            Err(SheetError::SplitOverlap)
        ));
        assert!(matches!(
            super::super::pages(&st, &o, Some(SplitPages { overlap_mm: 101.0 })),
            Err(SheetError::SplitOverlap)
        ));
        let huge = Stitches::of(&design(vec![vec![(0.0, 0.0), (20000.0, 200.0)]]));
        assert!(matches!(
            super::super::pages(&huge, &o, Some(SplitPages { overlap_mm: 5.0 })),
            Err(SheetError::SplitTooLarge)
        ));
    }

    #[test]
    fn writes_all_split_pages_into_one_pdf() {
        let st = Stitches::of(&big_design());
        let o = options(None);
        let sheets = super::super::pages(&st, &o, Some(SplitPages { overlap_mm: 5.0 })).unwrap();
        let pdf = String::from_utf8(crate::formats::pdf::write_pages(&sheets)).unwrap();
        assert!(pdf.contains("/Count 2"));
        assert!(pdf.contains("/MediaBox [0 0 595.28 841.89]"));
        let tail = &pdf[pdf.rfind("startxref").unwrap()..];
        let off: usize = tail.split_whitespace().nth(1).unwrap().parse().unwrap();
        assert!(pdf[off..].starts_with("xref"));
    }
}
