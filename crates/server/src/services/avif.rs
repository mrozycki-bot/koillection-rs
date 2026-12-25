//! Decoding of AVIF images. The `image` crate can decode them too, but it has no limit for the size,
//! ignores rotation, and cannot read images that consist of tiles.
//!
//! An AVIF file is a container (ISO 14496-12 and 23008-12) of AV1 images: the picture itself, its
//! transparency, and possibly the tiles of both. This module reads the container, dav1d decodes AV1.

use std::ops::Range;

use dav1d::pixel::YUVRange;
use dav1d::{Decoder, Picture, PixelLayout, PlanarImageComponent, Settings};
use image::error::{DecodingError, LimitError, LimitErrorKind};
use image::metadata::Orientation;
use image::{DynamicImage, ImageError, ImageFormat, ImageResult, RgbImage, RgbaImage};

type Result<T> = std::result::Result<T, &'static str>;

const DAMAGED: &str = "The AVIF image is damaged";
const UNSUPPORTED: &str = "The AVIF image uses unsupported features";
/// Photos of 100 megapixels need about 400 tiles, and twice as many items with transparency.
const MAX_ITEMS: usize = 4096;
/// The `image` crate has the same limit for other formats: 512 MiB with 4 bytes per pixel.
const MAX_PIXELS: u64 = 1 << 27;

/// Width and height as they are stored, before the image is turned.
pub fn dimensions(bytes: &[u8]) -> ImageResult<(u32, u32)> {
    let read = || {
        let container = Container::parse(bytes)?;
        container.dimensions(container.primary)
    };
    read().map_err(decoding_error)
}

/// Decodes an image and turns or mirrors it as the container says. EXIF data in AVIF images does not
/// count for that. Colors get 8 bits, whatever the image has.
pub fn decode(bytes: &[u8]) -> ImageResult<DynamicImage> {
    let (width, height) = dimensions(bytes)?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ImageError::Limits(LimitError::from_kind(
            LimitErrorKind::InsufficientMemory,
        )));
    }
    let read = || {
        let container = Container::parse(bytes)?;
        let mut image = container.decode(width, height)?;
        for orientation in container.orientations()? {
            image.apply_orientation(orientation);
        }
        Ok(image)
    };
    read().map_err(decoding_error)
}

fn decoding_error(reason: &'static str) -> ImageError {
    ImageError::Decoding(DecodingError::new(ImageFormat::Avif.into(), reason))
}

/// Reads data from start to end. Reading more than there is means that the image is damaged.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len).ok_or(DAMAGED)?;
        self.0 = rest;
        Ok(taken)
    }

    /// A big-endian number of up to 8 bytes.
    fn number(&mut self, len: usize) -> Result<u64> {
        Ok(self
            .take(len)?
            .iter()
            .fold(0, |n, byte| n << 8 | u64::from(*byte)))
    }

    fn size(&mut self, len: usize) -> Result<usize> {
        usize::try_from(self.number(len)?).map_err(|_| DAMAGED)
    }

    fn name(&mut self) -> Result<[u8; 4]> {
        self.take(4)?.try_into().map_err(|_| DAMAGED)
    }

    /// The version and flags at the start of many boxes.
    fn version(&mut self) -> Result<(u8, u32)> {
        let value = self.number(4)? as u32;
        Ok(((value >> 24) as u8, value & 0xFF_FFFF))
    }

    /// The name and content of the next box, or `None` at the end.
    fn next_box(&mut self) -> Result<Option<([u8; 4], Reader<'a>)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let size = self.size(4)?;
        let name = self.name()?;
        let content = match size {
            0 => self.0.len(),
            1 => self.size(8)?.checked_sub(16).ok_or(DAMAGED)?,
            _ => size.checked_sub(8).ok_or(DAMAGED)?,
        };
        Ok(Some((name, Reader(self.take(content)?))))
    }
}

/// Where the content of an item is.
struct Location<'a> {
    item: u32,
    in_idat: bool,
    base: usize,
    offset_size: usize,
    length_size: usize,
    index_size: usize,
    extents: &'a [u8],
}

struct Reference {
    kind: [u8; 4],
    from: u32,
    to: Vec<u32>,
}

struct Property<'a> {
    name: [u8; 4],
    content: Reader<'a>,
}

struct Association {
    item: u32,
    /// Position in the list of properties.
    property: usize,
    essential: bool,
}

#[derive(Default)]
struct Container<'a> {
    file: &'a [u8],
    idat: &'a [u8],
    primary: u32,
    types: Vec<(u32, [u8; 4])>,
    locations: Vec<Location<'a>>,
    references: Vec<Reference>,
    properties: Vec<Property<'a>>,
    associations: Vec<Association>,
}

struct Grid {
    columns: usize,
    rows: usize,
    width: u32,
    height: u32,
}

impl<'a> Container<'a> {
    fn parse(file: &'a [u8]) -> Result<Self> {
        let mut container = Container {
            file,
            ..Default::default()
        };
        let mut boxes = Reader(file);
        let mut meta = loop {
            match boxes.next_box()?.ok_or(DAMAGED)? {
                (name, content) if &name == b"meta" => break content,
                _ => {}
            }
        };
        meta.version()?;
        while let Some((name, mut content)) = meta.next_box()? {
            match &name {
                b"pitm" => {
                    let (version, _) = content.version()?;
                    container.primary = content.number(id_size(version == 0))? as u32;
                }
                b"iinf" => container.read_types(content)?,
                b"iloc" => container.read_locations(content)?,
                b"iref" => container.read_references(content)?,
                b"iprp" => container.read_properties(content)?,
                b"idat" => container.idat = content.0,
                _ => {}
            }
        }
        Ok(container)
    }

    fn read_types(&mut self, mut content: Reader<'a>) -> Result<()> {
        let (version, _) = content.version()?;
        content.number(id_size(version == 0))?;
        while let Some((name, mut entry)) = content.next_box()? {
            let (version, _) = entry.version()?;
            if &name != b"infe" || version < 2 {
                continue;
            }
            let item = entry.number(id_size(version == 2))? as u32;
            entry.take(2)?;
            push(&mut self.types, (item, entry.name()?))?;
        }
        Ok(())
    }

    fn read_locations(&mut self, mut content: Reader<'a>) -> Result<()> {
        let (version, _) = content.version()?;
        if version > 2 {
            return Err(UNSUPPORTED);
        }
        let sizes = content.size(2)?;
        let [offset_size, length_size, base_size, index_size] =
            [12, 8, 4, 0].map(|shift| sizes >> shift & 0xF);
        let index_size = if version == 0 { 0 } else { index_size };
        if [offset_size, length_size, base_size, index_size]
            .iter()
            .any(|size| ![0, 4, 8].contains(size))
        {
            return Err(DAMAGED);
        }
        for _ in 0..content.number(id_size(version < 2))? {
            let item = content.number(id_size(version < 2))? as u32;
            let method = if version == 0 { 0 } else { content.number(2)? };
            let other_file = content.number(2)? != 0;
            let base = content.size(base_size)?;
            let count = content.size(2)?;
            let extents = content.take(count * (index_size + offset_size + length_size))?;
            // Items that are not needed may use other methods
            if method & 0xF > 1 || other_file {
                continue;
            }
            let location = Location {
                item,
                in_idat: method & 0xF == 1,
                base,
                offset_size,
                length_size,
                index_size,
                extents,
            };
            push(&mut self.locations, location)?;
        }
        Ok(())
    }

    fn read_references(&mut self, mut content: Reader<'a>) -> Result<()> {
        let (version, _) = content.version()?;
        let id_size = id_size(version == 0);
        while let Some((kind, mut entry)) = content.next_box()? {
            let from = entry.number(id_size)? as u32;
            let count = entry.size(2)?;
            if count > MAX_ITEMS {
                return Err(UNSUPPORTED);
            }
            let to = (0..count)
                .map(|_| Ok(entry.number(id_size)? as u32))
                .collect::<Result<_>>()?;
            push(&mut self.references, Reference { kind, from, to })?;
        }
        Ok(())
    }

    fn read_properties(&mut self, mut content: Reader<'a>) -> Result<()> {
        while let Some((name, mut content)) = content.next_box()? {
            match &name {
                b"ipco" => {
                    while let Some((name, content)) = content.next_box()? {
                        push(&mut self.properties, Property { name, content })?;
                    }
                }
                b"ipma" => {
                    let (version, flags) = content.version()?;
                    let index_size = if flags & 1 == 0 { 1 } else { 2 };
                    for _ in 0..content.number(4)? {
                        let item = content.number(id_size(version == 0))? as u32;
                        for _ in 0..content.number(1)? {
                            let value = content.size(index_size)?;
                            let essential = 1 << (index_size * 8 - 1);
                            let association = Association {
                                item,
                                // Position 0 means that there is none
                                property: (value & (essential - 1)).wrapping_sub(1),
                                essential: value & essential != 0,
                            };
                            // An item has several properties
                            if self.associations.len() >= MAX_ITEMS * 8 {
                                return Err(UNSUPPORTED);
                            }
                            self.associations.push(association);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn item_type(&self, item: u32) -> Result<[u8; 4]> {
        let found = self.types.iter().find(|(id, _)| *id == item);
        found.map(|(_, name)| *name).ok_or(DAMAGED)
    }

    /// The properties of an item, in the order in which they are applied.
    fn properties_of(&self, item: u32) -> impl Iterator<Item = &Property<'a>> {
        self.associations
            .iter()
            .filter(move |association| association.item == item)
            .filter_map(|association| self.properties.get(association.property))
    }

    fn property(&self, item: u32, name: &[u8; 4]) -> Option<Reader<'a>> {
        self.properties_of(item)
            .find(|property| &property.name == name)
            .map(|property| property.content)
    }

    fn dimensions(&self, item: u32) -> Result<(u32, u32)> {
        let mut content = self.property(item, b"ispe").ok_or(DAMAGED)?;
        content.version()?;
        match (content.number(4)? as u32, content.number(4)? as u32) {
            (0, _) | (_, 0) => Err(DAMAGED),
            size => Ok(size),
        }
    }

    /// The content of an item, which can be spread over several places.
    fn content(&self, item: u32) -> Result<Vec<u8>> {
        let location = self.locations.iter().find(|entry| entry.item == item);
        let location = location.ok_or(DAMAGED)?;
        let source = if location.in_idat {
            self.idat
        } else {
            self.file
        };
        let mut extents = Reader(location.extents);
        let mut out = Vec::new();
        let extent_size = location.index_size + location.offset_size + location.length_size;
        // Without any sizes there is one extent: everything
        let count = location.extents.len().checked_div(extent_size);
        for _ in 0..count.unwrap_or(1) {
            extents.take(location.index_size)?;
            let start = extents.size(location.offset_size)?;
            let start = start.checked_add(location.base).ok_or(DAMAGED)?;
            let len = extents.size(location.length_size)?;
            let rest = source.get(start..).ok_or(DAMAGED)?;
            let part = match len {
                0 => rest,
                _ => rest.get(..len).ok_or(DAMAGED)?,
            };
            // Damaged files could repeat the same part again and again
            if out.len() + part.len() > source.len() {
                return Err(DAMAGED);
            }
            out.extend_from_slice(part);
        }
        Ok(out)
    }

    fn references(&self, kind: &[u8; 4], from: u32) -> &[u32] {
        let mut references = self.references.iter();
        references
            .find(|reference| &reference.kind == kind && reference.from == from)
            .map_or(&[], |reference| &reference.to)
    }

    /// The item with the transparency of the image.
    fn alpha_item(&self) -> Option<u32> {
        const ALPHA: [&[u8]; 2] = [
            b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0",
            b"urn:mpeg:hevc:2015:auxid:1\0",
        ];
        self.references
            .iter()
            .filter(|reference| &reference.kind == b"auxl" && reference.to.contains(&self.primary))
            .map(|reference| reference.from)
            .find(|item| {
                self.property(*item, b"auxC").is_some_and(|content| {
                    let kind = content.0.get(4..).unwrap_or_default();
                    ALPHA.iter().any(|alpha| kind.starts_with(alpha))
                })
            })
    }

    fn orientations(&self) -> Result<Vec<Orientation>> {
        let mut orientations = Vec::new();
        for Property { name, mut content } in self.properties_of(self.primary) {
            orientations.push(match name {
                b"irot" => match content.number(1)? & 3 {
                    // Counterclockwise, while `Orientation` is clockwise
                    1 => Orientation::Rotate270,
                    2 => Orientation::Rotate180,
                    3 => Orientation::Rotate90,
                    _ => Orientation::NoTransforms,
                },
                b"imir" => match content.number(1)? & 1 {
                    0 => Orientation::FlipVertical,
                    _ => Orientation::FlipHorizontal,
                },
                _ => continue,
            });
        }
        Ok(orientations)
    }

    /// The color encoding that the container states. It overrides the one of the AV1 data.
    fn color_encoding(&self, item: u32) -> Result<Option<ColorEncoding>> {
        for property in self.properties_of(item) {
            let mut content = property.content;
            if &property.name == b"colr" && &content.name()? == b"nclx" {
                content.take(4)?;
                return Ok(Some(ColorEncoding {
                    matrix: content.number(2)? as u16,
                    full_range: content.number(1)? & 0x80 != 0,
                }));
            }
        }
        Ok(None)
    }

    fn check_support(&self, item: u32) -> Result<()> {
        // `clap` crops the image. The whole image is shown instead.
        const KNOWN: [&[u8; 4]; 12] = [
            b"ispe", b"pixi", b"av1C", b"colr", b"auxC", b"irot", b"imir", b"pasp", b"clap",
            b"clli", b"mdcv", b"a1lx",
        ];
        let supported = self
            .associations
            .iter()
            .filter(|association| association.item == item && association.essential)
            .filter_map(|association| self.properties.get(association.property))
            .all(|property| KNOWN.contains(&&property.name));
        supported.then_some(()).ok_or(UNSUPPORTED)
    }

    fn grid(&self, item: u32) -> Result<Grid> {
        let content = self.content(item)?;
        let mut content = Reader(&content);
        let (_version, flags) = (content.number(1)?, content.number(1)?);
        let rows = content.size(1)? + 1;
        let columns = content.size(1)? + 1;
        let size = if flags & 1 == 0 { 2 } else { 4 };
        Ok(Grid {
            columns,
            rows,
            width: content.number(size)? as u32,
            height: content.number(size)? as u32,
        })
    }

    /// Decodes the AV1 pictures of an item and passes them on with their position and colors.
    fn for_each_picture(
        &self,
        item: u32,
        size: (u32, u32),
        mut draw: impl FnMut(&Picture, usize, usize, Option<ColorEncoding>) -> Result<()>,
    ) -> Result<()> {
        self.check_support(item)?;
        if self.dimensions(item)? != size {
            return Err(DAMAGED);
        }
        let color = self.color_encoding(item)?;
        match &self.item_type(item)? {
            b"av01" => draw(&decode_av1(self.content(item)?, size)?, 0, 0, color),
            b"grid" => {
                let grid = self.grid(item)?;
                let tiles = self.references(b"dimg", item);
                let first = *tiles.first().ok_or(DAMAGED)?;
                let tile_size = self.dimensions(first)?;
                let (tile_width, tile_height) = (tile_size.0 as usize, tile_size.1 as usize);
                // Every tile must show a part of the image, and together they must fill it
                let fits = |count: usize, tile: usize, whole: u32| {
                    let whole = whole as usize;
                    (count - 1).saturating_mul(tile) < whole && count.saturating_mul(tile) >= whole
                };
                if (grid.width, grid.height) != size
                    || tiles.len() != grid.columns * grid.rows
                    || !fits(grid.columns, tile_width, size.0)
                    || !fits(grid.rows, tile_height, size.1)
                {
                    return Err(DAMAGED);
                }
                for (index, tile) in tiles.iter().enumerate() {
                    self.check_support(*tile)?;
                    if &self.item_type(*tile)? != b"av01" || self.dimensions(*tile)? != tile_size {
                        return Err(DAMAGED);
                    }
                    let picture = decode_av1(self.content(*tile)?, tile_size)?;
                    let left = index % grid.columns * tile_width;
                    let top = index / grid.columns * tile_height;
                    let color = color.or(self.color_encoding(*tile)?);
                    draw(&picture, left, top, color)?;
                }
                Ok(())
            }
            _ => Err(UNSUPPORTED),
        }
    }

    fn decode(&self, width: u32, height: u32) -> Result<DynamicImage> {
        let alpha = self.alpha_item();
        let channels = if alpha.is_some() { 4 } else { 3 };
        let mut canvas = Canvas {
            width: width as usize,
            height: height as usize,
            channels,
            pixels: vec![0; width as usize * height as usize * channels],
        };
        self.for_each_picture(
            self.primary,
            (width, height),
            |picture, left, top, color| canvas.draw_colors(picture, left, top, color),
        )?;
        let Some(alpha) = alpha else {
            let image = RgbImage::from_raw(width, height, canvas.pixels);
            return image.map(DynamicImage::ImageRgb8).ok_or(DAMAGED);
        };
        self.for_each_picture(alpha, (width, height), |picture, left, top, _| {
            canvas.draw_alpha(picture, left, top);
            Ok(())
        })?;
        if self.references(b"prem", self.primary).contains(&alpha) {
            canvas.undo_premultiplication();
        }
        let image = RgbaImage::from_raw(width, height, canvas.pixels);
        image.map(DynamicImage::ImageRgba8).ok_or(DAMAGED)
    }
}

/// Item numbers and counts have two bytes in older versions of the boxes.
fn id_size(short: bool) -> usize {
    if short {
        2
    } else {
        4
    }
}

fn push<T>(list: &mut Vec<T>, entry: T) -> Result<()> {
    if list.len() >= MAX_ITEMS {
        return Err(UNSUPPORTED);
    }
    list.push(entry);
    Ok(())
}

fn decode_av1(data: Vec<u8>, (width, height): (u32, u32)) -> Result<Picture> {
    let mut settings = Settings::new();
    // The AV1 data has a size of its own, which may be a lie. dav1d checks it before it reserves memory.
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(DAMAGED);
    }
    settings.set_frame_size_limit(pixels as u32);
    settings.set_max_frame_delay(1);
    settings.set_all_layers(false);
    let mut decoder = Decoder::with_settings(&settings).map_err(|_| "dav1d cannot be started")?;
    let mut sent = decoder.send_data(data, None, None, None);
    loop {
        match sent {
            Ok(()) | Err(dav1d::Error::Again) => {}
            Err(_) => return Err(DAMAGED),
        }
        match decoder.get_picture() {
            Ok(picture) if (picture.width(), picture.height()) == (width, height) => {
                return Ok(picture);
            }
            // There is no picture yet, but there is more data
            Err(dav1d::Error::Again) if sent.is_err() => sent = decoder.send_pending_data(),
            _ => return Err(DAMAGED),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ColorEncoding {
    /// Number of the matrix in ITU-T H.273.
    matrix: u16,
    full_range: bool,
}

/// Reads the values of one plane of a picture as numbers from 0 to 1, or -0.5 to 0.5 for colors.
struct Samples<P> {
    plane: P,
    stride: usize,
    two_bytes: bool,
    offset: f32,
    scale: f32,
}

impl<P: AsRef<[u8]>> Samples<P> {
    fn row(&self, y: usize) -> impl Fn(usize) -> f32 + '_ {
        let row = &self.plane.as_ref()[y * self.stride..];
        move |x| {
            let value = if self.two_bytes {
                u16::from_ne_bytes([row[2 * x], row[2 * x + 1]])
            } else {
                u16::from(row[x])
            };
            (f32::from(value) - self.offset) * self.scale
        }
    }
}

fn samples(
    picture: &Picture,
    component: PlanarImageComponent,
    full_range: bool,
) -> Samples<impl AsRef<[u8]>> {
    let bits = picture.bits_per_component().map_or(8, |bits| bits.0);
    let step = f32::from(1u16 << (bits - 8));
    let max = 256.0 * step - 1.0;
    let is_color = component != PlanarImageComponent::Y;
    let (offset, range) = match (is_color, full_range) {
        (false, true) => (0.0, max),
        (false, false) => (16.0 * step, 219.0 * step),
        (true, true) => (128.0 * step, max),
        (true, false) => (128.0 * step, 224.0 * step),
    };
    Samples {
        stride: picture.stride(component) as usize,
        plane: picture.plane(component),
        two_bytes: bits > 8,
        offset,
        scale: 1.0 / range,
    }
}

fn to_byte(value: f32) -> u8 {
    // The cast limits the value to 0..=255
    (value * 255.0 + 0.5) as u8
}

struct Canvas {
    width: usize,
    height: usize,
    channels: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    /// The part of row `y` of a picture at `left` that is inside of the image.
    fn row(&mut self, picture: &Picture, left: usize, top: usize, y: usize) -> &mut [u8] {
        let right = self.width.min(left + picture.width() as usize);
        let start = (top + y) * self.width;
        let range: Range<usize> = (start + left) * self.channels..(start + right) * self.channels;
        &mut self.pixels[range]
    }

    fn rows(&self, picture: &Picture, top: usize) -> Range<usize> {
        0..(picture.height() as usize).min(self.height - top)
    }

    fn draw_colors(
        &mut self,
        picture: &Picture,
        left: usize,
        top: usize,
        color: Option<ColorEncoding>,
    ) -> Result<()> {
        let ColorEncoding { matrix, full_range } = color.unwrap_or(ColorEncoding {
            matrix: picture.matrix_coefficients() as u16,
            full_range: picture.color_range() == YUVRange::Full,
        });
        let layout = picture.pixel_layout();
        let channels = self.channels;
        let luma = samples(picture, PlanarImageComponent::Y, full_range);
        if layout == PixelLayout::I400 {
            for y in self.rows(picture, top) {
                let luma = luma.row(y);
                let row = self.row(picture, left, top, y);
                for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
                    pixel[..3].fill(to_byte(luma(x)));
                }
            }
            return Ok(());
        }

        // Shares of red and blue in the brightness
        let (red, blue) = match matrix {
            1 => (0.2126, 0.0722),
            4 => (0.30, 0.11),
            // 2 means unknown. libavif and Chrome assume BT.601 then
            2 | 5 | 6 => (0.299, 0.114),
            7 => (0.212, 0.087),
            9 => (0.2627, 0.0593),
            // Not used by the conversions of 0 (RGB) and 8 (YCgCo)
            0 | 8 => (0.0, 0.0),
            _ => return Err(UNSUPPORTED),
        };
        let green = 1.0 - red - blue;
        if matrix == 0 && layout != PixelLayout::I444 {
            return Err(DAMAGED);
        }
        // RGB is stored in the order green, blue, red, and all with the range of the brightness
        let mut u = samples(picture, PlanarImageComponent::U, full_range);
        let mut v = samples(picture, PlanarImageComponent::V, full_range);
        if matrix == 0 {
            (u.offset, u.scale) = (luma.offset, luma.scale);
            (v.offset, v.scale) = (luma.offset, luma.scale);
        }
        let shift_x = usize::from(layout != PixelLayout::I444);
        let shift_y = usize::from(layout == PixelLayout::I420);
        for y in self.rows(picture, top) {
            let (luma, u, v) = (luma.row(y), u.row(y >> shift_y), v.row(y >> shift_y));
            let row = self.row(picture, left, top, y);
            for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
                let (l, u, v) = (luma(x), u(x >> shift_x), v(x >> shift_x));
                let rgb = match matrix {
                    0 => [v, l, u],
                    8 => [l - u + v, l + u, l - u - v],
                    _ => {
                        let r = l + 2.0 * (1.0 - red) * v;
                        let b = l + 2.0 * (1.0 - blue) * u;
                        [r, (l - red * r - blue * b) / green, b]
                    }
                };
                pixel[..3].copy_from_slice(&rgb.map(to_byte));
            }
        }
        Ok(())
    }

    fn draw_alpha(&mut self, picture: &Picture, left: usize, top: usize) {
        let full_range = picture.color_range() == YUVRange::Full;
        let alpha = samples(picture, PlanarImageComponent::Y, full_range);
        for y in self.rows(picture, top) {
            let alpha = alpha.row(y);
            let row = self.row(picture, left, top, y);
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                pixel[3] = to_byte(alpha(x));
            }
        }
    }

    fn undo_premultiplication(&mut self) {
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            let alpha = u16::from(pixel[3]).max(1);
            for color in &mut pixel[..3] {
                *color = (u16::from(*color) * 255 / alpha).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::prelude::{Engine, BASE64_STANDARD};
    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::services::upload::decode_image;

    // Images by avifenc 1.4.2 with another color in every corner, and in the last two also another
    // transparency

    /// 80 x 64 pixels, 4:2:0, with `irot` 1 and `imir` 1, and orientation 6 in its EXIF data.
    const TURNED: &str = "\
        AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUIAAAFAbWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAAAAAAAA\
        AAAAAAAAAAAOcGl0bQAAAAAAAQAAACxpbG9jAAAAAEQAAAIAAQAAAAEAAAGGAAAAVgACAAAAAQAAAWgAAAAeAAAAQWlpbmYA\
        AAAAAAIAAAAaaW5mZQIAAAAAAQAAYXYwMUNvbG9yAAAAABlpbmZlAgAAAAACAABFeGlmRXhpZgAAAAAaaXJlZgAAAAAAAAAO\
        Y2RzYwACAAEAAQAAAH5pcHJwAAAAXWlwY28AAAAUaXNwZQAAAAAAAABQAAAAQAAAABBwaXhpAAAAAAMICAgAAAAMYXYxQ4EA\
        DAAAAAATY29scm5jbHgAAQANAAaAAAAACWlyb3QBAAAACWltaXIBAAAAGWlwbWEAAAAAAAAAAQABBgECgwSFhgAAAHxtZGF0\
        AAAAAE1NACoAAAAIAAEBEgADAAAAAQAGAAAAAAAAEgAKCRgZZ/7RAQ0GhDJHRPDw8MQwkkkkygAAAQDCECmQTtZGAdEYGDkF\
        YzQ5aEM2iH1kovkD/uUCa6nzo5dGWRmCw64kMpFCXUmAO+o/Nw7v13XHfoQ=";

    /// 80 x 64 pixels, 4:4:4, 10 bits.
    const TEN_BITS: &str = "\
        AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUEAAAGGbWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAAAAAAAA\
        AAAAAAAAAAAOcGl0bQAAAAAAAQAAACxpbG9jAAAAAEQAAAIAAQAAAAEAAAHYAAAAXgACAAAAAQAAAa4AAAAqAAAAQmlpbmYA\
        AAAAAAIAAAAaaW5mZQIAAAAAAQAAYXYwMUNvbG9yAAAAABppbmZlAgAAAAACAABhdjAxQWxwaGEAAAAAGmlyZWYAAAAAAAAA\
        DmF1eGwAAgABAAEAAADDaXBycAAAAJ1pcGNvAAAAFGlzcGUAAAAAAAAAUAAAAEAAAAAQcGl4aQAAAAADCgoKAAAADGF2MUOB\
        IEAAAAAAE2NvbHJuY2x4AAEADQAGgAAAAA5waXhpAAAAAAEKAAAADGF2MUOBAFwAAAAAOGF1eEMAAAAAdXJuOm1wZWc6bXBl\
        Z0I6Y2ljcDpzeXN0ZW1zOmF1eGlsaWFyeTphbHBoYQAAAAAeaXBtYQAAAAAAAAACAAEEAQKDBAACBAEFhgcAAACQbWRhdBIA\
        CgYYGWf+xqAyHkTIBJIgtQY7q4ImTajvbrV7mUcD4fHJJOk8roc8gBIACgk4GWf+1gIaDSAyT0TwTGCYYYYYZVQAAIDCEA0v\
        TtXO7SIpPcwLioM1g2AyHlcxdYgNpIef5cEBDxcSHAfcZ/++pYd8vyCTFnmy8k7d4eIQVSSaYmAatzC5kJE=";

    /// 150 x 140 pixels, 4:2:0, in 2 x 2 tiles.
    const TILES: &str = "\
        AAAAIGZ0eXBhdmlmAAAAAGF2aWZtaWYxbWlhZk1BMUIAAAM4bWV0YQAAAAAAAAAhaGRscgAAAAAAAAAAcGljdAAAAAAAAAAA\
        AAAAAAAAAAAOcGl0bQAAAAAAAQAAAJxpbG9jAAAAAEQAAAoAAQAAAAEAAANgAAAACAACAAAAAQAAA+sAAABAAAMAAAABAAAE\
        KwAAADQABAAAAAEAAARfAAAAQAAFAAAAAQAABJ8AAAAvAAYAAAABAAADYAAAAAgABwAAAAEAAANoAAAAIwAIAAAAAQAAA4sA\
        AAAfAAkAAAABAAADqgAAACIACgAAAAEAAAPMAAAAHwAAARJpaW5mAAAAAAAKAAAAGmluZmUCAAAAAAEAAGdyaWRDb2xvcgAA\
        AAAaaW5mZQIAAAEAAgAAYXYwMUNvbG9yAAAAABppbmZlAgAAAQADAABhdjAxQ29sb3IAAAAAGmluZmUCAAABAAQAAGF2MDFD\
        b2xvcgAAAAAaaW5mZQIAAAEABQAAYXYwMUNvbG9yAAAAABppbmZlAgAAAAAGAABncmlkQWxwaGEAAAAAGmluZmUCAAABAAcA\
        AGF2MDFBbHBoYQAAAAAaaW5mZQIAAAEACAAAYXYwMUFscGhhAAAAABppbmZlAgAAAQAJAABhdjAxQWxwaGEAAAAAGmluZmUC\
        AAABAAoAAGF2MDFBbHBoYQAAAABCaXJlZgAAAAAAAAAUZGltZwABAAQAAgADAAQABQAAABRkaW1nAAYABAAHAAgACQAKAAAA\
        DmF1eGwABgABAAEAAAENaXBycAAAALFpcGNvAAAAFGlzcGUAAAAAAAAAlgAAAIwAAAAQcGl4aQAAAAADCAgIAAAAE2NvbHJu\
        Y2x4AAEADQAGgAAAABRpc3BlAAAAAAAAAEwAAABGAAAADGF2MUOBAAwAAAAADnBpeGkAAAAAAQgAAAA4YXV4QwAAAAB1cm46\
        bXBlZzptcGVnQjpjaWNwOnN5c3RlbXM6YXV4aWxpYXJ5OmFscGhhAAAAAAxhdjFDgQAcAAAAAFRpcG1hAAAAAAAAAAoAAQMB\
        AgMAAgQEAoUDAAMEBAKFAwAEBAQChQMABQQEAoUDAAYDAQYHAAcEBAaIBwAIBAQGiAcACQQEBogHAAoEBAaIBwAAAXZtZGF0\
        AAABAQCWAIwSAAoGGBmlxWFQMhdEZAGGFLSQbXfbGY4zf/SWd33lw6/xQBIACgYYGaXFYVAyExGQBhhAtQYAP3yuMLPulcxW\
        2YASAAoGGBmlxWFQMhZEZAGGFLSRHSdD9YhFhlFsB+mGgEu8EgAKBhgZpcVhUDITEZAGGEC1B8RFDardPC+eaqp+eBIACgkY\
        GaXFaICGg0IyMUR4eHhiGEkkkmUAAACAwhApkE7WRgHRGBg5BWGDXuQLWtA3+2yfH23RSccbvS8YPRgSAAoJGBmlxWiAhoNC\
        MiUR4eHhiGEkkkmUAAAAwhApn3CMxS9enPeEwjze36hjMiMol/tZEgAKCRgZpcVogIaDQjIxRHh4eGIYSSSSZQAAAIDCECmQ\
        TsQtBmZoHqLNKt3gRm+H9jCImg3q2rNM+Ojl7u/02BIACgkYGaXFaICGg0IyIBHh4eGIYSSSSZQAAADCECmh4xPXA5vfkam/\
        BIJS4lIQ";

    const COLORS: [[u8; 3]; 4] = [[220, 30, 30], [30, 200, 30], [30, 30, 220], [230, 230, 230]];
    const OPAQUE: [u8; 4] = [255; 4];
    const FADING: [u8; 4] = [255, 170, 85, 0];

    fn file(base64: &str) -> Vec<u8> {
        BASE64_STANDARD.decode(base64).unwrap()
    }

    /// Replaces the only occurrence of `old`, for example the content of a box.
    fn replace(file: &[u8], old: &[u8], new: &[u8]) -> Vec<u8> {
        assert_eq!(old.len(), new.len());
        let mut found = file.windows(old.len()).enumerate();
        let (position, _) = found.find(|(_, part)| *part == old).unwrap();
        assert!(!found.any(|(_, part)| part == old));
        [&file[..position], new, &file[position + old.len()..]].concat()
    }

    /// The numbers of the colors at the top left, top right, bottom left and bottom right.
    fn corners(image: &RgbaImage, alpha: [u8; 4]) -> [usize; 4] {
        let (width, height) = image.dimensions();
        [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| {
            let Rgba([r, g, b, a]) = *image.get_pixel(width * x / 4, height * y / 4);
            let found = COLORS.iter().position(|color| {
                let mut differences = color.iter().zip([r, g, b]).map(|(x, y)| x.abs_diff(y));
                differences.all(|difference| difference < 6)
            });
            let found = found.unwrap_or_else(|| panic!("unexpected color {:?}", [r, g, b]));
            assert!(a.abs_diff(alpha[found]) < 3, "alpha {a} of color {found}");
            found
        })
    }

    #[test]
    fn turns_and_mirrors_as_the_container_says() {
        let turned = file(TURNED);
        assert_eq!(dimensions(&turned).unwrap(), (80, 64));
        for rotation in 0..4u8 {
            for mirror in [None, Some(0), Some(1)] {
                let mut bytes =
                    replace(&turned, b"irot\x01", &[&b"irot"[..], &[rotation]].concat());
                bytes = match mirror {
                    Some(axis) => replace(&bytes, b"imir\x01", &[&b"imir"[..], &[axis]].concat()),
                    None => replace(&bytes, b"imir\x01", b"pasp\x01"),
                };

                let mut expected = [0, 1, 2, 3];
                for _ in 0..rotation {
                    // A quarter turn to the left brings the top right corner to the top left
                    let [top_left, top_right, bottom_left, bottom_right] = expected;
                    expected = [top_right, bottom_right, top_left, bottom_left];
                }
                match mirror {
                    Some(0) => expected.rotate_left(2),
                    Some(_) => {
                        expected.swap(0, 1);
                        expected.swap(2, 3);
                    }
                    None => {}
                }

                // Through the function for all formats, which must not apply the EXIF data as well
                let image = decode_image(&bytes).unwrap();
                let size = if rotation % 2 == 0 {
                    (80, 64)
                } else {
                    (64, 80)
                };
                let label = format!("rotation {rotation}, mirror {mirror:?}");
                assert_eq!((image.width(), image.height()), size, "{label}");
                assert_eq!(corners(&image.to_rgba8(), OPAQUE), expected, "{label}");
            }
        }
    }

    #[test]
    fn decodes_ten_bits_transparency_and_tiles() {
        for (base64, size) in [(TEN_BITS, (80, 64)), (TILES, (150, 140))] {
            let bytes = file(base64);
            assert_eq!(dimensions(&bytes).unwrap(), size);
            let image = decode(&bytes).unwrap();
            assert_eq!((image.width(), image.height()), size);
            assert_eq!(corners(&image.to_rgba8(), FADING), [0, 1, 2, 3]);
        }
    }

    #[test]
    fn the_size_is_checked_before_decoding() {
        let bytes = file(TURNED);
        let resized = |width: u32, height: u32| {
            let size = |width: u32, height: u32| {
                [
                    &b"ispe\0\0\0\0"[..],
                    &width.to_be_bytes(),
                    &height.to_be_bytes(),
                ]
                .concat()
            };
            decode(&replace(&bytes, &size(80, 64), &size(width, height)))
        };
        assert!(resized(80, 64).is_ok());
        // More than 512 MiB, also with sizes whose product does not fit into 32 bits
        for (width, height) in [(12_000, 12_000), (u32::MAX, 1), (u32::MAX, u32::MAX)] {
            let error = resized(width, height).unwrap_err();
            assert!(matches!(error, ImageError::Limits(_)), "{error}");
        }
        // The AV1 data has another size than the container claims
        for (width, height) in [(8, 8), (64, 80), (81, 64), (160, 128), (0, 64)] {
            let error = resized(width, height).unwrap_err();
            assert!(matches!(error, ImageError::Decoding(_)), "{error}");
        }
    }

    #[test]
    fn damaged_files_do_not_cause_a_panic() {
        for base64 in [TURNED, TEN_BITS, TILES] {
            let bytes = file(base64);
            for len in (0..bytes.len()).step_by(7) {
                assert!(decode(&bytes[..len]).is_err(), "cut off after {len} bytes");
            }
            for position in (0..bytes.len()).step_by(7) {
                for change in [0x01, 0x80, 0xFF] {
                    let mut damaged = bytes.clone();
                    damaged[position] ^= change;
                    // Some changes only make another image
                    let _ = decode(&damaged);
                }
            }
        }
    }
}
