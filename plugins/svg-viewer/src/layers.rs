//! Where resvg 0.51 puts its intermediate canvases, computed as resvg computes them: the canvas
//! of an isolated group (`render_group`, `render_layer`, `resvg-0.51.0/src/render.rs:51-180`),
//! the largest one a drawing allows (`max_filter_bbox`, `src/lib.rs:92-103`), and the canvas of
//! an `feImage`, which filtra 0.1 hands resvg to draw into (`render_image`, `src/filter.rs`;
//! `covered_pixels`, `filtra-0.1.1/src/plan/planner.rs:449-465`). `None` wherever resvg draws
//! nothing. A layer without a filter is no larger than the part of the canvas it lands on
//! (`needed_bbox`, new in 0.51); counting it within the largest layer counts more, never less.

use resvg::tiny_skia::{IntRect, Transform};
use resvg::usvg::Group;
use resvg::usvg::filtra_types::Rect;

/// The largest canvas resvg allows a layer on a canvas of `size`: four times the canvas around
/// it, clamped (`max_filter_bbox`).
#[must_use]
pub fn max_bbox(size: (u32, u32)) -> Option<IntRect> {
    IntRect::from_xywh(
        i32::try_from(size.0).unwrap_or(i32::MAX).saturating_mul(-2),
        i32::try_from(size.1).unwrap_or(i32::MAX).saturating_mul(-2),
        size.0.saturating_mul(5),
        size.1.saturating_mul(5),
    )
    .or_else(|| IntRect::from_ltrb(i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2))
}

/// `rect` within `bounds` (`fit_to_rect`, `src/geom.rs:5-30`).
#[must_use]
pub fn fit(rect: IntRect, bounds: IntRect) -> Option<IntRect> {
    IntRect::from_ltrb(
        rect.left().max(bounds.left()),
        rect.top().max(bounds.top()),
        rect.right().min(bounds.right()),
        rect.bottom().min(bounds.bottom()),
    )
}

/// The canvas of an isolated group.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    /// Its place and size.
    pub rect: IntRect,
    /// The transform its content, filters, clip path and mask are drawn at.
    pub transform: Transform,
    /// The largest canvas its content may take in turn.
    pub max_bbox: IntRect,
}

/// The canvas resvg draws the isolated `group` into, at `transform` (the group's own included)
/// on a drawing whose largest layer is `max_bbox`.
#[must_use]
pub fn layer(group: &Group, transform: Transform, max_bbox: IntRect) -> Option<Layer> {
    let filtered = !group.filters().is_empty();
    // A filter is drawn without the rotation and skew, which are applied when the layer is.
    let rest = if filtered {
        let sx = transform.sx.hypot(transform.ky);
        let sy = transform.kx.hypot(transform.sy);
        Transform::from_row(
            transform.sx / sx,
            transform.ky / sx,
            transform.kx / sy,
            transform.sy / sy,
            0.0,
            0.0,
        )
    } else {
        Transform::identity()
    };
    let inverse = rest.invert()?;
    let max_bbox = max_bbox.to_rect().transform(inverse)?.round_out()?;
    let transform = inverse.pre_concat(transform);
    // usvg 0.51: an empty group has no layer box; nothing to draw, as for a failed transform.
    let bbox = group.layer_bounding_box()?.transform(transform)?;
    let rect = if filtered {
        // The filter region is the canvas: no margin.
        IntRect::from_xywh(
            bbox.x().floor() as i32,
            bbox.y().floor() as i32,
            bbox.width().ceil().max(1.0) as u32,
            bbox.height().ceil().max(1.0) as u32,
        )?
    } else {
        // Two pixels of margin on each side for the anti-aliased edge.
        IntRect::from_xywh(
            (bbox.x().floor() as i32).checked_sub(2)?,
            (bbox.y().floor() as i32).checked_sub(2)?,
            (bbox.width().ceil() as u32).checked_add(4)?,
            (bbox.height().ceil() as u32).checked_add(4)?,
        )?
    };
    let rect = fit(rect, max_bbox)?;
    // The content is shifted to the canvas' corner, as resvg does (`shift_ts`).
    let dx = bbox.x() - (bbox.x() - rect.x() as f32);
    let dy = bbox.y() - (bbox.y() - rect.y() as f32);
    Some(Layer {
        rect,
        transform: Transform::from_translate(-dx, -dy).pre_concat(transform),
        max_bbox,
    })
}

/// The scale and translation filtra draws a filter at on a layer drawn at `transform`
/// (`resvg-0.51.0/src/filter.rs`, `apply`): the rotation and skew are the layer's.
#[must_use]
pub fn filter_transform(transform: Transform) -> filtra::Transform {
    let (sx, sy) = transform.get_scale();
    filtra::Transform::new(sx, sy, transform.tx, transform.ty)
}

/// The pixels `rect` covers at `transform`, as filtra rounds them out (`covered_pixels`).
fn covered(rect: Rect, transform: filtra::Transform) -> Option<IntRect> {
    let drawn = rect.width > 0.0 && rect.height > 0.0;
    if !(drawn && transform.sx.abs() > 0.0 && transform.sy.abs() > 0.0) {
        return None;
    }
    let [x0, x1] = [rect.x, rect.x + rect.width].map(|x| x * transform.sx + transform.tx);
    let [y0, y1] = [rect.y, rect.y + rect.height].map(|y| y * transform.sy + transform.ty);
    IntRect::from_ltrb(
        x0.min(x1).floor() as i32,
        y0.min(y1).floor() as i32,
        x0.max(x1).ceil() as i32,
        y0.max(y1).ceil() as i32,
    )
}

/// The transform and canvas an `feImage` primitive of `subregion` draws its content at: its
/// subregion within the filter's `region` and the layer `canvas` it filters, the content placed
/// at the subregion's corner (`render_image`, `resvg-0.51.0/src/filter.rs`).
#[must_use]
pub fn image(
    subregion: Rect,
    region: Rect,
    transform: filtra::Transform,
    canvas: (u32, u32),
) -> Option<(Transform, (u32, u32))> {
    let bounds = IntRect::from_xywh(0, 0, canvas.0, canvas.1)?;
    let rect = fit(
        covered(subregion, transform)?,
        fit(covered(region, transform)?, bounds)?,
    )?;
    let placed = Transform::from_row(
        transform.sx,
        0.0,
        0.0,
        transform.sy,
        subregion.x * transform.sx + transform.tx - rect.x() as f32,
        subregion.y * transform.sy + transform.ty - rect.y() as f32,
    );
    Some((placed, (rect.width(), rect.height())))
}
