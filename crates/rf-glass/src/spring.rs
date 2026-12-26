//! The motion of a lens: each of its four edges is a damped spring towards its target. Pure arithmetic, no GPU and no window, so it is
//! unit tested and the picture harness runs the very same code to show a slide.
//!
//! WHY EDGES AND NOT A POSITION. A lens that moves from one sidebar entry to another should stretch like a drop: the edge in front
//! of the travel runs ahead, the edge behind lags, and the shape settles to its size when they meet. That falls out of springing the
//! edges separately with two stiffnesses, the leading ones stiffer. A single spring on the centre (and one on the size) cannot do it.
//!
//! WHY THE CLOSED FORM. A spring is advanced with the exact solution of the damped oscillator over the step, not with an Euler step:
//! it is correct for any step size (60 or 240 Hz, or a stall of half a second), so the animation looks the same on every display and
//! can never blow up. Retargeting only changes the target; position and velocity carry over, so the motion stays continuous.

/// Angular frequency (rad/s) of an edge in front of the travel.
pub(super) const OMEGA_LEAD: f32 = 22.0;
/// Angular frequency (rad/s) of an edge behind the travel. (With 14 a trailing edge got within a quarter of a pixel of its target after
/// 0.59 to 0.60 s on a 144 px slide, right on the 0.6 s the design asks for; with 15 it takes 0.55 s, which is as good an "about 14".)
pub(super) const OMEGA_TRAIL: f32 = 15.0;
/// Damping ratio of every edge: under 1, so a very small overshoot (about 1 % of the distance) and a quick settle.
pub(super) const ZETA: f32 = 0.82;
/// A step longer than this is cut: after a stall the animation continues from where it was instead of jumping to the end.
pub(super) const MAX_STEP: f32 = 0.05;
/// An edge is done when it is this close to its target (px) ...
const REST_DISTANCE: f32 = 0.25;
/// ... and moves this slowly (px/s). Then it is put exactly on the target, so a lens at rest is pixel-identical from frame to frame.
const REST_SPEED: f32 = 1.0;
/// A centre that moves less than this (px) along an axis is not a travel along it.
const TRAVEL_EPS: f32 = 0.5;

/// One edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spring {
    pub pos: f32,
    pub vel: f32,
    pub target: f32,
    pub omega: f32,
}

impl Spring {
    pub(super) fn at(x: f32) -> Spring {
        Spring { pos: x, vel: 0.0, target: x, omega: OMEGA_LEAD }
    }

    /// Advances by `dt` seconds with the exact solution of x'' = -2 zeta w x' - w^2 (x - target).
    pub(super) fn step(&mut self, dt: f32) {
        // clamp would pass a NaN on, and the closed form would then write it into the position for good
        let dt = if dt.is_finite() { dt.clamp(0.0, MAX_STEP) } else { 0.0 };
        if dt == 0.0 {
            return;
        }
        let (w, z) = (self.omega, ZETA);
        let wd = w * (1.0 - z * z).sqrt();
        let e0 = self.pos - self.target;
        let v0 = self.vel;
        let decay = (-z * w * dt).exp();
        let (s, c) = (wd * dt).sin_cos();
        let b = (v0 + z * w * e0) / wd;
        self.pos = self.target + decay * (e0 * c + b * s);
        self.vel = decay * (v0 * c - (w * w * e0 + z * w * v0) / wd * s);
    }

    pub(super) fn rested(&self) -> bool {
        (self.pos - self.target).abs() < REST_DISTANCE && self.vel.abs() < REST_SPEED
    }

    fn snap(&mut self, x: f32) {
        self.pos = x;
        self.vel = 0.0;
        self.target = x;
    }
}

/// The four edges of a rectangle: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RectSpring {
    pub e: [Spring; 4],
}

fn edges(r: [f32; 4]) -> [f32; 4] {
    [r[0], r[1], r[0] + r[2], r[1] + r[3]]
}

impl RectSpring {
    /// At rest on `r` (x, y, w, h).
    pub(super) fn at(r: [f32; 4]) -> RectSpring {
        RectSpring { e: edges(r).map(Spring::at) }
    }

    /// Jumps onto `r`, no motion left.
    pub(super) fn snap(&mut self, r: [f32; 4]) {
        for (s, x) in self.e.iter_mut().zip(edges(r)) {
            s.snap(x);
        }
    }

    /// The target moves, the motion under way goes on towards it (a scroll or a resize while a slide runs).
    pub(super) fn follow(&mut self, r: [f32; 4]) {
        for (s, x) in self.e.iter_mut().zip(edges(r)) {
            s.target = x;
        }
    }

    /// The selection moved: new target, and the two edges that lead in the direction of travel get the stiffer spring. Position and
    /// velocity are untouched (a slide that is under way turns smoothly). Along an axis the centre does not travel on, both edges are
    /// stiff, so a pure change of size is quick and symmetric.
    pub(super) fn slide_to(&mut self, r: [f32; 4]) {
        let old = self.target_rect();
        let (dx, dy) = ((r[0] + r[2] * 0.5) - (old[0] + old[2] * 0.5), (r[1] + r[3] * 0.5) - (old[1] + old[3] * 0.5));
        let lead = |d: f32| -> (f32, f32) {
            // (omega of the near edge, omega of the far edge) along an axis: the far edge (right / bottom) leads when d > 0
            if d > TRAVEL_EPS {
                (OMEGA_TRAIL, OMEGA_LEAD)
            } else if d < -TRAVEL_EPS {
                (OMEGA_LEAD, OMEGA_TRAIL)
            } else {
                (OMEGA_LEAD, OMEGA_LEAD)
            }
        };
        let (lx, rx) = lead(dx);
        let (ty, by) = lead(dy);
        for ((s, x), w) in self.e.iter_mut().zip(edges(r)).zip([lx, ty, rx, by]) {
            s.target = x;
            s.omega = w;
        }
    }

    pub(super) fn step(&mut self, dt: f32) {
        for s in &mut self.e {
            s.step(dt);
        }
        if self.rested() {
            let t = self.target_rect();
            self.snap(t);
        }
    }

    pub(super) fn rested(&self) -> bool {
        self.e.iter().all(Spring::rested)
    }

    /// Exactly on the target and not moving: nothing to draw again.
    pub(super) fn settled(&self) -> bool {
        self.e.iter().all(|s| s.pos == s.target && s.vel == 0.0)
    }

    /// x, y, w, h now. The size never goes negative, whatever the edges do.
    pub(super) fn rect(&self) -> [f32; 4] {
        let [l, t, r, b] = self.e.map(|s| s.pos);
        [l, t, (r - l).max(0.0), (b - t).max(0.0)]
    }

    pub(super) fn target_rect(&self) -> [f32; 4] {
        let [l, t, r, b] = self.e.map(|s| s.target);
        [l, t, (r - l).max(0.0), (b - t).max(0.0)]
    }
}
