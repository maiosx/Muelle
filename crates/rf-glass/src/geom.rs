//! Rectangle sums for the glass engine, with no Windows type in them so they can be tested to the last texel.
//!
//! One job uses them: [`covered_by`], whether a glass is hidden from sight by the windows above it (a union of rectangles contains it).
//!
//! All rectangles are half open, `left..right` and `top..bottom`, in whatever pixel space the caller works in.

/// A rectangle, half open: it holds the pixels `l..r` by `t..b`. One with no area (`r <= l` or `b <= t`) is empty and equal to every
/// other empty one in effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rc {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rc {
    pub(super) const fn new(l: i32, t: i32, r: i32, b: i32) -> Rc {
        Rc { l, t, r, b }
    }

    /// From a corner and a size (sizes that overflow are cut to the range of `i32`).
    pub(super) fn xywh(x: i32, y: i32, w: u32, h: u32) -> Rc {
        let end = |p: i32, n: u32| (p as i64 + n as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        Rc { l: x, t: y, r: end(x, w), b: end(y, h) }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }

    pub(super) fn intersect(&self, o: &Rc) -> Rc {
        Rc { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) }
    }

    pub(super) fn meets(&self, o: &Rc) -> bool {
        !self.intersect(o).is_empty()
    }
}

/// `a` without `b`: up to four rectangles that do not overlap and together hold exactly the pixels of `a` that are not in `b`.
pub(super) fn minus(a: Rc, b: Rc) -> Vec<Rc> {
    if a.is_empty() {
        return Vec::new();
    }
    let i = a.intersect(&b);
    if i.is_empty() {
        return vec![a];
    }
    let mut out = Vec::with_capacity(4);
    // the band above and the band below the cut take the whole width; the pieces beside it only the cut's height
    if i.t > a.t {
        out.push(Rc::new(a.l, a.t, a.r, i.t));
    }
    if i.l > a.l {
        out.push(Rc::new(a.l, i.t, i.l, i.b));
    }
    if i.r < a.r {
        out.push(Rc::new(i.r, i.t, a.r, i.b));
    }
    if i.b < a.b {
        out.push(Rc::new(a.l, i.b, a.r, a.b));
    }
    out
}

/// A target cut into more pieces than this by the covers is not told apart: `covered_by` then says "not covered".
const MAX_PIECES: usize = 48;

/// Whether the union of `covers` holds every pixel of `target`. An empty target is covered. Pieces are counted: past a handful of
/// covers that cut the target into too many pieces the answer is "not covered", which only ever makes the caller do MORE work.
pub(super) fn covered_by(target: Rc, covers: &[Rc]) -> bool {
    if target.is_empty() {
        return true;
    }
    let mut left = vec![target];
    for c in covers.iter().filter(|c| !c.is_empty() && c.meets(&target)) {
        let mut next = Vec::with_capacity(left.len() + 3);
        for p in &left {
            next.extend(minus(*p, *c));
        }
        left = next;
        if left.is_empty() {
            return true;
        }
        if left.len() > 4 * MAX_PIECES {
            return false;
        }
    }
    left.is_empty()
}
