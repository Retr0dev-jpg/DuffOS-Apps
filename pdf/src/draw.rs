//! Draws what the interpreter says of a page.

use alloc::collections::BTreeMap;
use alloc::rc::{Rc, Weak};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::sync::atomic::{AtomicU32, Ordering};

use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::kurbo::{Affine, BezPath, Rect, Shape as _};
use hayro_interpret::pattern::{Pattern, TilingPattern};
use hayro_interpret::{
    BlendMode, CacheKey, ClipPath, Device, DrawMode, DrawProps, FillRule, Image, ImageData, ImageDrawProps, LumaData,
    MaskType, Paint, SoftMask, StrokeProps,
};
use pdf_lite::float::Float;

use crate::PageError;
use crate::layer::{CLEAR, Layer, Mask, Source, Way, lay, part_of_pixel, pixel};
use crate::letters::Letters;
use crate::memory::{Kept, Space};
use crate::paint;
use crate::picture::{Axis, Covering, Kind, Opaque, Together, room_for, scale};
use crate::shape::{Area, Cover, Placed, as_line, scales, straight_line, straight_rect};

/// Lines are at least so many pixels wide, or they would be hard to see. Those that
/// letters are drawn with may be thinner: they would all look bold.
const THINNEST_LINE: f64 = 1.0;
const THINNEST_LETTER_LINE: f64 = 0.25;
/// From this size on the pixels of a picture that is enlarged are seen: it is
/// enlarged on purpose, as with the squares of a code. Below it the colours run into
/// each other.
const SEEN_FROM: f64 = 4.0;

type Done = Result<(), PageError>;

/// Masks and tiles that have been drawn, by the key the interpreter gives them. Many
/// things in a row have the same ones; but a page can have a hundred of them as large as
/// itself, so they are given up when the memory is wanted.
#[derive(Default)]
struct Drawn {
    /// With the area of the sheet the mask was wanted for, since it is no larger.
    masks: RefCell<BTreeMap<(u128, Area), Rc<Mask>>>,
    tiles: RefCell<BTreeMap<u128, Option<Rc<Layer>>>>,
}

impl Kept for Drawn {
    fn give_up(&self) -> bool {
        let masks = core::mem::take(&mut *self.masks.borrow_mut());
        let tiles = core::mem::take(&mut *self.tiles.borrow_mut());
        !(masks.is_empty() && tiles.is_empty())
    }
}

/// What a drawing has in common with those of its tiles and masks.
pub struct Shared<'s> {
    pub space: Space,
    letters: &'s Letters,
    drawn: Rc<Drawn>,
    /// How often the interpreter has said that something cannot be shown.
    warnings: &'s AtomicU32,
    /// Asked before every step whether to go on.
    stop: &'s dyn Fn() -> bool,
    end: Cell<Option<PageError>>,
}

impl<'s> Shared<'s> {
    pub fn new(space: Space, letters: &'s Letters, warnings: &'s AtomicU32, stop: &'s dyn Fn() -> bool) -> Self {
        let drawn = Rc::<Drawn>::default();
        let kept: Weak<Drawn> = Rc::downgrade(&drawn);
        space.may_give_up(kept);
        Self { space, letters, drawn, warnings, stop, end: Cell::new(None) }
    }

    /// Whether nothing more is to be drawn: `end` says why.
    pub fn is_over(&self) -> bool {
        if self.end.get().is_none() && (self.stop)() {
            self.end.set(Some(PageError::Stopped));
        }
        self.end.get().is_some()
    }

    pub fn end(&self) -> Done {
        self.end.get().map_or(Ok(()), Err)
    }

    /// The tile that has been drawn already, or a new one.
    pub fn tile(
        &self,
        tiling: &TilingPattern<'_>,
        draw: impl FnOnce() -> Result<Option<Layer>, PageError>,
    ) -> Result<Option<Rc<Layer>>, PageError> {
        let key = tiling.cache_key();
        if let Some(tile) = self.drawn.tiles.borrow().get(&key) {
            return Ok(tile.clone());
        }
        let tile = draw()?.map(Rc::new);
        self.drawn.tiles.borrow_mut().insert(key, tile.clone());
        Ok(tile)
    }

    fn mask(&self, mask: &SoftMask<'_>, area: Area) -> Result<Rc<Mask>, PageError> {
        let key = (mask.cache_key(), area);
        if let Some(mask) = self.drawn.masks.borrow().get(&key) {
            return Ok(mask.clone());
        }
        let mut drawing = Drawing::within(area, self);
        mask.interpret(&mut drawing);
        self.end()?;

        // What the group does not cover is as bright as the colour behind it.
        let bright = mask.mask_type() == MaskType::Luminosity;
        let behind = if bright { pixel(mask.background_color().to_rgba().components()) } else { CLEAR };
        let value = |colour: u32| {
            let alpha = (colour >> 24) as u8;
            if !bright {
                return alpha;
            }
            let [red, green, blue, _] = (colour + part_of_pixel(behind, 255 - alpha)).to_le_bytes().map(u32::from);
            ((77 * red + 151 * green + 28 * blue + 128) >> 8) as u8
        };
        let mut cover = Cover::whole(Area::NOTHING);
        if let Some(layer) = drawing.finish() {
            cover = Cover::new(layer.area, &self.space)?;
            cover.parts_mut().iter_mut().zip(&*layer.pixels).for_each(|(part, colour)| *part = value(*colour));
        }
        let mut outside = [value(CLEAR)];
        if let Some(function) = mask.transfer_function() {
            function.apply_to(cover.parts_mut());
            function.apply_to(&mut outside);
        }
        let mask = Rc::new(Mask { cover, outside: outside[0] });
        self.drawn.masks.borrow_mut().insert(key, mask.clone());
        Ok(mask)
    }
}

/// What may be drawn on: the area, and the parts of its pixels if the edge does not
/// run along pixels.
#[derive(Clone)]
struct Clip {
    area: Area,
    cover: Option<Rc<Cover>>,
}

/// Something that is drawn by itself first, and then laid on what is below as a
/// whole.
struct Group {
    /// The largest area it can have.
    area: Area,
    /// As much of it as has been needed so far.
    layer: Option<Layer>,
    /// There is nothing to be done with it as a whole: all goes straight to what is
    /// below. That is so for nearly every picture.
    is_open: bool,
    /// How many clips there were when it began.
    clips: usize,
    strength: u8,
    blend: BlendMode,
    mask: Option<Rc<Mask>>,
}

/// A sheet that is being drawn on: that of the page, a tile or a mask.
pub struct Drawing<'s> {
    shared: &'s Shared<'s>,
    /// The first group is the sheet itself.
    groups: Vec<Group>,
    /// There is always one.
    clips: Vec<Clip>,
    /// Whether this is a letter that is a drawing of its own.
    in_letter: bool,
}

/// What a shape is painted with, once it is known where.
enum Ready {
    Colour(u32),
    Layer(Layer, u8),
}

impl<'s> Drawing<'s> {
    /// A sheet of that size, on which nothing takes memory as long as nothing is drawn.
    pub fn within(area: Area, shared: &'s Shared<'s>) -> Self {
        let sheet = Group {
            area,
            layer: None,
            is_open: false,
            clips: 1,
            strength: 255,
            blend: BlendMode::Normal,
            mask: None,
        };
        Self { shared, groups: vec![sheet], clips: vec![Clip { area, cover: None }], in_letter: false }
    }

    /// A sheet that is there already.
    pub fn on(layer: Layer, shared: &'s Shared<'s>) -> Self {
        let mut drawing = Self::within(layer.area, shared);
        drawing.groups[0].layer = Some(layer);
        drawing
    }

    /// What has been drawn, if there is anything.
    pub fn finish(mut self) -> Option<Layer> {
        self.groups.swap_remove(0).layer
    }

    /// Does one step, unless it is over.
    fn step(&mut self, step: impl FnOnce(&mut Self) -> Done) {
        if self.shared.is_over() {
            return;
        }
        if let Err(error) = step(self) {
            self.shared.end.set(Some(error));
        }
    }

    fn clip(&self) -> &Clip {
        &self.clips[self.clips.len() - 1]
    }

    /// Lays a shape on the top layer. `rows` are the parts of its pixels, in the
    /// area.
    fn lay<'c>(
        &mut self,
        area: Area,
        cover: impl Fn(i32) -> Option<&'c [u8]>,
        source: Source<'_>,
        strength: u8,
        blend: BlendMode,
        mask: Option<&Mask>,
    ) -> Done {
        let clip = &self.clips[self.clips.len() - 1];
        let seen = area.meet(clip.area);
        if seen.is_empty() {
            return Ok(());
        }
        let space = &self.shared.space;
        let top = self.groups.iter_mut().rfind(|group| !group.is_open);
        let Some(group) = top else { return Ok(()) };
        let layer = match &mut group.layer {
            Some(layer) if layer.area.holds(seen) => layer,
            layer => {
                let grown = match &layer {
                    Some(layer) => layer.grown(larger(layer.area, seen).meet(group.area), space)?,
                    None => Layer::new(seen, CLEAR, space)?,
                };
                layer.insert(grown)
            }
        };
        let skipped = (seen.left - area.left) as usize;
        let rows = |y: i32| cover(y).map(|row| &row[skipped..]);
        lay(layer, seen, rows, source, &Way { blend, strength, clip: clip.cover.as_deref(), mask }, space)
    }

    /// The colours for a shape that covers the area.
    fn ready(&mut self, paint: &Paint<'_>, area: Area) -> Result<Option<Ready>, PageError> {
        let area = area.meet(self.clip().area);
        Ok(match paint {
            Paint::Color(colour) => Some(Ready::Colour(pixel(colour.to_rgba().components()))),
            Paint::Pattern(_) if area.is_empty() => None,
            Paint::Pattern(pattern) => match &**pattern {
                Pattern::Shading(shading) => {
                    Some(Ready::Layer(paint::gradient(shading, area, self.shared)?, 255))
                }
                Pattern::Tiling(tiling) => paint::tiles(tiling, area, self.shared)?
                    .map(|layer| Ready::Layer(layer, (tiling.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)),
            },
        })
    }

    /// Paints shapes that are painted as one, each of them at its place.
    fn paint(&mut self, shapes: &[Placed], paint: &Paint<'_>, blend: BlendMode, mask: Option<&SoftMask<'_>>) -> Done {
        let area = shapes.iter().map(Placed::area).fold(Area::NOTHING, Area::join).meet(self.clip().area);
        if area.is_empty() {
            return Ok(());
        }
        // A gradient can have an edge of its own.
        let edge = match paint {
            Paint::Pattern(pattern) => match &**pattern {
                Pattern::Shading(shading) => shading.shading.clip_path.as_ref(),
                Pattern::Tiling(_) => None,
            },
            Paint::Color(_) => None,
        };
        if let Some(edge) = edge {
            self.narrow(edge, FillRule::NonZero)?;
        }
        let mask = self.mask(mask)?;
        if let Some(ready) = self.ready(paint, area)? {
            let (source, strength) = match &ready {
                Ready::Colour(colour) => (Source::Colour(*colour), 255),
                Ready::Layer(layer, strength) => (Source::Layer(layer), *strength),
            };
            for shape in shapes {
                self.lay(shape.area(), |y| shape.row(y), source, strength, blend, mask.as_deref())?;
            }
        }
        if edge.is_some() {
            self.clips.pop();
        }
        Ok(())
    }

    fn mask(&self, mask: Option<&SoftMask<'_>>) -> Result<Option<Rc<Mask>>, PageError> {
        mask.map(|mask| self.shared.mask(mask, self.groups[0].area)).transpose()
    }

    /// Puts a clip on those there are.
    fn narrow(&mut self, path: &BezPath, rule: FillRule) -> Done {
        if let Some(rect) = straight_rect(path, Affine::IDENTITY) {
            self.narrow_to(rect);
            return Ok(());
        }
        let space = &self.shared.space;
        let clip = self.clip();
        let mut cover = Cover::of_path(path, Affine::IDENTITY, rule, clip.area, space)?;
        if let Some(outer) = &clip.cover {
            cover.narrow(outer, space)?;
        }
        self.clips.push(Clip { area: cover.area, cover: Some(Rc::new(cover)) });
        Ok(())
    }

    /// The same for a rectangle. Its edge runs along pixels: next to it is often
    /// another one, and between them there would be a line.
    fn narrow_to(&mut self, rect: Rect) {
        let clip = self.clip();
        let clip = Clip { area: clip.area.meet(Area::around(rect)), cover: clip.cover.clone() };
        self.clips.push(clip);
    }

    fn fill(&mut self, path: &BezPath, props: &DrawProps<'_>, rule: FillRule) -> Done {
        let (limits, space) = (self.clip().area, &self.shared.space);
        let cover = match straight_rect(path, props.transform) {
            Some(rect) => Cover::of_rect(as_line(rect), limits, space)?,
            None => Cover::of_path(path, props.transform, rule, limits, space)?,
        };
        self.paint(&[cover.into()], &props.paint, props.blend_mode, props.soft_mask.as_ref())
    }

    fn line(&mut self, path: &BezPath, place: Affine, props: &DrawProps<'_>, line: &StrokeProps, thinnest: f64) -> Done {
        let (limits, space) = (self.clip().area, &self.shared.space);
        let cover = match straight_line(path, place, line) {
            Some(rect) => Cover::of_rect(as_line(rect), limits, space)?,
            None => Cover::of_line(path, place, line, thinnest, limits, space)?,
        };
        self.paint(&[cover.into()], &props.paint, props.blend_mode, props.soft_mask.as_ref())
    }

    /// Letters that are filled. Those of a font are painted together at the end, since
    /// they have the same paint.
    fn letters<'a>(&mut self, run: &GlyphRun<'_, 'a>, props: &DrawProps<'a>) -> Done {
        let mut shapes = Vec::new();
        for glyph in run.glyphs() {
            let place = props.transform * glyph.transform();
            match &**glyph {
                Glyph::Outline(outline) => {
                    let shape = match self.shared.letters.letter(outline, place) {
                        Some(shape) => shape,
                        None => {
                            let (limits, space) = (self.clip().area, &self.shared.space);
                            let cover = Cover::of_path(&outline.outline(), place, FillRule::NonZero, limits, space)?;
                            cover.into()
                        }
                    };
                    shapes.push(shape);
                }
                Glyph::Type3(drawn) => self.drawn_letter(drawn, glyph.transform(), props),
            }
        }
        self.paint(&shapes, &props.paint, props.blend_mode, props.soft_mask.as_ref())
    }

    fn drawn_letter<'a>(&mut self, letter: &hayro_interpret::font::Type3Glyph<'a>, place: Affine, props: &DrawProps<'a>) {
        let before = core::mem::replace(&mut self.in_letter, true);
        letter.interpret(self, props.transform, place, &props.paint);
        self.in_letter = before;
    }

    fn picture(&mut self, image: &Image<'_, '_>, props: &ImageDrawProps<'_>) -> Done {
        let size = Rect::new(0.0, 0.0, image.width().into(), image.height().into());
        let area = Area::around(props.transform.transform_rect_bbox(size)).meet(self.clip().area);
        if area.is_empty() {
            return Ok(());
        }
        // Some kinds can be unpacked in a smaller size, which is faster.
        let (across, down) = scales(props.transform);
        let wanted = |scale: f64, pixels: u32| Float::ceil(scale * f64::from(pixels)).max(1.0) as u32;
        let wanted = (wanted(across, image.width()), wanted(down, image.height()));
        let mask = self.mask(props.soft_mask.as_ref())?;
        if room_for(image, wanted, &self.shared.space).is_err() {
            self.shared.space.leave_out();
            return Ok(());
        }
        let warnings = self.shared.warnings.load(Ordering::Relaxed);
        let mut done = None;
        match image {
            Image::Stencil(stencil) => stencil.with_stencil(
                |cover, paint| {
                    done = Some(self.stencil(&cover, props, area).and_then(|cover| {
                        let Some(ready) = self.ready(paint, area)? else { return Ok(()) };
                        let (source, strength) = match &ready {
                            Ready::Colour(colour) => (Source::Colour(*colour), 255),
                            Ready::Layer(layer, strength) => (Source::Layer(layer), *strength),
                        };
                        self.lay(area, |y| cover.row(y), source, strength, props.blend_mode, mask.as_deref())
                    }));
                },
                Some(wanted),
            ),
            Image::Raster(raster) => raster.with_rgba(
                |colours, alpha| {
                    done = Some(self.raster(&colours, alpha.as_ref(), props, area).and_then(|(layer, cover)| {
                        let source = Source::Layer(&layer);
                        self.lay(area, |y| cover.row(y), source, 255, props.blend_mode, mask.as_deref())
                    }));
                },
                Some(wanted),
            ),
        }
        done.unwrap_or_else(|| {
            // There was nothing in it that could be shown. The interpreter does not say so each
            // time, and it is to be counted once.
            if self.shared.warnings.load(Ordering::Relaxed) == warnings {
                self.shared.space.leave_out();
            }
            Ok(())
        })
    }

    /// What a picture covers that is only a cover.
    fn stencil(&self, cover: &LumaData, props: &ImageDrawProps<'_>, area: Area) -> Result<Cover, PageError> {
        let space = &self.shared.space;
        let place = Place::new(props.transform, cover.scale_factors, [cover.width, cover.height], cover.interpolate);
        // Small pictures of letters have no whole pixels to spare at their edges.
        let kind = if self.in_letter { Kind::Exact } else { Kind::Mean };
        let mut to = Cover::new(area, space)?;
        let layer = place.scaled(&Covering(cover), kind, area, space)?;
        to.parts_mut().iter_mut().zip(&*layer.pixels).for_each(|(part, colour)| *part = (colour >> 24) as u8);
        to.narrow(&place.edge(area, space)?, space)?;
        Ok(to)
    }

    /// The colours of a picture, and its edge.
    fn raster(
        &self,
        colours: &ImageData,
        alpha: Option<&LumaData>,
        props: &ImageDrawProps<'_>,
        area: Area,
    ) -> Result<(Layer, Cover), PageError> {
        let space = &self.shared.space;
        let size = [colours.width(), colours.height()];
        let place = Place::new(props.transform, colours.scale_factors(), size, colours.interpolate());
        let edge = place.edge(area, space)?;
        let layer = match alpha {
            None => place.scaled(&Opaque(colours), Kind::Mean, area, space)?,
            Some(alpha) if [alpha.width, alpha.height] == size => {
                place.scaled(&Together(colours, alpha), Kind::Mean, area, space)?
            }
            // The two have different pixels, but the same place on the page.
            Some(alpha) => {
                let mut layer = place.scaled(&Opaque(colours), Kind::Mean, area, space)?;
                let whole = props.transform
                    * Affine::scale_non_uniform(
                        f64::from(size[0]) * f64::from(colours.scale_factors().0) / f64::from(alpha.width),
                        f64::from(size[1]) * f64::from(colours.scale_factors().1) / f64::from(alpha.height),
                    );
                let place = Place::new(whole, (1.0, 1.0), [alpha.width, alpha.height], alpha.interpolate);
                let alpha = place.scaled(&Covering(alpha), Kind::Mean, area, space)?;
                for (colour, alpha) in layer.pixels.iter_mut().zip(&*alpha.pixels) {
                    *colour = part_of_pixel(*colour, (alpha >> 24) as u8);
                }
                layer
            }
        };
        Ok((layer, edge))
    }
}

/// Where the pixels of a picture are on the page.
struct Place {
    transform: Affine,
    size: [u32; 2],
    is_smooth: bool,
}

impl Place {
    fn new(transform: Affine, factors: (f32, f32), size: [u32; 2], is_smooth: bool) -> Self {
        let transform = transform * Affine::scale_non_uniform(factors.0.into(), factors.1.into());
        Self { transform, size, is_smooth }
    }

    /// What it covers. A picture that stands straight covers every pixel it touches.
    fn edge(&self, area: Area, space: &Space) -> Result<Cover, PageError> {
        let whole = Rect::new(0.0, 0.0, self.size[0].into(), self.size[1].into());
        let path = whole.to_path(0.1);
        if self.is_straight() {
            return Ok(Cover::whole(area));
        }
        let mut cover = Cover::new(area, space)?;
        let inside = Cover::of_path(&path, self.transform, FillRule::NonZero, area, space)?;
        for y in inside.area.top..inside.area.bottom {
            let from = (y - area.top) as usize * area.width() + (inside.area.left - area.left) as usize;
            if let Some(row) = inside.row(y) {
                cover.parts_mut()[from..][..row.len()].copy_from_slice(row);
            }
        }
        Ok(cover)
    }

    /// Whether its sides are upright and level, though perhaps not in this order.
    fn is_straight(&self) -> bool {
        let [a, b, c, d, ..] = self.transform.as_coeffs();
        let [width, height] = self.size.map(f64::from);
        // Less than a fraction of a pixel from the one end to the other.
        let is_nothing = |across: f64, down: f64| across.abs() * width < 0.01 && down.abs() * height < 0.01;
        is_nothing(b, c) || is_nothing(a, d)
    }

    /// How a picture is scaled along one of its sides.
    fn kind(&self, scale: f64, otherwise: Kind) -> Kind {
        let is_enlarged = scale > 1.0;
        if is_enlarged && (self.is_smooth || scale < SEEN_FROM) { Kind::Smooth } else { otherwise }
    }

    /// The pixels of the page it is on.
    fn scaled(&self, rows: &impl crate::picture::Rows, kind: Kind, area: Area, space: &Space) -> Result<Layer, PageError> {
        let [a, b, c, d, right, down] = self.transform.as_coeffs();
        let [width, height] = self.size;
        let mut layer = Layer::new(area, CLEAR, space)?;
        let across = area.width();
        if self.is_straight() {
            let is_turned = a.abs() < b.abs();
            let (x_scale, y_scale) = if is_turned { (b, c) } else { (a, d) };
            // Along the rows of the picture, and across them.
            let (rows_on, columns_on) = if is_turned {
                ((area.top..area.bottom, down), (area.left..area.right, right))
            } else {
                ((area.left..area.right, right), (area.top..area.bottom, down))
            };
            let axis = |(range, start): (core::ops::Range<i32>, f64), scale: f64, length: u32| {
                Axis::new(range, -start / scale, 1.0 / scale, length, self.kind(scale.abs(), kind))
            };
            let (along, over) = (axis(rows_on, x_scale, width), axis(columns_on, y_scale, height));
            let pixels = &mut layer.pixels;
            scale(rows, &along, &over, space, |x, y, colour| {
                let (x, y) = if is_turned { (y, x) } else { (x, y) };
                pixels[y * across + x] = colour;
            })?;
            return Ok(layer);
        }

        // A picture that is turned gets its size on the page first, as far as it is seen,
        // and is turned then.
        let (x_scale, y_scale) = scales(self.transform);
        let back = self.transform.inverse();
        if !back.is_finite() {
            return Ok(layer);
        }
        let smaller = [x_scale.min(1.0), y_scale.min(1.0)];
        let sizes = [width, height].map(f64::from);
        let whole = [0, 1].map(|side| Float::ceil(sizes[side] * smaller[side]).max(1.0));
        let factor = [0, 1].map(|side| whole[side] / sizes[side]);
        let seen = (Affine::scale_non_uniform(factor[0], factor[1]) * back).transform_rect_bbox(area.rect());
        let limits = Area { left: 0, top: 0, right: whole[0] as i32, bottom: whole[1] as i32 };
        let seen = Area::around(seen.inflate(2.0, 2.0)).meet(limits);
        if seen.is_empty() {
            return Ok(layer);
        }
        let mut upright = Layer::new(seen, CLEAR, space)?;
        let axis = |range, side: usize| Axis::new(range, 0.0, 1.0 / factor[side], self.size[side], Kind::Mean);
        let (along, over) = (axis(seen.left..seen.right, 0), axis(seen.top..seen.bottom, 1));
        let pixels = &mut upright.pixels;
        scale(rows, &along, &over, space, |x, y, colour| pixels[y * seen.width() + x] = colour)?;
        let place = self.transform
            * Affine::scale_non_uniform(1.0 / factor[0], 1.0 / factor[1])
            * Affine::translate((f64::from(seen.left), f64::from(seen.top)));
        let is_smooth = self.is_smooth || x_scale.max(y_scale) < SEEN_FROM;
        upright.spread(place, false, is_smooth, area, space)
    }
}

/// An area that holds both, and has room on the sides on which it had to grow: a
/// layer is not to be copied for each of the letters on it.
fn larger(area: Area, by: Area) -> Area {
    let both = area.join(by);
    let (width, height) = (both.width() as i32 / 2, both.height() as i32 / 2);
    Area {
        left: if both.left < area.left { both.left - width } else { both.left },
        top: if both.top < area.top { both.top - height } else { both.top },
        right: if both.right > area.right { both.right + width } else { both.right },
        bottom: if both.bottom > area.bottom { both.bottom + height } else { both.bottom },
    }
}

impl<'a> Device<'a> for Drawing<'_> {
    fn is_over(&self) -> bool {
        self.shared.is_over()
    }

    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        self.step(|drawing| {
            if let DrawMode::Fill(rule) | DrawMode::FillAndStroke(rule, _) = mode {
                drawing.fill(path, &props, *rule)?;
            }
            if let DrawMode::Stroke(line) | DrawMode::FillAndStroke(_, line) = mode {
                drawing.line(path, props.transform, &props, line, THINNEST_LINE)?;
            }
            Ok(())
        });
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        // There has to be one that can be taken away again, whatever happens.
        let before = self.clips.len();
        self.step(|drawing| drawing.narrow(&clip.path, clip.fill));
        if self.clips.len() == before {
            self.clips.push(Clip { area: Area::NOTHING, cover: None });
        }
    }

    fn push_clip_rect(&mut self, rect: &Rect) {
        self.narrow_to(*rect);
    }

    fn pop_clip(&mut self) {
        // Those that were there before the group stay as long as it does.
        if self.clips.len() > self.groups[self.groups.len() - 1].clips {
            self.clips.pop();
        }
    }

    fn push_transparency_group(
        &mut self,
        opacity: f32,
        mask: Option<SoftMask<'a>>,
        blend: BlendMode,
        isolated: bool,
        _knockout: bool,
    ) {
        let is_open = opacity >= 1.0 && mask.is_none() && blend == BlendMode::Normal && !isolated;
        let area = self.clip().area;
        if !is_open {
            // The clip there is comes in when the group is laid on what is below, once.
            self.clips.push(Clip { area, cover: None });
        }
        self.groups.push(Group {
            area,
            layer: None,
            is_open,
            clips: self.clips.len(),
            strength: (opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            blend,
            mask: None,
        });
        self.step(|drawing| {
            let mask = drawing.mask(mask.as_ref())?;
            if let Some(group) = drawing.groups.last_mut() {
                group.mask = mask;
            }
            Ok(())
        });
    }

    fn pop_transparency_group(&mut self) {
        if self.groups.len() < 2 {
            return;
        }
        let Some(group) = self.groups.pop() else { return };
        if group.is_open {
            return;
        }
        self.clips.truncate(group.clips - 1);
        if let Some(layer) = group.layer {
            let source = Source::Layer(&layer);
            self.step(|drawing| {
                drawing.lay(layer.area, |_| None, source, group.strength, group.blend, group.mask.as_deref())
            });
        }
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        self.step(|drawing| match mode {
            DrawMode::Invisible => Ok(()),
            DrawMode::Fill(_) => drawing.letters(run, &props),
            DrawMode::Stroke(line) | DrawMode::FillAndStroke(_, line) => {
                if let DrawMode::FillAndStroke(..) = mode {
                    drawing.letters(run, &props)?;
                }
                for glyph in run.glyphs() {
                    match &**glyph {
                        Glyph::Outline(outline) => {
                            let path = glyph.transform() * outline.outline();
                            drawing.line(&path, props.transform, &props, line, THINNEST_LETTER_LINE)?;
                        }
                        Glyph::Type3(drawn) => drawing.drawn_letter(drawn, glyph.transform(), &props),
                    }
                }
                Ok(())
            }
        });
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        self.step(|drawing| drawing.picture(&image, &props));
    }
}
