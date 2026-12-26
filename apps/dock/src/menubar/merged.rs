//! The notch grown into its popup: one shape from the screen edge down,
//! painted with the popup's theme.

use anyhow::Result;
use windows::{
    Foundation::TimeSpan,
    UI::Composition::{
        CompositionEasingFunction, CompositionRoundedRectangleGeometry, ContainerVisual,
        VisualCollection,
    },
    core::{Interface, h},
};
use windows_numerics::{Vector2, Vector3};

use crate::{gfx::Gfx, scene::Theme};

use super::{
    Look, Span,
    island::{IslandGeometry, island_shadow},
    paint::add_visual,
};

/// The curved shoulder at each side of the notch, which content stays out of.
const SHOULDER: f32 = 12.0;

/// As wide as the island or what the popup needs, whichever is more, centred
/// on the island and kept on the screen.
pub(super) fn merged_span(island: Span, content: f32, width: f32, scale: f32) -> Span {
    let wide = (content.max(island.width()) + 2.0 * (SHOULDER * scale).round()).min(width);
    let left = ((island.left + island.right - wide) / 2.0)
        .clamp(0.0, width - wide)
        .round();
    Span {
        left,
        right: left + wide.round(),
    }
}

/// The part of the grown notch between its shoulders.
pub(super) fn content_span(merged: Span, scale: f32) -> Span {
    let shoulder = (SHOULDER * scale).round();
    Span {
        left: merged.left + shoulder,
        right: merged.right - shoulder,
    }
}

/// Draws the grown notch using Muelle's active popup `theme` and returns the
/// layer under the row of figures, `bar_height` down and between the
/// shoulders, for the popup's content.
#[expect(clippy::too_many_arguments, reason = "the shape and where it goes")]
pub(super) fn merged_surface(
    gfx: &Gfx,
    look: &Look,
    theme: Theme,
    layers: &VisualCollection,
    span: Span,
    bar_height: f32,
    height: f32,
) -> Result<(VisualCollection, ContainerVisual, MergedClip)> {
    let c = &gfx.compositor;
    let geometry = IslandGeometry::new(span, 0.0, look);
    let (width, total) = (geometry.width, bar_height + height);
    let group = c.CreateContainerVisual()?;
    group.SetSize(Vector2::new(width, total))?;
    group.SetOffset(Vector3::new(span.left.round(), 0.0, 0.0))?;
    let content = group.Children()?;
    let scale = geometry.scale;
    let line = scale.round().max(1.0);
    let outline = gfx.island_mask(width, total, scale)?;
    content.InsertAtTop(&island_shadow(
        c,
        &outline.cast()?,
        Vector2::new(width, total),
        geometry,
    )?)?;

    let inset = (SHOULDER * scale).min(width / 5.0).min(total / 2.0);
    let glass_width = (width - inset * 2.0).max(1.0);
    let corner = (22.0 * scale)
        .min(width / 2.0 - inset)
        .min(total - inset)
        .max(1.0);

    if theme.has_backdrop() {
        // The backdrop cannot be used as a mask-brush source. Clip it cleanly
        // inside the notch walls and bottom corners, matching `island_mask`.
        let glass = c.CreateContainerVisual()?;
        glass.SetSize(Vector2::new(glass_width, total))?;
        glass.SetOffset(Vector3::new(inset, 0.0, 0.0))?;
        let clip_rect = c.CreateRoundedRectangleGeometry()?;
        clip_rect.SetSize(Vector2::new(glass_width, total + corner))?;
        clip_rect.SetOffset(Vector2::new(0.0, -corner))?;
        clip_rect.SetCornerRadius(Vector2::new(corner, corner))?;
        glass.SetClip(&c.CreateGeometricClipWithGeometry(&clip_rect)?)?;
        add_visual(
            c,
            &glass.Children()?,
            &c.CreateHostBackdropBrush()?.cast()?,
            0.0,
            0.0,
            glass_width,
            total,
        )?;
        content.InsertAtTop(&glass)?;
    }

    let fill = c.CreateMaskBrush()?;
    fill.SetSource(&c.CreateColorBrushWithColor(theme.popup_fill())?)?;
    fill.SetMask(&outline)?;
    add_visual(c, &content, &fill.cast()?, 0.0, 0.0, width, total)?;

    if let Some(coating) = theme.lens_coating(gfx)? {
        let masked = c.CreateMaskBrush()?;
        masked.SetSource(&coating)?;
        masked.SetMask(&outline)?;
        add_visual(c, &content, &masked.cast()?, 0.0, 0.0, width, total)?;
    }

    // Only a line along the edge, so translucent themes never get
    // double-tinted by a second filled silhouette.
    let rim = c.CreateMaskBrush()?;
    rim.SetSource(&c.CreateColorBrushWithColor(theme.popup_border())?)?;
    rim.SetMask(&gfx.island_outline(width, total, scale, line)?)?;
    add_visual(c, &content, &rim.cast()?, 0.0, 0.0, width, total)?;

    let inner = content_span(span, scale);
    let body = c.CreateContainerVisual()?;
    body.SetSize(Vector2::new(inner.width(), height))?;
    body.SetOffset(Vector3::new(inner.left - span.left, bar_height, 0.0))?;
    content.InsertAtTop(&body)?;
    layers.InsertAtTop(&group)?;
    // The popup opens by uncovering this shape from the island's own size.
    let shape = c.CreateRoundedRectangleGeometry()?;
    group.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
    let px = |v| geometry.px(v);
    let margin = px(24.0);
    let clip = MergedClip {
        shape,
        left: span.left.round(),
        radius: px(22.0) + margin,
        open: Reveal {
            left: span.left.round() - margin,
            width: width + 2.0 * margin,
            height: total + margin,
        },
    };
    clip.set(clip.open)?;
    Ok((body.Children()?, group, clip))
}

/// The part of the grown notch in view, from the screen edge down.
#[derive(Clone, Copy)]
pub(super) struct Reveal {
    pub(super) left: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Reveal {
    /// `share` of the way from this one to `other`.
    pub(super) fn towards(self, other: Reveal, share: f32) -> Reveal {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        Reveal {
            left: mix(self.left, other.left),
            width: mix(self.width, other.width),
            height: mix(self.height, other.height),
        }
    }
}

pub(super) struct MergedClip {
    shape: CompositionRoundedRectangleGeometry,
    /// The shape's own left edge, which reveals are measured from.
    left: f32,
    radius: f32,
    pub(super) open: Reveal,
}

impl MergedClip {
    /// The rounded top corners stay above the screen edge.
    fn rect(&self, reveal: Reveal) -> (Vector2, Vector2) {
        (
            Vector2::new(reveal.left - self.left, -self.radius),
            Vector2::new(reveal.width, reveal.height + self.radius),
        )
    }

    fn set(&self, reveal: Reveal) -> Result<()> {
        let (offset, size) = self.rect(reveal);
        self.shape
            .SetCornerRadius(Vector2::new(self.radius, self.radius))?;
        self.shape.SetOffset(offset)?;
        self.shape.SetSize(size)?;
        Ok(())
    }

    /// Moves the edges to `to`, from `from` or from wherever they are now.
    pub(super) fn animate(
        &self,
        gfx: &Gfx,
        from: Option<Reveal>,
        to: Reveal,
        duration: TimeSpan,
        easing: &CompositionEasingFunction,
    ) -> Result<()> {
        let c = &gfx.compositor;
        let (offset, size) = self.rect(to);
        let from = from.map(|reveal| self.rect(reveal));
        for (property, start, end) in [
            (h!("Offset"), from.map(|rect| rect.0), offset),
            (h!("Size"), from.map(|rect| rect.1), size),
        ] {
            let animation = c.CreateVector2KeyFrameAnimation()?;
            animation.SetDuration(duration)?;
            match start {
                Some(start) => animation.InsertKeyFrame(0.0, start)?,
                None => animation.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?,
            }
            animation.InsertKeyFrameWithEasingFunction(1.0, end, easing)?;
            self.shape.StartAnimation(property, &animation)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grown_notch_covers_the_island_and_stays_on_screen() {
        let island = Span {
            left: 800.0,
            right: 1100.0,
        };
        let span = merged_span(island, 430.0, 1920.0, 1.0);
        assert_eq!((span.left, span.right), (723.0, 1177.0));
        let wide = merged_span(island, 200.0, 1920.0, 1.0);
        assert_eq!((wide.left, wide.right), (788.0, 1112.0));
        let edge = Span {
            left: 0.0,
            right: 100.0,
        };
        assert_eq!(merged_span(edge, 430.0, 1920.0, 1.0).left, 0.0);
    }
}
