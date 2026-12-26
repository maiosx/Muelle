//! The mean brightness of the backdrop under one glass, worked out from the bytes the loop guard reads back anyway (one coarse level of
//! the backdrop pyramid, `Region::read_back` in gpu.rs). Nothing here touches the GPU: it only reads a block of texels that is already
//! in memory, so the value costs no extra pass, no extra copy and no extra wait.
//!
//! The pyramid is `R10G10B10A2_UNORM` holding gamma encoded values (see glass.hlsl, "COLOUR SPACE"): a texel is one little endian `u32`,
//! red in bits 0..10, green in 10..20, blue in 20..30. The brightness is the Rec. 709 weighting of those encoded values, 0 (black) to 1
//! (white). It is what a person sees as "light" or "dark", which is what a program that picks light or dark text over the glass needs
//! (`rf_win::glass::backdrop_luma`).
//!
//! Only the texels that belong to the glass itself count, not the padding the pyramid keeps around it for the blur: a bright window
//! beside a dock island must not turn the island's text dark while the island itself sits over a dark wall.

/// The texels of a pyramid level that lie under the glass, as `(x0, y0, x1, y1)` with the end exclusive. `level` is the pyramid level
/// read back, `pad` the padding (device px) the region keeps around the window, `glass` the glass's rectangle in the window (x, y, w, h
/// in device px, [`Geometry::glass_rect`](super::gpu::Geometry::glass_rect): the whole window for a window, the SHAPE for a shape inside
/// a larger window) and `level_w` x `level_h` the size of the level. A texel counts when its centre is inside the glass; a glass smaller
/// than one texel is given the one texel under its middle, so there is always something to average. A glass with no area has no texel:
/// the empty rectangle. This is the same rectangle the loop guard's fingerprint is about (`fingerprint_texels` in gpu.rs, which adds the
/// padding to it), so the brightness and the "has it changed" answer never look at different parts of the backdrop. The rectangle is
/// the shape's bounding box: the four rounded corners are not cut out of the average (a corner texel is a few percent of a dock island
/// and the backdrop there is what the glass shows next to it).
pub(super) fn glass_texels(level: u32, pad: u32, glass: [f32; 4], level_w: u32, level_h: u32) -> (u32, u32, u32, u32) {
    let s = 1u32 << level.min(31);
    // the glass in region px (the region starts `pad` px up and left of the window), rounded to whole pixels at both ends
    let edge = |v: f32| if v.is_finite() { v.max(0.0).round() as u32 } else { 0 };
    let (gx0, gy0) = (edge(glass[0]), edge(glass[1]));
    let (gx1, gy1) = (edge(glass[0] + glass[2].max(0.0)), edge(glass[1] + glass[3].max(0.0)));
    if gx1 <= gx0 || gy1 <= gy0 {
        return (0, 0, 0, 0);
    }
    let span = |start: u32, len: u32, limit: u32| {
        let half = s / 2;
        // first texel whose centre (i * s + s / 2) is at or after `start`, and the first whose centre is at or after `start + len`
        let first = (start.saturating_sub(half)).div_ceil(s);
        let end = (start + len).saturating_sub(half).div_ceil(s);
        let (first, end) = (first.min(limit.saturating_sub(1)), end.min(limit));
        if end > first {
            (first, end)
        } else {
            let mid = ((start + len / 2) / s).min(limit.saturating_sub(1));
            (mid, mid + 1)
        }
    };
    let (x0, x1) = span(pad + gx0, gx1 - gx0, level_w);
    let (y0, y1) = span(pad + gy0, gy1 - gy0, level_h);
    (x0, y0, x1, y1)
}

/// The brightness (0 to 1) of one `R10G10B10A2` texel (what `mean_luma` averages, one at a time).
#[cfg(test)]
pub(super) fn texel_luma(v: u32) -> f32 {
    let (r, g, b) = (v & 0x3ff, (v >> 10) & 0x3ff, (v >> 20) & 0x3ff);
    // Rec. 709 weights in ten thousandths, so the sum stays an integer
    (2126 * r + 7152 * g + 722 * b) as f32 / (10_000.0 * 1023.0)
}

/// The mean brightness of the texels `rect` (`x0, y0, x1, y1`, end exclusive) of a block of `R10G10B10A2` texels whose rows are `pitch`
/// bytes apart. `None` when the rectangle is empty or reaches beyond `bytes`.
pub(super) fn mean_luma(bytes: &[u8], pitch: usize, rect: (u32, u32, u32, u32)) -> Option<f32> {
    let (x0, y0, x1, y1) = (rect.0 as usize, rect.1 as usize, rect.2 as usize, rect.3 as usize);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut sum = 0u64;
    for y in y0..y1 {
        let from = y * pitch + x0 * 4;
        let row = bytes.get(from..from + (x1 - x0) * 4)?;
        for px in row.as_chunks::<4>().0 {
            let v = u32::from_le_bytes(*px);
            let (r, g, b) = ((v & 0x3ff) as u64, ((v >> 10) & 0x3ff) as u64, ((v >> 20) & 0x3ff) as u64);
            sum += 2126 * r + 7152 * g + 722 * b;
        }
    }
    let n = ((x1 - x0) * (y1 - y0)) as f64;
    Some((sum as f64 / (n * 10_000.0 * 1023.0)) as f32)
}
