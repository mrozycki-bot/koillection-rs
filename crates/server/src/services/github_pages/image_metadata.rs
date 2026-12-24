//! Removes metadata such as the GPS position from images, without encoding them again.
//!
//! Only the parts of a file that are known to be needed to show the image are kept, so metadata in
//! an unknown or unexpected place is removed too. The orientation is written back on its own.

/// How many bytes of a file [`detect`] needs.
pub const DETECT_BYTES: usize = 64 * 1024;

const DAMAGED: &str = "The image is damaged, so its metadata cannot be removed";

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const EXIF_PREFIX: &[u8] = b"Exif\0\0";

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    WebP,
    Gif,
    /// An image that can hold metadata, which [`remove_metadata`] cannot remove.
    Unsupported,
}

/// Recognizes an image by the start of its content.
pub fn detect(head: &[u8]) -> Option<ImageKind> {
    if head.starts_with(b"\xFF\xD8\xFF") {
        Some(ImageKind::Jpeg)
    } else if head.starts_with(PNG_SIGNATURE) {
        Some(ImageKind::Png)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some(ImageKind::WebP)
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(ImageKind::Gif)
    } else if is_heif(head) || is_svg(head) || has_unsupported_signature(head) {
        Some(ImageKind::Unsupported)
    } else {
        None
    }
}

/// Returns the image without metadata, or why that is not possible.
pub fn remove_metadata(kind: ImageKind, bytes: &[u8]) -> Result<Vec<u8>> {
    match kind {
        ImageKind::Jpeg => clean_jpeg(bytes),
        ImageKind::Png => clean_png(bytes),
        ImageKind::WebP => clean_webp(bytes),
        ImageKind::Gif => clean_gif(bytes),
        ImageKind::Unsupported => Err("Metadata cannot be removed from images of this format"),
    }
}

/// TIFF and the raw photos based on it, Photoshop, JPEG XL and JPEG 2000.
fn has_unsupported_signature(head: &[u8]) -> bool {
    const SIGNATURES: [&[u8]; 13] = [
        b"II*\0",
        b"MM\0*",
        b"II+\0",
        b"MM\0+",
        b"IIRO",
        b"IIRS",
        b"IIU\0",
        b"FUJIFILMCCD-RAW",
        b"8BPS",
        b"\xFF\x0A",
        b"\0\0\0\x0CJXL ",
        b"\0\0\0\x0CjP  ",
        b"\xFF\x4F\xFF\x51",
    ];
    SIGNATURES.iter().any(|s| head.starts_with(s))
}

/// AVIF, HEIC and Canon raw photos, which use the same container as MP4 videos.
fn is_heif(head: &[u8]) -> bool {
    const BRANDS: [&[u8]; 13] = [
        b"avif", b"avis", b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"hevm", b"hevs",
        b"mif1", b"msf1", b"crx ",
    ];
    if head.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let size = head[..4].iter().fold(0, |n, b| n << 8 | usize::from(*b));
    let brands = &head[8..size.clamp(8, head.len())];
    brands.chunks(4).any(|brand| BRANDS.contains(&brand))
}

fn is_svg(head: &[u8]) -> bool {
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    text.starts_with("<svg")
        || (["<?xml", "<!--", "<!DOCTYPE svg"]
            .iter()
            .any(|start| text.starts_with(start))
            && text.contains("<svg"))
}

/// Reads a file from start to end. Reading more than there is means that the image is damaged.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len).ok_or(DAMAGED)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| DAMAGED)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn expect(&mut self, expected: &[u8]) -> Result<()> {
        (self.take(expected.len())? == expected)
            .then_some(())
            .ok_or(DAMAGED)
    }
}

/// Reads the orientation from EXIF data. It is lenient, as browsers are: the rest may be damaged.
fn read_orientation(exif: &[u8]) -> Option<u8> {
    let tiff = exif.strip_prefix(EXIF_PREFIX).unwrap_or(exif);
    let big_endian = match tiff.get(..4)? {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => return None,
    };
    let number = |bytes: &[u8]| {
        let add = |n: usize, b: &u8| n << 8 | usize::from(*b);
        if big_endian {
            bytes.iter().fold(0, add)
        } else {
            bytes.iter().rev().fold(0, add)
        }
    };
    let directory = tiff.get(number(&tiff[4..8.min(tiff.len())])..)?;
    let count = number(directory.get(..2)?);
    let entry = directory[2..]
        .as_chunks::<12>()
        .0
        .iter()
        .take(count)
        .find(|entry| number(&entry[..2]) == 0x0112)?;
    let is_single_short = number(&entry[2..4]) == 3 && number(&entry[4..8]) == 1;
    let value = u8::try_from(number(&entry[8..10])).ok()?;
    (is_single_short && (1..=8).contains(&value)).then_some(value)
}

/// EXIF data with nothing but the orientation, or `None` if the image is upright without it.
fn orientation_exif(orientation: Option<u8>) -> Option<Vec<u8>> {
    let value = orientation.filter(|value| *value != 1)?;
    let mut tiff = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    tiff.extend([value, 0, 0, 0, 0, 0, 0]);
    Some(tiff)
}

/// The end of the image data is also the end of the output: phones append whole other images,
/// depth maps and videos there.
fn clean_jpeg(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = Reader(bytes);
    reader.expect(b"\xFF\xD8")?;
    let mut out = b"\xFF\xD8".to_vec();
    let mut orientation = None;
    // EXIF data belongs at the start, but after a JFIF header
    let mut exif_position = out.len();
    let mut has_scan = false;

    loop {
        reader.expect(b"\xFF")?;
        let mut marker = reader.byte()?;
        while marker == 0xFF {
            marker = reader.byte()?;
        }
        if marker == 0xD9 {
            break;
        }
        // Tables, frame headers, scans, application data and comments. All others are not used in
        // JPEG files that browsers can show.
        if !matches!(marker, 0xC0..=0xC7 | 0xC9..=0xCF | 0xDA..=0xEF | 0xFE) {
            return Err(DAMAGED);
        }
        let len = usize::from(u16::from_be_bytes(reader.array()?));
        let data = reader.take(len.checked_sub(2).ok_or(DAMAGED)?)?;

        match marker {
            0xE0 if data.starts_with(b"JFIF\0") && data.len() >= 14 => {
                let is_first = out.len() == 2;
                // Without the thumbnail that can follow
                let mut header = data[..14].to_vec();
                header[12..].fill(0);
                push_jpeg_segment(&mut out, marker, &header)?;
                if is_first {
                    exif_position = out.len();
                }
            }
            0xE1 if data.starts_with(b"Exif\0") => {
                orientation = orientation.or_else(|| read_orientation(data));
            }
            0xE2 if data.starts_with(b"ICC_PROFILE\0") => {
                push_jpeg_segment(&mut out, marker, data)?;
            }
            // Says how the colors are stored
            0xEE if data.starts_with(b"Adobe") && data.len() >= 12 => {
                push_jpeg_segment(&mut out, marker, &data[..12])?;
            }
            0xE0..=0xEF | 0xFE => {}
            _ => push_jpeg_segment(&mut out, marker, data)?,
        }
        if marker == 0xDA {
            has_scan = true;
            out.extend(reader.take(jpeg_scan_len(reader.0)?)?);
        }
    }
    if !has_scan {
        return Err(DAMAGED);
    }
    out.extend(b"\xFF\xD9");

    if let Some(tiff) = orientation_exif(orientation) {
        let mut segment = Vec::new();
        push_jpeg_segment(&mut segment, 0xE1, &[EXIF_PREFIX, &tiff].concat())?;
        out.splice(exif_position..exif_position, segment);
    }
    Ok(out)
}

fn push_jpeg_segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) -> Result<()> {
    let len = u16::try_from(data.len() + 2).map_err(|_| DAMAGED)?;
    out.extend([0xFF, marker]);
    out.extend(len.to_be_bytes());
    out.extend(data);
    Ok(())
}

/// The length of the compressed data at the start of `bytes`, which ends at the next marker.
fn jpeg_scan_len(bytes: &[u8]) -> Result<usize> {
    let mut len = 0;
    loop {
        len += bytes[len..]
            .iter()
            .position(|b| *b == 0xFF)
            .ok_or(DAMAGED)?;
        match bytes.get(len + 1).ok_or(DAMAGED)? {
            // An escaped 0xFF and restart markers belong to the data
            0x00 | 0xD0..=0xD7 => len += 2,
            0xFF => len += 1,
            _ => return Ok(len),
        }
    }
}

fn clean_png(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = Reader(bytes);
    reader.expect(PNG_SIGNATURE)?;
    let mut out = PNG_SIGNATURE.to_vec();
    let mut orientation = None;
    let mut exif_position = None;
    let mut has_data = false;

    loop {
        let start = reader.0;
        let len = u32::from_be_bytes(reader.array()?) as usize;
        let kind = reader.array::<4>()?;
        let data = reader.take(len)?;
        reader.take(4)?;
        let chunk = &start[..start.len() - reader.0.len()];
        if exif_position.is_none() && &kind != b"IHDR" {
            return Err(DAMAGED);
        }

        match &kind {
            b"IHDR" => {
                out.extend(chunk);
                exif_position = Some(out.len());
            }
            b"IDAT" => {
                out.extend(chunk);
                has_data = true;
            }
            // Colors, transparency, pixel size and animation
            b"PLTE" | b"tRNS" | b"cHRM" | b"gAMA" | b"iCCP" | b"sBIT" | b"sRGB" | b"cICP"
            | b"mDCV" | b"cLLI" | b"bKGD" | b"pHYs" | b"acTL" | b"fcTL" | b"fdAT" => {
                out.extend(chunk);
            }
            b"eXIf" => orientation = orientation.or_else(|| read_orientation(data)),
            b"IEND" => {
                out.extend(chunk);
                break;
            }
            // An upper case letter marks chunks without which the image cannot be shown
            _ if kind[0].is_ascii_uppercase() => return Err(DAMAGED),
            _ => {}
        }
    }

    let exif_position = exif_position.filter(|_| has_data).ok_or(DAMAGED)?;
    if let Some(tiff) = orientation_exif(orientation) {
        let mut chunk = (tiff.len() as u32).to_be_bytes().to_vec();
        chunk.extend(b"eXIf");
        chunk.extend(tiff);
        chunk.extend(crc32(&chunk[4..]).to_be_bytes());
        out.splice(exif_position..exif_position, chunk);
    }
    Ok(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
        })
    })
}

const WEBP_EXIF_FLAG: u8 = 0x08;
/// The flags in a `VP8X` chunk for a color profile, transparency and animation.
const WEBP_KEPT_FLAGS: u8 = 0x20 | 0x10 | 0x02;

fn clean_webp(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = Reader(bytes);
    reader.expect(b"RIFF")?;
    let len = u32::from_le_bytes(reader.array()?) as usize;
    // Data after this length does not belong to the image
    let mut reader = Reader(reader.take(len)?);
    reader.expect(b"WEBP")?;

    let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
    let mut flags_position = None;
    let mut has_exif_flag = false;
    let mut orientation = None;
    let mut has_data = false;
    while !reader.0.is_empty() {
        let (kind, data) = read_webp_chunk(&mut reader)?;
        match &kind {
            b"VP8X" => {
                let mut header: [u8; 10] = data.try_into().map_err(|_| DAMAGED)?;
                has_exif_flag = header[0] & WEBP_EXIF_FLAG != 0;
                header[0] &= WEBP_KEPT_FLAGS;
                push_webp_chunk(&mut out, &kind, &header)?;
                flags_position = Some(out.len() - header.len());
            }
            b"ANMF" => {
                push_webp_chunk(&mut out, &kind, &clean_webp_frame(data)?)?;
                has_data = true;
            }
            b"VP8 " | b"VP8L" => {
                push_webp_chunk(&mut out, &kind, data)?;
                has_data = true;
            }
            b"ALPH" | b"ANIM" | b"ICCP" => push_webp_chunk(&mut out, &kind, data)?,
            b"EXIF" => orientation = orientation.or_else(|| read_orientation(data)),
            _ => {}
        }
    }
    if !has_data {
        return Err(DAMAGED);
    }

    // Without the flag, browsers ignore the orientation
    if let (Some(position), true) = (flags_position, has_exif_flag) {
        if let Some(tiff) = orientation_exif(orientation) {
            push_webp_chunk(&mut out, b"EXIF", &tiff)?;
            out[position] |= WEBP_EXIF_FLAG;
        }
    }
    let len = u32::try_from(out.len() - 8).map_err(|_| DAMAGED)?;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    Ok(out)
}

/// A frame of an animation has its own list of chunks after its header.
fn clean_webp_frame(data: &[u8]) -> Result<Vec<u8>> {
    let mut reader = Reader(data);
    let mut out = reader.take(16)?.to_vec();
    while !reader.0.is_empty() {
        let (kind, data) = read_webp_chunk(&mut reader)?;
        if matches!(&kind, b"ALPH" | b"VP8 " | b"VP8L") {
            push_webp_chunk(&mut out, &kind, data)?;
        }
    }
    Ok(out)
}

fn read_webp_chunk<'a>(reader: &mut Reader<'a>) -> Result<([u8; 4], &'a [u8])> {
    let kind = reader.array()?;
    let len = u32::from_le_bytes(reader.array()?) as usize;
    let data = reader.take(len)?;
    // Some programs leave out the padding at the end of the file
    if len % 2 == 1 && !reader.0.is_empty() {
        reader.byte()?;
    }
    Ok((kind, data))
}

fn push_webp_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    let len = u32::try_from(data.len()).map_err(|_| DAMAGED)?;
    out.extend(kind);
    out.extend(len.to_le_bytes());
    out.extend(data);
    if len % 2 == 1 {
        out.push(0);
    }
    Ok(())
}

fn clean_gif(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut reader = Reader(bytes);
    let header = reader.take(13)?;
    let mut out = header.to_vec();
    out.extend(reader.take(gif_color_table_len(header[10]))?);
    // Holds the delay and transparency of the image that follows it
    let mut graphic_control: &[u8] = &[];
    let mut has_image = false;

    loop {
        let start = reader.0;
        match reader.byte()? {
            0x21 => {
                let label = reader.byte()?;
                let first_block = reader.0;
                skip_gif_blocks(&mut reader)?;
                let extension = &start[..start.len() - reader.0.len()];
                match label {
                    0xF9 => graphic_control = extension,
                    // Text drawn as an image, which browsers do not show
                    0x01 => graphic_control = &[],
                    0xFF if [
                        &b"\x0BNETSCAPE2.0"[..],
                        b"\x0BANIMEXTS1.0",
                        b"\x0BICCRGBG1012",
                    ]
                    .iter()
                    .any(|application| first_block.starts_with(application)) =>
                    {
                        out.extend(extension);
                    }
                    _ => {}
                }
            }
            0x2C => {
                let descriptor = reader.take(9)?;
                reader.take(gif_color_table_len(descriptor[8]))?;
                reader.byte()?;
                skip_gif_blocks(&mut reader)?;
                out.extend(graphic_control);
                out.extend(&start[..start.len() - reader.0.len()]);
                graphic_control = &[];
                has_image = true;
            }
            0x3B if has_image => break,
            _ => return Err(DAMAGED),
        }
    }
    out.push(0x3B);
    Ok(out)
}

fn gif_color_table_len(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        3 << ((flags & 7) + 1)
    }
}

fn skip_gif_blocks(reader: &mut Reader) -> Result<()> {
    loop {
        match reader.byte()? {
            0 => return Ok(()),
            len => reader.take(usize::from(len))?,
        };
    }
}

#[cfg(test)]
pub mod test_images {
    //! Small images with metadata, for the tests of the export.

    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

    use super::{crc32, push_jpeg_segment, push_webp_chunk};

    /// Is in all metadata of the test images.
    pub const SECRET: &str = "SECRET";
    pub const ICC_PROFILE: &[u8] = b"colors of the profile";

    pub fn encoded(format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_fn(24, 16, |x, y| Rgb([x as u8 * 10, y as u8 * 15, 90]));
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image)
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    /// EXIF data with the camera model, the orientation and a GPS directory.
    pub fn exif(big_endian: bool, orientation: u16) -> Vec<u8> {
        let short = |n: u16| match big_endian {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        };
        let long = |n: u32| match big_endian {
            true => n.to_be_bytes(),
            false => n.to_le_bytes(),
        };
        let mut out = if big_endian { b"MM" } else { b"II" }.to_vec();
        out.extend(short(42));
        out.extend(long(8));
        out.extend(short(3));
        for (tag, kind, count, value) in [
            (0x0110, 2, 7, long(50)),
            (
                0x0112,
                3,
                1,
                [short(orientation), [0, 0]].concat().try_into().unwrap(),
            ),
            (0x8825, 4, 1, long(58)),
        ] {
            out.extend(short(tag));
            out.extend(short(kind));
            out.extend(long(count));
            out.extend(value);
        }
        out.extend(long(0));
        out.extend(b"SECRET\0\0");
        // The GPS directory: north
        out.extend(short(1));
        out.extend(short(1));
        out.extend(short(2));
        out.extend(long(2));
        out.extend(b"N\0\0\0");
        out.extend(long(0));
        out
    }

    pub fn jpeg(orientation: u16) -> Vec<u8> {
        let plain = encoded(ImageFormat::Jpeg);
        assert_eq!(
            &plain[2..4],
            b"\xFF\xE0",
            "the encoder writes a JFIF header"
        );
        let header_end = 4 + usize::from(u16::from_be_bytes([plain[4], plain[5]]));
        let mut out = b"\xFF\xD8".to_vec();
        // A JFIF header with a thumbnail of one pixel
        push_jpeg_segment(&mut out, 0xE0, b"JFIF\0\x01\x02\x01\0\x48\0\x48\x01\x01RGB").unwrap();
        let exif = [b"Exif\0\0", &exif(false, orientation)[..]].concat();
        // The identifier and position of the part come before its content
        let extended_xmp = [
            &b"http://ns.adobe.com/xmp/extension/\0"[..],
            &[b'0'; 40],
            b"SECRET",
        ];
        let extended_xmp = extended_xmp.concat();
        let icc = [b"ICC_PROFILE\0\x01\x01", ICC_PROFILE].concat();
        for (marker, data) in [
            (0xE0, &b"JFXX\0\x10SECRET"[..]),
            (0xE1, &exif),
            (0xE1, b"http://ns.adobe.com/xap/1.0/\0<x>SECRET</x>"),
            (0xE1, &extended_xmp),
            (0xE2, &icc),
            (0xE2, b"MPF\0SECRET"),
            (0xED, b"Photoshop 3.0\x008BIMSECRET"),
            (0xEB, b"SECRET"),
            (0xFE, b"SECRET"),
        ] {
            push_jpeg_segment(&mut out, marker, data).unwrap();
        }
        out.extend(&plain[header_end..]);
        // A second image after the end of the first
        out.extend(b"\xFF\xD8\xFF\xE1\0\x08SECRET\xFF\xD9");
        out
    }

    pub fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(data);
        out.extend(crc32(&out[4..]).to_be_bytes());
        out
    }

    pub fn png(orientation: u16) -> Vec<u8> {
        let plain = encoded(ImageFormat::Png);
        let (header, rest) = plain.split_at(8 + 25);
        let (data, end) = rest.split_at(rest.len() - 12);
        let icc = [b"icc\0\0", ICC_PROFILE].concat();
        [
            header,
            &png_chunk(b"iCCP", &icc),
            &png_chunk(b"tEXt", b"Comment\0SECRET"),
            &png_chunk(b"zTXt", b"SECRET\0\0"),
            &png_chunk(b"tIME", b"\x07\xEA\x01\x01\x01\x01\x01"),
            &png_chunk(b"prVt", b"SECRET"),
            data,
            &png_chunk(b"iTXt", b"XML:com.adobe.xmp\0\0\0\0\0SECRET"),
            &png_chunk(b"eXIf", &exif(true, orientation)),
            end,
            b"SECRET",
        ]
        .concat()
    }

    pub fn webp(orientation: u16) -> Vec<u8> {
        let plain = encoded(ImageFormat::WebP);
        let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
        push_webp_chunk(&mut out, b"VP8X", &[0x2C, 0, 0, 0, 23, 0, 0, 15, 0, 0]).unwrap();
        push_webp_chunk(&mut out, b"ICCP", ICC_PROFILE).unwrap();
        out.extend(&plain[12..]);
        push_webp_chunk(&mut out, b"EXIF", &exif(true, orientation)).unwrap();
        push_webp_chunk(&mut out, b"XMP ", b"<x>SECRET</x>").unwrap();
        push_webp_chunk(&mut out, b"what", b"SECRET").unwrap();
        set_riff_len(&mut out);
        out.extend(b"SECRET");
        out
    }

    pub fn set_riff_len(webp: &mut [u8]) {
        let len = (webp.len() - 8) as u32;
        webp[4..8].copy_from_slice(&len.to_le_bytes());
    }

    /// Two frames that repeat forever.
    pub fn gif() -> Vec<u8> {
        let frame = b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0";
        [
            &b"GIF89a\x01\0\x01\0\x80\0\0\x10\x20\x30\xFF\xFF\xFF"[..],
            b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0",
            b"\x21\xFE\x06SECRET\0",
            b"\x21\xFF\x0BXMP DataXMP\x06SECRET\0",
            b"\x21\xF9\x04\0\x05\0\0\0",
            frame,
            b"\x21\xF9\x04\0\x63\0\0\0",
            b"\x21\x01\x0C\0\0\0\0\x01\0\x01\0\x01\x01\0\x01\x06SECRET\0",
            b"\x21\xF9\x04\0\x07\0\0\0",
            frame,
            b"\x3BSECRET",
        ]
        .concat()
    }

    pub fn contains(bytes: &[u8], part: &[u8]) -> bool {
        bytes.windows(part.len()).any(|window| window == part)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::codecs::gif::GifDecoder;
    use image::codecs::webp::WebPDecoder;
    use image::{AnimationDecoder, ImageFormat};

    use super::test_images::*;
    use super::*;
    use crate::services::upload::read_exif_orientation;

    fn clean(bytes: &[u8]) -> Result<Vec<u8>> {
        remove_metadata(detect(bytes).expect("an image"), bytes)
    }

    fn pixels(bytes: &[u8]) -> Vec<u8> {
        image::load_from_memory(bytes).unwrap().into_bytes()
    }

    fn photos(orientation: u16) -> [Vec<u8>; 3] {
        [jpeg(orientation), png(orientation), webp(orientation)]
    }

    /// The names of all tags, to see that nothing else is left.
    fn exif_tags(bytes: &[u8]) -> Vec<String> {
        exif::Reader::new()
            .read_from_container(&mut Cursor::new(bytes))
            .map(|exif| exif.fields().map(|f| f.tag.to_string()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn removes_everything_but_the_orientation_and_color_profile() {
        for orientation in 1..=8 {
            for photo in photos(orientation) {
                assert!(exif_tags(&photo).contains(&"GPSLatitudeRef".to_string()));
                assert_eq!(read_exif_orientation(&photo), u32::from(orientation));

                let cleaned = clean(&photo).unwrap();
                assert!(!contains(&cleaned, SECRET.as_bytes()));
                assert!(contains(&cleaned, ICC_PROFILE));
                assert_eq!(read_exif_orientation(&cleaned), u32::from(orientation));
                let expected: &[&str] = if orientation == 1 {
                    &[]
                } else {
                    &["Orientation"]
                };
                assert_eq!(exif_tags(&cleaned), expected);
                assert_eq!(pixels(&cleaned), pixels(&photo));
                assert_eq!(clean(&cleaned).unwrap(), cleaned, "cleaning is stable");
            }
        }
    }

    #[test]
    fn keeps_images_without_metadata_unchanged() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let plain = encoded(format);
            assert_eq!(clean(&plain).unwrap(), plain);
        }
    }

    #[test]
    fn jpeg_keeps_the_header_first_and_drops_its_thumbnail() {
        let cleaned = clean(&jpeg(6)).unwrap();
        assert_eq!(
            &cleaned[..20],
            b"\xFF\xD8\xFF\xE0\0\x10JFIF\0\x01\x02\x01\0\x48\0\x48\0\0"
        );
        assert_eq!(&cleaned[20..22], b"\xFF\xE1");
        assert!(cleaned.ends_with(b"\xFF\xD9"));
        assert!(!contains(&cleaned, b"MPF"));
    }

    #[test]
    fn jpeg_keeps_the_adobe_color_segment_and_all_scans() {
        // Not a real picture: two scans with escaped bytes, restart markers and fill bytes
        let photo = b"\xFF\xD8\xFF\xEE\0\x14Adobe\0\x64\0\0\0\0\x02SECRET\
            \xFF\xDA\0\x03\x01ab\xFF\0c\xFF\xD0d\xFF\xFE\0\x08SECRET\
            \xFF\xC4\0\x03\x02\xFF\xFF\xDA\0\x03\x03ef\xFF\xD9";
        assert_eq!(
            clean(photo).unwrap(),
            b"\xFF\xD8\xFF\xEE\0\x0EAdobe\0\x64\0\0\0\0\x02\
            \xFF\xDA\0\x03\x01ab\xFF\0c\xFF\xD0d\
            \xFF\xC4\0\x03\x02\xFF\xDA\0\x03\x03ef\xFF\xD9"
        );
    }

    #[test]
    fn webp_flags_match_the_remaining_chunks() {
        assert_eq!(clean(&webp(1)).unwrap()[20], 0x20);
        assert_eq!(clean(&webp(6)).unwrap()[20], 0x28);
        // The orientation did not count before, so it must not count now
        let mut unflagged = webp(6);
        unflagged[20] = 0x20;
        let cleaned = clean(&unflagged).unwrap();
        assert_eq!(cleaned[20], 0x20);
        assert!(!contains(&cleaned, b"EXIF"));
    }

    #[test]
    fn webp_animations_are_cleaned_and_keep_their_frames() {
        let still = encoded(ImageFormat::WebP);
        let mut frame = vec![0, 0, 0, 0, 0, 0, 23, 0, 0, 15, 0, 0, 100, 0, 0, 0];
        frame.extend(&still[12..]);
        push_webp_chunk(&mut frame, b"what", b"SECRET").unwrap();
        let mut animation = b"RIFF\0\0\0\0WEBP".to_vec();
        push_webp_chunk(&mut animation, b"VP8X", &[2, 0, 0, 0, 23, 0, 0, 15, 0, 0]).unwrap();
        push_webp_chunk(&mut animation, b"ANIM", &[0; 6]).unwrap();
        push_webp_chunk(&mut animation, b"ANMF", &frame).unwrap();
        push_webp_chunk(&mut animation, b"ANMF", &frame).unwrap();
        set_riff_len(&mut animation);

        let cleaned = clean(&animation).unwrap();
        assert!(!contains(&cleaned, SECRET.as_bytes()));
        let frames = |bytes: &[u8]| {
            let decoder = WebPDecoder::new(Cursor::new(bytes.to_vec())).unwrap();
            let frames = decoder.into_frames().collect_frames().unwrap();
            frames
                .into_iter()
                .map(|f| f.into_buffer())
                .collect::<Vec<_>>()
        };
        assert_eq!(frames(&cleaned).len(), 2);
        assert_eq!(frames(&cleaned), frames(&animation));
    }

    #[test]
    fn png_animations_keep_their_frames() {
        let still = encoded(ImageFormat::Png);
        let (header, rest) = still.split_at(8 + 25);
        let animation = png_chunk(b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
        let frame = png_chunk(b"fcTL", &[0; 26]);
        let image = [header, &animation, &frame, rest].concat();
        assert_eq!(clean(&image).unwrap(), image);
    }

    #[test]
    fn gif_keeps_its_animation_without_comments() {
        let cleaned = clean(&gif()).unwrap();
        assert!(!contains(&cleaned, SECRET.as_bytes()));
        assert!(!contains(&cleaned, b"XMP"));
        assert!(contains(&cleaned, b"NETSCAPE2.0"));
        assert!(cleaned.ends_with(b"\0\x3B"));
        let decoder = GifDecoder::new(Cursor::new(cleaned)).unwrap();
        let delays: Vec<_> = decoder
            .into_frames()
            .map(|frame| frame.unwrap().delay().numer_denom_ms().0)
            .collect();
        // The delay for the text is gone together with the text
        assert_eq!(delays, [50, 70]);
    }

    #[test]
    fn damaged_images_are_refused_without_a_panic() {
        // Data after the end of the image is not needed
        for (image, trailing) in [(jpeg(6), 14), (png(6), 6), (webp(6), 6), (gif(), 6)] {
            let kind = detect(&image).unwrap();
            for len in 0..image.len() - trailing {
                assert!(
                    remove_metadata(kind, &image[..len]).is_err(),
                    "{kind:?} {len}"
                );
            }
            for position in 0..image.len() {
                for value in [0, 1, 0x7F, 0x80, 0xFF] {
                    let mut changed = image.clone();
                    changed[position] = value;
                    let _ = remove_metadata(kind, &changed);
                    let _ = detect(&changed);
                }
            }
        }
        for kind in [
            ImageKind::Jpeg,
            ImageKind::Png,
            ImageKind::WebP,
            ImageKind::Gif,
        ] {
            assert!(remove_metadata(kind, b"").is_err());
            assert!(remove_metadata(kind, &[0xFF; 64]).is_err());
        }
    }

    #[test]
    fn a_damaged_part_of_the_exif_data_does_not_lose_the_orientation() {
        let mut exif = exif(true, 6);
        assert_eq!(read_orientation(&exif), Some(6));
        exif.truncate(40);
        assert_eq!(read_orientation(&exif), Some(6));
        for len in 0..34 {
            assert_eq!(read_orientation(&exif[..len]), None);
        }
        assert_eq!(read_orientation(b"MM\0*\xFF\xFF\xFF\xFF\0\0"), None);
        assert_eq!(read_orientation(&super::test_images::exif(false, 9)), None);
    }

    #[test]
    fn detects_images_by_content() {
        assert_eq!(detect(&jpeg(1)), Some(ImageKind::Jpeg));
        for head in [
            &b"\0\0\0\x1Cftypavif\0\0\0\0mif1miaf"[..],
            b"\0\0\0\x18ftypheic\0\0\0\0mif1",
            b"II*\0\x08\0\0\0",
            b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<svg xmlns=\"\">",
            b" <svg>",
        ] {
            assert_eq!(detect(head), Some(ImageKind::Unsupported));
            assert!(clean(head).is_err());
        }
        for head in [
            &b""[..],
            // The last word is after the end of the list of brands
            b"\0\0\0\x14ftypisom\0\0\0\0mp42heic",
            b"\0\0\0\0ftyp",
            b"%PDF-1.7",
            b"PK\x03\x04",
            b"RIFF\0\0\0\0WAVE",
            b"<?xml version=\"1.0\"?><gpx/>",
            b"ID3",
        ] {
            assert_eq!(detect(head), None);
        }
    }
}
