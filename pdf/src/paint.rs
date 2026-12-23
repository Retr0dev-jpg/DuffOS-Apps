//! Paint that is no plain colour: gradients, and tiles that repeat.

use alloc::rc::Rc;

use hayro_interpret::kurbo::Affine;
use hayro_interpret::pattern::{ShadingPattern, TilingPattern};
use pdf_lite::float::Float;

use crate::PageError;
use crate::draw::{Drawing, Shared};
use crate::layer::{CLEAR, Layer, pixel};
use crate::shape::{Area, scales};

/// So many pixels of a gradient are worked out at a time: each takes 16 bytes until
/// it is a colour of the page.
const AT_A_TIME: usize = 1 << 18;
/// A tile that is no larger than this each way is drawn as a whole and kept, even if
/// only a part of it is seen: often many small things have the same tiles.
const KEPT: f64 = 256.0;
/// How often a tile may reach into its neighbours, each way. Tiles that lie on
/// one another more often than that, up to millions of times, are only in files that
/// were made to keep a program busy.
const OVERLAPS: i32 = 16;

/// A gradient of any of the seven kinds, for an area of the page.
pub fn gradient(shading: &ShadingPattern, area: Area, shared: &Shared<'_>) -> Result<Layer, PageError> {
    let mut layer = Layer::new(area, CLEAR, &shared.space)?;
    if area.is_empty() {
        return Ok(layer);
    }
    let encoded = shading.encode();
    let rows = (AT_A_TIME / area.width()).max(1);
    shared.space.room(rows as u64 * area.width() as u64 * 16)?;
    let mut to = layer.pixels.iter_mut();
    for top in (area.top..area.bottom).step_by(rows) {
        if shared.is_over() {
            break;
        }
        let bottom = area.bottom.min(top.saturating_add(rows as i32));
        encoded.sample_texture(Area { top, bottom, ..area }.rect(), 1.0, |colour| {
            if let Some(to) = to.next() {
                *to = pixel(colour);
            }
        });
    }
    Ok(layer)
}

/// Tiles for an area of the page.
pub fn tiles(
    tiling: &TilingPattern<'_>,
    area: Area,
    shared: &Shared<'_>,
) -> Result<Option<Layer>, PageError> {
    let seen = tiling.matrix.inverse().transform_rect_bbox(area.rect());
    if !seen.is_finite() {
        return Ok(None);
    }
    let (x_scale, y_scale) = scales(tiling.matrix);
    let cell = tiling.bbox;
    let across = Steps::new(x_scale, [cell.x0, cell.x1], tiling.x_step, [seen.x0, seen.x1]);
    let down = Steps::new(y_scale, [cell.y0, cell.y1], tiling.y_step, [seen.y0, seen.y1]);
    if across.size.max(down.size) > MOST_A_SIDE {
        shared.space.leave_out();
        return Ok(None);
    }

    let to_tile = Affine::scale_non_uniform(across.scale, down.scale) * Affine::translate((-across.start, -down.start));
    let draw = || {
        let size = Area { left: 0, top: 0, right: across.size as i32, bottom: down.size as i32 };
        let mut drawing = Drawing::on(Layer::new(size, CLEAR, &shared.space)?, shared);
        for j in down.copies[0]..=down.copies[1] {
            for i in across.copies[0]..=across.copies[1] {
                let to_copy = Affine::translate((f64::from(i) * across.step, f64::from(j) * down.step));
                tiling.interpret(&mut drawing, to_tile * to_copy);
            }
        }
        Ok(drawing.finish())
    };
    let place = tiling.matrix * to_tile.inverse();
    let tile = if across.repeats && down.repeats { shared.tile(tiling, draw)? } else { draw()?.map(Rc::new) };
    let Some(tile) = tile else { return Ok(None) };

    // A tile that only has to be put down pixel for pixel stays as sharp as it is.
    let [a, b, c, d, ..] = place.as_coeffs().map(f64::abs);
    let is = |number: f64, whole: f64| (number - whole).abs() < 1e-3;
    let straight = is(a, 1.0) && is(d, 1.0) && is(b, 0.0) && is(c, 0.0);
    let turned = is(a, 0.0) && is(d, 0.0) && is(b, 1.0) && is(c, 1.0);
    let repeats = across.repeats || down.repeats;
    tile.spread(place, repeats, !(straight || turned), area, &shared.space).map(Some)
}

/// A tile, or what is seen of it, has at most so many pixels each way.
const MOST_A_SIDE: f64 = 8192.0;

/// The tiles in one direction.
struct Steps {
    /// Where the first pixel of the drawn tile is, and how many pixels there are for a
    /// step of 1: rounded so that the distance from tile to tile is a number of whole
    /// pixels.
    start: f64,
    scale: f64,
    size: f64,
    /// From tile to tile.
    step: f64,
    /// Which copies reach into what is drawn.
    copies: [i32; 2],
    repeats: bool,
}

impl Steps {
    fn new(scale: f64, cell: [f64; 2], step: f32, seen: [f64; 2]) -> Self {
        let step = f64::from(step.abs());
        let scale = Float::round(step * scale).max(1.0) / step;
        let size = Float::round(step * scale);
        if seen[1] - seen[0] >= step || size <= KEPT {
            let before = (Float::floor((cell[0] - cell[1]) / step) + 1.0).max(-f64::from(OVERLAPS));
            return Self { start: cell[0], scale, size, step, copies: [before as i32, 0], repeats: true };
        }
        // The tiles are farther apart than what is seen is wide: only that is drawn.
        let start = cell[0] + Float::floor((seen[0] - cell[0]) * scale) / scale;
        let first = Float::ceil((seen[0] - cell[1]) / step) as i32;
        let last = Float::floor((seen[1] - cell[0]) / step) as i32;
        Self {
            start,
            scale,
            size: Float::ceil((seen[1] - start) * scale).max(1.0),
            step,
            copies: [first.max(last.saturating_sub(OVERLAPS)), last],
            repeats: false,
        }
    }
}
