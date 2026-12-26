//! The Dock's hover magnification, for the icons in the menu bar. It only
//! transforms what is already drawn: click zones stay where they rest.

use muelle_core::{
    layout::{ItemKind, Layout, Rect, Slot},
    magnify::{Magnifier, magnify},
};
use muelle_shell::system;
use windows::{
    Foundation::TimeSpan,
    UI::Composition::{Compositor, Visual},
    Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
    core::{Result, h},
};
use windows_numerics::Vector3;

use super::MenuBar;

/// Smaller than the Dock's: a grown icon has to stay inside the bar.
const MAX_SCALE: f32 = 1.4;
/// Logical pixels from the pointer beyond which nothing grows or moves.
const RANGE: f32 = 64.0;
/// 80 ms, in the 100 ns ticks of `TimeSpan`.
const EASE: i64 = 800_000;

/// An item of the bar, as it rests.
pub(super) struct Magnifiable {
    pub(super) visual: Visual,
    pub(super) rect: Rect,
    /// Text only moves out of the way, like the Dock's separators.
    pub(super) grows: bool,
}

impl MenuBar {
    /// Follows the pointer along the bar; `None` puts everything back.
    pub(super) fn magnify_at(&mut self, x: Option<f32>) -> Result<()> {
        let x = x.filter(|_| self.widgets.magnification);
        if x == self.magnify_x {
            return Ok(());
        }
        self.magnify_x = x;
        if x.is_some() {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: `track` describes our live window.
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
        }
        self.apply_magnification(system::animations_enabled())
    }

    pub(super) fn apply_magnification(&self, animated: bool) -> Result<()> {
        if self.magnifiable.is_empty() {
            return Ok(());
        }
        let magnifier = Magnifier {
            range: RANGE * self.scale,
            max_scale: MAX_SCALE,
        };
        // Room past both ends, so the Dock's recentring cancels out and the
        // item under the pointer stays under it.
        let pad = magnifier.range;
        let width = (self.bounds.right - self.bounds.left) as f32;
        let height = (self.bounds.bottom - self.bounds.top) as f32;
        let layout = Layout {
            width: width + pad * 2.0,
            elastic_width: width + pad * 2.0,
            height,
            slots: self
                .magnifiable
                .iter()
                .map(|item| Slot {
                    kind: if item.grows {
                        ItemKind::Icon
                    } else {
                        ItemKind::Separator
                    },
                    rect: Rect {
                        x: item.rect.x + pad,
                        ..item.rect
                    },
                })
                .collect(),
        };
        let (cursor, amount) = self.magnify_x.map_or((0.0, 0.0), |x| (x + pad, 1.0));
        let state = magnify(&layout, cursor, amount, &magnifier);
        // The last items must not be pushed off the screen's edge.
        let overflow = state
            .rects
            .iter()
            .map(|rect| rect.x + rect.width - pad - width)
            .fold(0.0, f32::max);
        for (item, rect) in self.magnifiable.iter().zip(&state.rects) {
            let rest = item.rect;
            let grown = (rect.width / rest.width.max(1.0)).min((height / rest.height).max(1.0));
            let center = rect.x + rect.width / 2.0 - pad;
            let moved = center - (rest.x + rest.width / 2.0);
            // Only what moved is pulled back, so the far side stays put.
            let pull = if moved > 0.0 {
                overflow.min(moved)
            } else {
                0.0
            };
            item.visual
                .SetCenterPoint(Vector3::new(rest.width / 2.0, rest.height / 2.0, 0.0))?;
            let offset = Vector3::new(rest.x + moved - pull, rest.y, 0.0);
            let scale = Vector3::new(grown, grown, 1.0);
            if animated {
                let compositor: Compositor = item.visual.Compositor()?;
                for (property, value) in [(h!("Offset"), offset), (h!("Scale"), scale)] {
                    let ease = compositor.CreateVector3KeyFrameAnimation()?;
                    ease.InsertKeyFrame(1.0, value)?;
                    ease.SetDuration(TimeSpan { Duration: EASE })?;
                    item.visual.StartAnimation(property, &ease)?;
                }
            } else {
                item.visual.SetOffset(offset)?;
                item.visual.SetScale(scale)?;
            }
        }
        Ok(())
    }
}
