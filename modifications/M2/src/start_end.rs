//! Design-level Auto Start & End, as Wilcom's Auto Start & End does it:
//! the first and last needle points of the whole design.
//!
//! Each end is either Off (the planner decides, as before), one of the
//! nine positions of the design's outline box (top left, top centre, …,
//! bottom right), or a point chosen on the design (in design units, mm
//! from the hoop centre times ten). On export a run of running stitches
//! joins the chosen start point to the first stitch, and the last stitch
//! to the chosen end point.
//!
//! The settings are saved in the document's `data-zigzag` attribute as
//! `startend=-:4` (start:end, each `-`, `0`–`8` for the nine positions or
//! `pX,Y` for a chosen point).

use crate::design::Design;
use crate::geom::{Bounds, P};

/// One end's choice: none, a place in the 3×3 grid, or a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Off,
    /// One of the nine places of the design's box, row by row from the top
    /// left: 0 top left, 1 top centre, 2 top right, 3 middle left, 4 centre,
    /// 5 middle right, 6 bottom left, 7 bottom centre, 8 bottom right.
    Preset(u8),
    /// A point on the design, in design units (mm from hoop centre × 10).
    Point(P),
}

impl Default for Anchor {
    fn default() -> Self {
        Anchor::Off
    }
}

/// Which end of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Start,
    End,
}

/// The design's start and end choices.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartEnd {
    pub start: Anchor,
    pub end: Anchor,
}

impl StartEnd {
    pub const OFF: StartEnd = StartEnd {
        start: Anchor::Off,
        end: Anchor::Off,
    };

    /// Whether both ends are left to the planner.
    pub fn is_off(&self) -> bool {
        self.start == Anchor::Off && self.end == Anchor::Off
    }

    /// The chosen point for one end, given the design's box before
    /// connectors are added. None: that end is left to the planner.
    pub fn point(&self, anchor: Anchor, bounds: Bounds) -> Option<P> {
        match anchor {
            Anchor::Off => None,
            Anchor::Preset(cell) => {
                if bounds.is_empty() || !bounds.min.x.is_finite() || !bounds.max.x.is_finite() {
                    return None;
                }
                let p = preset_point(bounds, cell);
                (p.x.is_finite() && p.y.is_finite()).then_some(p)
            }
            Anchor::Point(p) => (p.x.is_finite() && p.y.is_finite()).then_some(p),
        }
    }

    /// Both chosen points for `bounds` (the design's box without connectors).
    pub fn resolve(&self, bounds: Bounds) -> (Option<P>, Option<P>) {
        (self.point(self.start, bounds), self.point(self.end, bounds))
    }

    /// What is saved in the document's settings, or None when both ends are
    /// off (the default, not written).
    pub fn encode(&self) -> Option<String> {
        if self.is_off() {
            return None;
        }
        Some(format!("{}:{}", encode_anchor(self.start), encode_anchor(self.end)))
    }

    /// Read back what [`StartEnd::encode`] wrote.
    pub fn parse(v: &str) -> Option<StartEnd> {
        let (start, end) = v.split_once(':')?;
        let se = StartEnd {
            start: parse_anchor(start)?,
            end: parse_anchor(end)?,
        };
        Some(se)
    }
}

fn preset_point(bounds: Bounds, cell: u8) -> P {
    let cell = cell.min(8);
    let (col, row) = (f64::from(cell % 3) / 2.0, f64::from(cell / 3) / 2.0);
    P::new(
        bounds.min.x + bounds.width() * col,
        bounds.min.y + bounds.height() * row,
    )
}

fn encode_anchor(a: Anchor) -> String {
    match a {
        Anchor::Off => "-".into(),
        Anchor::Preset(cell) => cell.min(8).to_string(),
        Anchor::Point(p) => format!(
            "p{},{}",
            crate::params::fmt_num(p.x),
            crate::params::fmt_num(p.y)
        ),
    }
}

fn parse_anchor(s: &str) -> Option<Anchor> {
    if s == "-" {
        return Some(Anchor::Off);
    }
    if let Ok(cell) = s.parse::<u8>() {
        return (cell <= 8).then_some(Anchor::Preset(cell));
    }
    let rest = s.strip_prefix('p')?;
    let (x, y) = rest.split_once(',')?;
    let (x, y): (f64, f64) = (x.parse().ok()?, y.parse().ok()?);
    (x.is_finite() && y.is_finite() && x.abs() <= 1.0e6 && y.abs() <= 1.0e6)
        .then_some(Anchor::Point(P::new(x, y)))
}

/// How far apart a connector's stitches are at most, design units (2.5 mm),
/// as ZigZag's ordinary running stitch.
const STEP: f64 = 25.0;

/// Points strictly between `from` and `to`, spaced so no gap (from `from`,
/// between points, or to `to`) is longer than [`STEP`].
pub fn between(from: P, to: P) -> Vec<P> {
    let d = to - from;
    let len = d.len();
    if !len.is_finite() || len < 1e-6 {
        return Vec::new();
    }
    let n = (len / STEP).ceil() as usize;
    (1..n).map(|i| from.lerp(to, i as f64 / n as f64)).collect()
}

/// The connector's points before the first stitch: the chosen start point,
/// then the way to `first` (which the design's own run already starts at).
/// Empty when the start is Off or is already the first stitch.
pub fn start_before(start: Option<P>, first: P) -> Vec<P> {
    let Some(start) = start else {
        return Vec::new();
    };
    if start.dist(first) < 1e-6 {
        return Vec::new();
    }
    let mut pts = vec![start];
    pts.extend(between(start, first));
    pts
}

/// The connector's points after the last stitch: the way from `last` to the
/// chosen end point, then the end point itself. Empty when the end is Off
/// or is already the last stitch.
pub fn end_after(last: P, end: Option<P>) -> Vec<P> {
    let Some(end) = end else {
        return Vec::new();
    };
    if end.dist(last) < 1e-6 {
        return Vec::new();
    }
    let mut pts = between(last, end);
    pts.push(end);
    pts
}

/// What the document's start and end choices add to an exported design.
/// Returns the connectors added at the start and at the end, in design
/// units, for tests and callers that only want to see them.
pub fn connectors(d: &Design, se: StartEnd) -> (Vec<P>, Vec<P>) {
    if se.is_off() {
        return (Vec::new(), Vec::new());
    }
    let first = d.blocks.iter().flat_map(|b| &b.runs).find_map(|r| r.pts.first().copied());
    let last = d.blocks.iter().rev().flat_map(|b| b.runs.iter().rev()).find_map(|r| r.pts.last().copied());
    let (Some(first), Some(last)) = (first, last) else {
        return (Vec::new(), Vec::new());
    };
    let (start, end) = se.resolve(d.bounds());
    (start_before(start, first), end_after(last, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_points_of_the_design_box() {
        let b = Bounds {
            min: P::new(10.0, 20.0),
            max: P::new(110.0, 220.0),
        };
        assert_eq!(preset_point(b, 0), P::new(10.0, 20.0));
        assert_eq!(preset_point(b, 1), P::new(60.0, 20.0));
        assert_eq!(preset_point(b, 4), P::new(60.0, 120.0));
        assert_eq!(preset_point(b, 8), P::new(110.0, 220.0));
    }

    #[test]
    fn settings_round_trip_and_old_files_stay_off() {
        assert_eq!(StartEnd::default(), StartEnd::OFF);
        assert_eq!(StartEnd::OFF.encode(), None);
        assert_eq!(StartEnd::parse("-:-"), Some(StartEnd::OFF));
        let se = StartEnd {
            start: Anchor::Preset(0),
            end: Anchor::Point(P::new(12.5, -30.25)),
        };
        let text = se.encode().unwrap();
        assert_eq!(StartEnd::parse(&text), Some(se));
        assert_eq!(StartEnd::parse("9:-"), None);
        assert_eq!(StartEnd::parse("pnot,a:number"), None);
    }

    #[test]
    fn connector_points_leave_and_reach_the_ends_with_short_steps() {
        let a = P::new(0.0, 0.0);
        let b = P::new(100.0, 0.0);
        let mid = between(a, b);
        assert_eq!(mid.len(), 3);
        let mut all = vec![a];
        all.extend(mid);
        all.push(b);
        for w in all.windows(2) {
            assert!(w[0].dist(w[1]) <= STEP + 1e-9);
        }
        assert_eq!(start_before(Some(a), a), Vec::<P>::new());
        let before = start_before(Some(P::new(0.0, 25.0)), P::new(0.0, 0.0));
        assert_eq!(before, vec![P::new(0.0, 25.0)]);
        assert_eq!(end_after(P::new(0.0, 0.0), Some(P::new(0.0, 25.0))), vec![P::new(0.0, 25.0)]);
    }
}
