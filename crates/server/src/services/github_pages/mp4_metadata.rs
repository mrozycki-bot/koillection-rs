//! Removes metadata from MP4 and MOV files, see [`super::video_metadata`].
//!
//! These files are a tree of boxes: a size, a type and the content. A box that is not needed to play
//! the video becomes a `free` box of the same size, filled with zeros. Metadata can also be a track
//! of its own, such as the position for each second. Those tracks are removed, and so is everything
//! in the media data that no remaining track refers to.

use std::collections::HashMap;

use super::video_metadata::{clean_flac_blocks, Result, Video, DAMAGED, UNSUPPORTED};

/// More boxes than any sensible video has.
const MAX_BOXES: usize = 1_000_000;

/// How much of the tables with the positions and sizes of the samples is read into memory. Enough
/// for about 8 million samples, which are more than 10 hours of video with sound.
const MAX_TABLE_BYTES: u64 = 32 * 1024 * 1024;

/// Names of formats without the name of a device or manufacturer.
const BRANDS: [&[u8; 4]; 48] = [
    b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"iso7", b"iso8", b"iso9", b"isoa",
    b"isob", b"isoc", b"mp41", b"mp42", b"mp71", b"avc1", b"hvc1", b"hev1", b"av01", b"vp09",
    b"qt  ", b"M4V ", b"M4VH", b"M4VP", b"M4A ", b"M4B ", b"3gp4", b"3gp5", b"3gp6", b"3gp7",
    b"3gp8", b"3gp9", b"3gg6", b"3gs7", b"3ge6", b"3g2a", b"3g2b", b"3g2c", b"dash", b"msdh",
    b"msix", b"cmfc", b"cmf2", b"cmfs", b"cmfl", b"dby1", b"mp4v", b"MSNV",
];

#[derive(Debug, Clone, Copy)]
struct Mp4Box {
    kind: [u8; 4],
    start: u64,
    /// The start of the content
    data: u64,
    end: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TrackKind {
    Video,
    Sound,
}

enum Track {
    Kept {
        id: u32,
        kind: TrackKind,
    },
    /// Neither video nor sound
    Other,
    /// Video or sound in a format that is not known
    Unknown(TrackKind),
}

struct Cleaner<'v, 'f> {
    video: &'v mut Video<'f>,
    boxes: usize,
    table_bytes: u64,
    /// Start and end of the samples of the kept tracks
    samples: Vec<(u64, u64)>,
    /// The same of the removed tracks
    removed_samples: Vec<(u64, u64)>,
}

pub fn clean(video: &mut Video) -> Result<()> {
    let end = video.len();
    let mut cleaner = Cleaner {
        video,
        boxes: 0,
        table_bytes: 0,
        samples: Vec::new(),
        removed_samples: Vec::new(),
    };
    cleaner.clean_file(end)
}

impl Cleaner<'_, '_> {
    fn clean_file(&mut self, end: u64) -> Result<()> {
        let boxes = self.boxes(0, end)?;
        let movie = only(&boxes, b"moov")?.ok_or(DAMAGED)?;
        let default_sizes = self.clean_movie(movie)?;

        let mut media = Vec::new();
        for part in &boxes {
            match &part.kind {
                b"moov" => {}
                b"mdat" => media.push(*part),
                b"ftyp" | b"styp" => self.clean_brands(part)?,
                b"moof" => self.clean_fragment(part, &default_sizes)?,
                b"sidx" => self.clean_index(part, &default_sizes)?,
                _ => self.remove(part)?,
            }
        }
        self.clean_media(&media)
    }

    /// Overwrites everything in the media data except the samples of the kept tracks.
    fn clean_media(&mut self, media: &[Mp4Box]) -> Result<()> {
        self.samples.sort_unstable();
        self.removed_samples.sort_unstable();
        // Wrong positions must not publish the samples of a removed track as those of a kept one
        let mut samples = self.samples.iter().peekable();
        let mut kept_until = 0;
        for &(start, end) in &self.removed_samples {
            while let Some(kept) = samples.next_if(|kept| kept.0 < end) {
                kept_until = kept_until.max(kept.1);
            }
            if start < kept_until {
                return Err(DAMAGED);
            }
        }

        let mut samples = self.samples.iter().copied().peekable();
        for part in media {
            let mut kept_until = part.data;
            while let Some((start, end)) = samples.next_if(|(start, _)| *start < part.end) {
                // Samples elsewhere could be metadata
                if start < part.data || end > part.end {
                    return Err(DAMAGED);
                }
                self.video.clear(kept_until, start)?;
                kept_until = kept_until.max(end);
            }
            self.video.clear(kept_until, part.end)?;
        }
        samples.next().map_or(Ok(()), |_| Err(DAMAGED))
    }

    /// The boxes in a part of the file. Checks that they fill it.
    fn boxes(&mut self, start: u64, end: u64) -> Result<Vec<Mp4Box>> {
        let mut boxes = Vec::new();
        let mut at = start;
        while at < end {
            if end - at < 8 {
                self.video.clear(at, end)?;
                break;
            }
            let size = u64::from(self.video.u32(at)?);
            let kind = self.video.array(at + 4)?;
            let (data, size) = match size {
                // The end of a list in QuickTime files, or padding
                0 if kind == [0; 4] => {
                    self.video.clear(at, end)?;
                    break;
                }
                // The last box of a file can leave out its size
                0 if end == self.video.len() && start == 0 => (at + 8, end - at),
                1 => (at + 16, u64::from_be_bytes(self.video.array(at + 8)?)),
                _ => (at + 8, size),
            };
            let next = at
                .checked_add(size)
                .filter(|next| (data..=end).contains(next))
                .ok_or(DAMAGED)?;
            self.boxes += 1;
            if self.boxes > MAX_BOXES {
                return Err(DAMAGED);
            }
            boxes.push(Mp4Box {
                kind,
                start: at,
                data,
                end: next,
            });
            at = next;
        }
        Ok(boxes)
    }

    fn children(&mut self, parent: &Mp4Box) -> Result<Vec<Mp4Box>> {
        self.boxes(parent.data, parent.end)
    }

    fn remove(&mut self, part: &Mp4Box) -> Result<()> {
        self.video.write(part.start + 4, b"free")?;
        self.video.clear(part.data, part.end)
    }

    /// Keeps the first `len` bytes of the content.
    fn keep(&mut self, part: &Mp4Box, len: u64) -> Result<()> {
        if part.end - part.data < len {
            return Err(DAMAGED);
        }
        self.video.clear(part.data + len, part.end)
    }

    /// Keeps a table with entries of `entry` bytes. Their number is at `count_at` in the content,
    /// and they follow it.
    fn keep_table(&mut self, part: &Mp4Box, count_at: u64, entry: u64) -> Result<()> {
        let len = self.table_len(part, count_at, entry)?;
        self.keep(part, count_at + 4 + len)
    }

    /// The size of the entries of a table, see [`Self::keep_table`].
    fn table_len(&mut self, part: &Mp4Box, count_at: u64, entry: u64) -> Result<u64> {
        let first = count_at + 4;
        if part.end - part.data < first {
            return Err(DAMAGED);
        }
        let len = u64::from(self.video.u32(part.data + count_at)?) * entry;
        (len <= part.end - part.data - first)
            .then_some(len)
            .ok_or(DAMAGED)
    }

    /// Reads the entries of a table, see [`Self::keep_table`].
    fn read_table(&mut self, part: &Mp4Box, count_at: u64, entry: u64) -> Result<Vec<u8>> {
        let len = self.table_len(part, count_at, entry)?;
        self.read_entries(part.data + count_at + 4, len)
    }

    fn read_entries(&mut self, at: u64, len: u64) -> Result<Vec<u8>> {
        self.table_bytes = self.table_bytes.saturating_add(len);
        if self.table_bytes > MAX_TABLE_BYTES {
            return Err("The video has too many parts to remove its metadata");
        }
        self.video.bytes(at, len)
    }

    /// The version of a box, which decides about the length of its times.
    fn version(&mut self, part: &Mp4Box) -> Result<u8> {
        if part.end - part.data < 4 {
            return Err(DAMAGED);
        }
        let [version] = self.video.array(part.data)?;
        (version <= 1).then_some(version).ok_or(DAMAGED)
    }

    /// Clears a part of the content.
    fn clear(&mut self, part: &Mp4Box, start: u64, end: u64) -> Result<()> {
        self.video.clear(part.data + start, part.data + end)
    }

    /// Manufacturers use names of their own next to those of the format.
    fn clean_brands(&mut self, part: &Mp4Box) -> Result<()> {
        // Older formats have no names here
        const REPLACEMENT: &[u8] = b"isom";
        let len = part.end - part.data;
        if !(8..=1024).contains(&len) {
            return Err(DAMAGED);
        }
        let mut content = self.video.bytes(part.data, len)?;
        let (brands, rest) = content.as_chunks_mut::<4>();
        rest.fill(0);
        for i in (0..brands.len()).filter(|i| *i != 1) {
            if !BRANDS.contains(&&brands[i]) {
                brands[i].copy_from_slice(REPLACEMENT);
                if i == 0 {
                    // The version of the first name
                    brands[1].fill(0);
                }
            }
        }
        self.video.write(part.data, &content)
    }

    /// Returns the kept tracks, with the default size of their samples in fragments.
    fn clean_movie(&mut self, movie: &Mp4Box) -> Result<HashMap<u32, u32>> {
        let children = self.children(movie)?;
        only(&children, b"mvhd")?.ok_or(DAMAGED)?;
        let mut kept = HashMap::new();
        let mut kinds = Vec::new();
        let mut unknown = Vec::new();
        for part in &children {
            match &part.kind {
                b"mvhd" => {
                    let times = if self.version(part)? == 0 { 8 } else { 16 };
                    let numbers = 4 + times + 4 + times / 2;
                    self.keep(part, numbers + 80)?;
                    self.clear(part, 4, 4 + times)?;
                    // Unused, and the times of the preview and the selection
                    self.clear(part, numbers + 6, numbers + 16)?;
                    self.clear(part, numbers + 52, numbers + 76)?;
                }
                b"trak" => match self.clean_track(part)? {
                    Track::Kept { id, kind } => {
                        if kept.insert(id, 0).is_some() {
                            return Err(DAMAGED);
                        }
                        kinds.push(kind);
                    }
                    Track::Other => self.remove(part)?,
                    Track::Unknown(kind) => {
                        self.remove(part)?;
                        unknown.push(kind);
                    }
                },
                // After the tracks
                b"mvex" => {}
                _ => self.remove(part)?,
            }
        }
        // For example a second sound track that only some players know can go, but not the only one
        if kinds.is_empty() || unknown.iter().any(|kind| !kinds.contains(kind)) {
            return Err(UNSUPPORTED);
        }
        if let Some(defaults) = only(&children, b"mvex")? {
            self.clean_fragment_defaults(defaults, &mut kept)?;
        }
        Ok(kept)
    }

    fn clean_track(&mut self, track: &Mp4Box) -> Result<Track> {
        let children = self.children(track)?;
        let media = only(&children, b"mdia")?.ok_or(DAMAGED)?;
        let media_children = self.children(media)?;
        let handler = only(&media_children, b"hdlr")?.ok_or(DAMAGED)?;
        if handler.end - handler.data < 12 {
            return Err(DAMAGED);
        }
        let kind = match &self.video.array(handler.data + 8)? {
            b"vide" => TrackKind::Video,
            b"soun" => TrackKind::Sound,
            _ => {
                self.find_removed_samples(&media_children)?;
                return Ok(Track::Other);
            }
        };

        let header = only(&children, b"tkhd")?.ok_or(DAMAGED)?;
        let times = if self.version(header)? == 0 { 8 } else { 16 };
        // The number of the track, an unused field and the duration follow the times
        let after = 4 + times + 8 + times / 2;
        self.keep(header, after + 60)?;
        self.clear(header, 4, 4 + times)?;
        self.clear(header, 4 + times + 4, 4 + times + 8)?;
        self.clear(header, after, after + 8)?;
        self.clear(header, after + 14, after + 16)?;
        let id = self.video.u32(header.data + 4 + times)?;

        for part in &children {
            match &part.kind {
                b"tkhd" | b"mdia" => {}
                b"edts" => {
                    for part in self.children(part)? {
                        if &part.kind == b"elst" {
                            let entry = if self.version(&part)? == 0 { 12 } else { 20 };
                            self.keep_table(&part, 4, entry)?;
                        } else {
                            self.remove(&part)?;
                        }
                    }
                }
                // The size of the picture in QuickTime files
                b"tapt" => {
                    for part in self.children(part)? {
                        match &part.kind {
                            b"clef" | b"prof" | b"enof" => self.keep(&part, 12)?,
                            _ => self.remove(&part)?,
                        }
                    }
                }
                _ => self.remove(part)?,
            }
        }
        for part in &media_children {
            match &part.kind {
                b"mdhd" => {
                    let times = if self.version(part)? == 0 { 8 } else { 16 };
                    self.keep(part, 4 + times + 4 + times / 2 + 4)?;
                    self.clear(part, 4, 4 + times)?;
                }
                b"hdlr" => self.clean_handler(part)?,
                b"minf" => {}
                _ => self.remove(part)?,
            }
        }
        let info = only(&media_children, b"minf")?.ok_or(DAMAGED)?;
        let children = self.children(info)?;
        for part in &children {
            match &part.kind {
                b"vmhd" => self.keep(part, 12)?,
                b"smhd" => self.keep(part, 8)?,
                b"hdlr" => self.clean_handler(part)?,
                b"dinf" => {
                    for part in self.children(part)? {
                        if &part.kind == b"dref" {
                            self.clean_references(&part)?;
                        } else {
                            self.remove(&part)?;
                        }
                    }
                }
                b"stbl" => {}
                _ => self.remove(part)?,
            }
        }
        let tables = only(&children, b"stbl")?.ok_or(DAMAGED)?;
        if self.clean_sample_tables(tables, kind)? {
            Ok(Track::Kept { id, kind })
        } else {
            self.find_removed_samples(&media_children)?;
            Ok(Track::Unknown(kind))
        }
    }

    /// Keeps only the type of the track. The name often contains the manufacturer.
    fn clean_handler(&mut self, part: &Mp4Box) -> Result<()> {
        if part.end - part.data < 12 {
            return Err(DAMAGED);
        }
        if !matches!(&self.video.array(part.data + 4)?, b"mhlr" | b"dhlr") {
            self.clear(part, 4, 8)?;
        }
        self.video.clear(part.data + 12, part.end)
    }

    /// The media data must be in this file. A reference to it can still contain a path.
    fn clean_references(&mut self, part: &Mp4Box) -> Result<()> {
        self.version(part)?;
        for entry in self.boxes_after(part, 8)? {
            let is_known = matches!(&entry.kind, b"url " | b"urn " | b"alis");
            if entry.end - entry.data < 4 || !is_known {
                return Err(DAMAGED);
            }
            if self.video.u32(entry.data)? & 1 == 0 {
                return Err("The video needs other files");
            }
            self.keep(&entry, 4)?;
        }
        Ok(())
    }

    /// The boxes after the first `skipped` bytes of the content.
    fn boxes_after(&mut self, part: &Mp4Box, skipped: u64) -> Result<Vec<Mp4Box>> {
        if part.end - part.data < skipped {
            return Err(DAMAGED);
        }
        self.boxes(part.data + skipped, part.end)
    }

    /// Returns whether the format of the samples is known.
    fn clean_sample_tables(&mut self, tables: &Mp4Box, kind: TrackKind) -> Result<bool> {
        let children = self.children(tables)?;
        let formats = only(&children, b"stsd")?.ok_or(DAMAGED)?;
        let Some(frame_size) = self.clean_formats(formats, kind)? else {
            return Ok(false);
        };
        for part in &children {
            match &part.kind {
                b"stsd" => {}
                b"stts" | b"ctts" => {
                    self.keep_table(part, 4, 8)?;
                }
                b"stss" | b"stps" | b"stco" => {
                    self.keep_table(part, 4, 4)?;
                }
                b"co64" => {
                    self.keep_table(part, 4, 8)?;
                }
                b"stsc" => {
                    self.keep_table(part, 4, 12)?;
                }
                b"stsz" => {
                    if self.fixed_sample_size(part)? == 0 {
                        self.keep_table(part, 8, 4)?;
                    } else {
                        self.keep(part, 12)?;
                    }
                }
                b"cslg" => {
                    let len = if self.version(part)? == 0 { 24 } else { 44 };
                    self.keep(part, len)?;
                }
                _ => self.remove(part)?,
            }
        }
        if frame_size.is_some() || kind == TrackKind::Sound {
            let sizes = only(&children, b"stsz")?.ok_or(UNSUPPORTED)?;
            let fixed_size = self.fixed_sample_size(sizes)?;
            // QuickTime files can say 1, whatever the size is. Without the size of a frame, more is
            // needed to find the samples then.
            if fixed_size == 1 && frame_size.is_none()
                || frame_size.is_some_and(|size| fixed_size != 1 && fixed_size != size)
            {
                return Err(UNSUPPORTED);
            }
        }
        for (start, end) in self.find_samples(&children, frame_size)? {
            add_samples(&mut self.samples, start, end);
        }
        Ok(true)
    }

    /// The size of all samples, or 0 if each has its own.
    fn fixed_sample_size(&mut self, sizes: &Mp4Box) -> Result<u64> {
        if sizes.end - sizes.data < 12 {
            return Err(DAMAGED);
        }
        Ok(u64::from(self.video.u32(sizes.data + 4)?))
    }

    /// Reads where the samples of a track are. `frame_size` is the size of a sample, if it is known
    /// from the format.
    fn find_samples(
        &mut self,
        tables: &[Mp4Box],
        frame_size: Option<u64>,
    ) -> Result<Vec<(u64, u64)>> {
        let (offsets, offset_size) = match (only(tables, b"stco")?, only(tables, b"co64")?) {
            (Some(offsets), None) => (offsets, 4),
            (None, Some(offsets)) => (offsets, 8),
            _ => return Err(DAMAGED),
        };
        let offsets = self.read_table(offsets, 4, offset_size)?;
        let offsets = offsets.chunks_exact(offset_size as usize).map(number);

        let chunks = only(tables, b"stsc")?.ok_or(DAMAGED)?;
        let chunks = self.read_table(chunks, 4, 12)?;
        let mut chunks = chunks.as_chunks::<12>().0.iter().peekable();

        // Sizes can also be in another table, which is rare
        let sizes = only(tables, b"stsz")?.ok_or(UNSUPPORTED)?;
        let fixed_size = match self.fixed_sample_size(sizes)? {
            0 => 0,
            size => frame_size.unwrap_or(size),
        };
        let mut left = u64::from(self.video.u32(sizes.data + 8)?);
        let sizes = if fixed_size == 0 {
            self.read_table(sizes, 8, 4)?
        } else {
            Vec::new()
        };
        let mut sizes = sizes.as_chunks::<4>().0.iter().map(|size| number(size));

        let mut samples = Vec::new();
        let mut per_chunk = 0;
        for (i, start) in (1..).zip(offsets) {
            while let Some(entry) = chunks.next_if(|entry| number(&entry[..4]) <= i) {
                per_chunk = number(&entry[4..8]);
            }
            let count = left.min(per_chunk);
            left -= count;
            let size = if fixed_size == 0 {
                sizes.by_ref().take(count as usize).sum()
            } else {
                // Both are at most 32 bits long
                count * fixed_size
            };
            let end = start.checked_add(size).ok_or(DAMAGED)?;
            add_samples(&mut samples, start, end);
        }
        Ok(samples)
    }

    /// Finds the samples of a track that is removed.
    fn find_removed_samples(&mut self, media: &[Mp4Box]) -> Result<()> {
        let info = only(media, b"minf")?.ok_or(DAMAGED)?;
        let info = self.children(info)?;
        let tables = only(&info, b"stbl")?.ok_or(DAMAGED)?;
        let tables = self.children(tables)?;
        for (start, end) in self.find_samples(&tables, None)? {
            add_samples(&mut self.removed_samples, start, end);
        }
        Ok(())
    }

    /// Cleans the descriptions of the sample formats. Returns `None` if one is not known. The value
    /// is the size of a sample if it depends only on the format, as for sound without compression.
    fn clean_formats(&mut self, part: &Mp4Box, kind: TrackKind) -> Result<Option<Option<u64>>> {
        let version = self.version(part)?;
        let formats = self.boxes_after(part, 8)?;
        let mut frame_size = None;
        for (i, format) in formats.iter().enumerate() {
            let size = match (kind, &format.kind) {
                (
                    TrackKind::Video,
                    b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" | b"dva1" | b"dvav"
                    | b"vp08" | b"vp09" | b"av01" | b"mp4v" | b"s263",
                ) => {
                    self.clean_video_format(format)?;
                    None
                }
                (
                    TrackKind::Sound,
                    b"mp4a" | b"alac" | b"Opus" | b"fLaC" | b"ac-3" | b"ec-3" | b"samr" | b"sawb"
                    | b".mp3" | b"ipcm" | b"fpcm" | b"sowt" | b"twos" | b"raw " | b"in24" | b"in32"
                    | b"fl32" | b"fl64" | b"lpcm" | b"ulaw" | b"alaw",
                ) => self.clean_sound_format(format, version)?,
                _ => return Ok(None),
            };
            if i > 0 && size != frame_size {
                return Err(UNSUPPORTED);
            }
            frame_size = size;
        }
        if formats.is_empty() {
            return Err(DAMAGED);
        }
        Ok(Some(frame_size))
    }

    fn clean_video_format(&mut self, format: &Mp4Box) -> Result<()> {
        let children = self.boxes_after(format, 78)?;
        self.clear(format, 0, 6)?;
        // The manufacturer
        self.clear(format, 10, 24)?;
        self.clear(format, 36, 40)?;
        // The name of the encoder
        self.clear(format, 42, 74)?;
        for part in &children {
            match &part.kind {
                b"avcC" | b"hvcC" | b"lhvC" | b"av1C" | b"vpcC" | b"dvcC" | b"dvvC" | b"dvwC"
                | b"esds" | b"d263" => {}
                b"colr" => self.clean_color(part)?,
                b"pasp" => self.keep(part, 8)?,
                b"clap" => self.keep(part, 32)?,
                b"fiel" => self.keep(part, 2)?,
                b"btrt" => self.keep(part, 12)?,
                b"mdcv" => self.keep(part, 24)?,
                b"clli" => self.keep(part, 4)?,
                b"SmDm" => self.keep(part, 28)?,
                b"CoLL" => self.keep(part, 8)?,
                b"gama" => self.keep(part, 4)?,
                _ => self.remove(part)?,
            }
        }
        Ok(())
    }

    /// Keeps the numbers or the profile that describe the colors.
    fn clean_color(&mut self, part: &Mp4Box) -> Result<()> {
        if part.end - part.data < 4 {
            return Err(DAMAGED);
        }
        match &self.video.array(part.data)? {
            b"nclx" => self.keep(part, 11),
            b"nclc" => self.keep(part, 10),
            b"prof" | b"rICC" => Ok(()),
            _ => self.remove(part),
        }
    }

    /// Returns the size of a sample if it depends only on the format.
    fn clean_sound_format(&mut self, format: &Mp4Box, table_version: u8) -> Result<Option<u64>> {
        if format.end - format.data < 28 {
            return Err(DAMAGED);
        }
        let head = self.video.array::<28>(format.data)?;
        let version = number(&head[8..10]);
        // Only QuickTime files have more fields
        let len = match version {
            1 if table_version == 0 => 44,
            2 if table_version == 0 => 64,
            0 | 1 => 28,
            _ => return Err(DAMAGED),
        };
        let children = self.boxes_after(format, len)?;
        self.clear(format, 0, 6)?;
        // The manufacturer
        self.clear(format, 10, 16)?;

        let channels = number(&head[16..18]);
        let bits = number(&head[18..20]);
        let frame_size = match &format.kind {
            b"sowt" | b"twos" | b"raw " | b"in24" | b"in32" | b"fl32" | b"fl64" | b"lpcm"
            | b"ulaw" | b"alaw"
                if version == 2 =>
            {
                Some(u64::from(self.video.u32(format.data + 56)?))
            }
            b"sowt" | b"twos" | b"raw " | b"lpcm" => Some(bits / 8 * channels),
            b"in24" => Some(3 * channels),
            b"in32" | b"fl32" => Some(4 * channels),
            b"fl64" => Some(8 * channels),
            b"ulaw" | b"alaw" => Some(channels),
            _ => None,
        };
        if frame_size == Some(0) {
            return Err(DAMAGED);
        }
        for part in &children {
            if &part.kind == b"wave" {
                // The same boxes again, in QuickTime files
                for part in self.children(part)? {
                    self.clean_sound_format_part(&part)?;
                }
            } else {
                self.clean_sound_format_part(part)?;
            }
        }
        Ok(frame_size)
    }

    fn clean_sound_format_part(&mut self, part: &Mp4Box) -> Result<()> {
        match &part.kind {
            b"esds" | b"dOps" | b"alac" | b"dac3" | b"dec3" | b"chan" | b"chnl" | b"frma"
            | b"srat" => Ok(()),
            b"pcmC" => self.keep(part, 6),
            b"enda" => self.keep(part, 2),
            b"btrt" => self.keep(part, 12),
            b"damr" => {
                self.keep(part, 9)?;
                // The manufacturer
                self.clear(part, 0, 4)
            }
            b"dfLa" => {
                self.version(part)?;
                clean_flac_blocks(self.video, part.data + 4, part.end)
            }
            // The entry of this format in the list of the older format
            b"mp4a" => self.keep(part, 4),
            _ => self.remove(part),
        }
    }

    fn clean_fragment_defaults(
        &mut self,
        part: &Mp4Box,
        kept: &mut HashMap<u32, u32>,
    ) -> Result<()> {
        for part in self.children(part)? {
            match &part.kind {
                b"mehd" => {
                    let len = if self.version(&part)? == 0 { 8 } else { 12 };
                    self.keep(&part, len)?;
                }
                b"trex" => {
                    self.keep(&part, 24)?;
                    let id = self.video.u32(part.data + 4)?;
                    let size = self.video.u32(part.data + 16)?;
                    match kept.get_mut(&id) {
                        Some(default_size) => *default_size = size,
                        None => self.remove(&part)?,
                    }
                }
                _ => self.remove(&part)?,
            }
        }
        Ok(())
    }

    fn clean_fragment(
        &mut self,
        fragment: &Mp4Box,
        default_sizes: &HashMap<u32, u32>,
    ) -> Result<()> {
        // Where the samples of a track start if it does not say so
        let mut next_start = fragment.start;
        for part in self.children(fragment)? {
            match &part.kind {
                b"mfhd" => self.keep(&part, 8)?,
                b"traf" => {
                    next_start = self.clean_track_fragment(
                        &part,
                        fragment.start,
                        next_start,
                        default_sizes,
                    )?;
                }
                _ => self.remove(&part)?,
            }
        }
        Ok(())
    }

    /// Returns the end of the samples.
    fn clean_track_fragment(
        &mut self,
        fragment: &Mp4Box,
        movie_start: u64,
        previous_end: u64,
        default_sizes: &HashMap<u32, u32>,
    ) -> Result<u64> {
        let children = self.children(fragment)?;
        let header = only(&children, b"tfhd")?.ok_or(DAMAGED)?;
        if header.end - header.data < 8 {
            return Err(DAMAGED);
        }
        let flags = self.video.u32(header.data)?;
        let id = self.video.u32(header.data + 4)?;
        let default_size = default_sizes.get(&id);
        // The optional fields, in this order
        let mut len = 8;
        let mut field = |flag: u32, size: u64| {
            (flags & flag != 0).then(|| {
                len += size;
                len - size
            })
        };
        let base = field(0x01, 8);
        field(0x02, 4);
        field(0x08, 4);
        let size = field(0x10, 4);
        field(0x20, 4);
        self.keep(header, len)?;
        let base = match base {
            Some(at) => u64::from_be_bytes(self.video.array(header.data + at)?),
            None if flags & 0x02_0000 != 0 => movie_start,
            None => previous_end,
        };
        let sample_size = match size {
            Some(at) => self.video.u32(header.data + at)?,
            None => default_size.copied().unwrap_or(0),
        };

        let mut end = base;
        for part in &children {
            match &part.kind {
                b"tfhd" => {}
                b"tfdt" => {
                    let len = if self.version(part)? == 0 { 8 } else { 12 };
                    self.keep(part, len)?;
                }
                b"trun" => {
                    let (start, size) = self.clean_run(part, base, end, sample_size)?;
                    end = start.checked_add(size).ok_or(DAMAGED)?;
                    let samples = if default_size.is_some() {
                        &mut self.samples
                    } else {
                        &mut self.removed_samples
                    };
                    add_samples(samples, start, end);
                }
                _ => self.remove(part)?,
            }
        }
        if default_size.is_none() {
            self.remove(fragment)?;
        }
        Ok(end)
    }

    /// Returns the start and the size of the samples in a run.
    fn clean_run(
        &mut self,
        part: &Mp4Box,
        base: u64,
        previous_end: u64,
        default_size: u32,
    ) -> Result<(u64, u64)> {
        if part.end - part.data < 8 {
            return Err(DAMAGED);
        }
        let flags = self.video.u32(part.data)?;
        let count = u64::from(self.video.u32(part.data + 4)?);
        let len_if = |flag: u32| if flags & flag == 0 { 0 } else { 4 };
        let first = 8 + len_if(0x01) + len_if(0x04);
        let entry = len_if(0x100) + len_if(0x200) + len_if(0x400) + len_if(0x800);
        self.keep(part, first + count * entry)?;
        let start = if flags & 0x01 == 0 {
            previous_end
        } else {
            let offset = i32::from_be_bytes(self.video.array(part.data + 8)?);
            base.checked_add_signed(offset.into()).ok_or(DAMAGED)?
        };
        let size = if flags & 0x200 == 0 {
            count * u64::from(default_size)
        } else {
            let size_at = len_if(0x100) as usize;
            self.read_entries(part.data + first, count * entry)?
                .chunks_exact(entry as usize)
                .map(|entry| number(&entry[size_at..size_at + 4]))
                .sum()
        };
        Ok((start, size))
    }

    /// The index of the fragments of a track.
    fn clean_index(&mut self, part: &Mp4Box, kept: &HashMap<u32, u32>) -> Result<()> {
        let fixed = if self.version(part)? == 0 { 24 } else { 32 };
        if part.end - part.data < fixed {
            return Err(DAMAGED);
        }
        if !kept.contains_key(&self.video.u32(part.data + 4)?) {
            return self.remove(part);
        }
        let count = number(&self.video.array::<2>(part.data + fixed - 2)?);
        self.clear(part, fixed - 4, fixed - 2)?;
        self.keep(part, fixed + count * 12)
    }
}

fn add_samples(samples: &mut Vec<(u64, u64)>, start: u64, end: u64) {
    match samples.last_mut() {
        _ if start == end => {}
        Some(last) if last.1 == start => last.1 = end,
        _ => samples.push((start, end)),
    }
}

/// The box of this type, of which there can be only one.
fn only<'a>(boxes: &'a [Mp4Box], kind: &[u8; 4]) -> Result<Option<&'a Mp4Box>> {
    let mut found = boxes.iter().filter(|part| &part.kind == kind);
    let first = found.next();
    found.next().map_or(Ok(first), |_| Err(DAMAGED))
}

fn number(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b))
}
