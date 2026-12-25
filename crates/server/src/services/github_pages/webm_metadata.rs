//! Removes metadata from WebM and Matroska files, see [`super::video_metadata`].
//!
//! These files are a tree of elements: an ID, a size and the content. An element that is not needed
//! to play the video becomes a `Void` element of the same size, filled with zeros.

use std::collections::HashMap;

use super::video_metadata::{clean_flac_blocks, Result, Video, DAMAGED, UNSUPPORTED};

/// The start of every such file.
pub const SIGNATURE: &[u8] = b"\x1A\x45\xDF\xA3";

/// Enough for more than 10 hours of video with sound.
const MAX_ELEMENTS: usize = 20_000_000;

/// The longest configuration of a codec that is read into memory.
const MAX_CODEC_PRIVATE: u64 = 4 * 1024 * 1024;

const EBML: u32 = 0x1A45_DFA3;
const DOC_TYPE: u32 = 0x4282;
const VOID: u32 = 0xEC;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const SEEK: u32 = 0x4DBB;
const SEEK_ID: u32 = 0x53AB;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const CONTENT_ENCODINGS: u32 = 0x6D80;
const CLUSTER: u32 = 0x1F43_B675;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const CUES: u32 = 0x1C53_BB6B;
const CUE_POINT: u32 = 0xBB;
const CUE_TRACK_POSITIONS: u32 = 0xB7;
const CUE_TRACK: u32 = 0xF7;
const CHAPTERS: u32 = 0x1043_A770;
const ATTACHMENTS: u32 = 0x1941_A469;
const TAGS: u32 = 0x1254_C367;

/// What happens to an element inside another one. Those without a rule are removed.
#[derive(Clone, Copy)]
enum Rule {
    /// Stays, if its content is not longer than this
    Keep(u64),
    /// Stays, but is empty: a text that every file must have
    Clear,
    /// Has elements itself
    Inside(fn(u32) -> Option<Rule>),
    /// The video cannot be cleaned
    Refuse,
}

const NUMBER: Rule = Rule::Keep(8);
const TEXT: Rule = Rule::Keep(64);

fn header_rule(id: u32) -> Option<Rule> {
    match id {
        // Versions, and the longest ID and size
        0x4286 | 0x42F7 | 0x42F2 | 0x42F3 | 0x4287 | 0x4285 => Some(NUMBER),
        DOC_TYPE => Some(TEXT),
        _ => None,
    }
}

fn info_rule(id: u32) -> Option<Rule> {
    match id {
        // TimestampScale and Duration
        0x2A_D7B1 | 0x4489 => Some(NUMBER),
        // MuxingApp and WritingApp
        0x4D80 | 0x5741 => Some(Rule::Clear),
        _ => None,
    }
}

fn track_rule(id: u32) -> Option<Rule> {
    match id {
        // Number, UID, type, flags, durations, caches and delays
        TRACK_NUMBER | 0x73C5 | TRACK_TYPE | 0xB9 | 0x88 | 0x55AA | 0x9C | 0x6DE7 | 0x6DF8
        | 0x23_E383 | 0x23_4E7A | 0x23_314F | 0x56AA | 0x56BB => Some(NUMBER),
        // The language, and CodecID
        0x22_B59C | 0x22_B59D | CODEC_ID => Some(TEXT),
        CODEC_PRIVATE => Some(Rule::Keep(MAX_CODEC_PRIVATE)),
        0xE0 => Some(Rule::Inside(picture_rule)),
        0xE1 => Some(Rule::Inside(sound_rule)),
        CONTENT_ENCODINGS => Some(Rule::Inside(encoding_rule)),
        _ => None,
    }
}

fn picture_rule(id: u32) -> Option<Rule> {
    match id {
        // Interlacing, stereo mode, size, cropping, shape and frame rate
        0x9A | 0x9D | 0x53B8 | 0xB0 | 0xBA | 0x54AA | 0x54BB | 0x54CC | 0x54DD | 0x54B0
        | 0x54BA | 0x54B2 | 0x54B3 | 0x23_83E3 => Some(NUMBER),
        0x55B0 => Some(Rule::Inside(color_rule)),
        _ => None,
    }
}

fn color_rule(id: u32) -> Option<Rule> {
    match id {
        0x55B1..=0x55BD => Some(NUMBER),
        0x55D0 => Some(Rule::Inside(|id| {
            matches!(id, 0x55D1..=0x55DA).then_some(NUMBER)
        })),
        _ => None,
    }
}

fn sound_rule(id: u32) -> Option<Rule> {
    // Frequencies, channels and bits
    matches!(id, 0xB5 | 0x78B5 | 0x9F | 0x6264).then_some(NUMBER)
}

/// How the data of a track is compressed in addition to the codec.
fn encoding_rule(id: u32) -> Option<Rule> {
    match id {
        0x6240 => Some(Rule::Inside(encoding_rule)),
        // Order, scope and type
        0x5031..=0x5033 => Some(NUMBER),
        // ContentCompression
        0x5034 => Some(Rule::Inside(|id| match id {
            0x4254 => Some(NUMBER),
            // The same bytes at the start of every frame
            0x4255 => Some(TEXT),
            _ => None,
        })),
        // ContentEncryption
        0x5035 => Some(Rule::Refuse),
        _ => None,
    }
}

fn block_group_rule(id: u32) -> Option<Rule> {
    match id {
        BLOCK => Some(Rule::Keep(u64::MAX)),
        // The duration, references to other blocks and the end of the sound
        0x9B | 0xFA | 0xFB | 0x75A2 => Some(NUMBER),
        _ => None,
    }
}

fn cue_position_rule(id: u32) -> Option<Rule> {
    // The track and positions
    matches!(id, CUE_TRACK | 0xF1 | 0xF0 | 0xB2 | 0x5378 | 0xEA).then_some(NUMBER)
}

fn seek_rule(id: u32) -> Option<Rule> {
    // The ID and position of an element
    matches!(id, SEEK_ID | 0x53AC).then_some(NUMBER)
}

#[derive(Clone, Copy)]
struct Element {
    id: u32,
    start: u64,
    /// The start of the content
    data: u64,
    /// `None` if the size is unknown, as in a recording that was not finished
    end: Option<u64>,
}

struct Cleaner<'v, 'f> {
    video: &'v mut Video<'f>,
    elements: usize,
    /// The types of the kept tracks by their numbers
    tracks: HashMap<u64, u64>,
}

pub fn clean(video: &mut Video) -> Result<()> {
    let end = video.len();
    let mut cleaner = Cleaner {
        video,
        elements: 0,
        tracks: HashMap::new(),
    };
    cleaner.clean_file(end)
}

impl Cleaner<'_, '_> {
    fn clean_file(&mut self, end: u64) -> Result<()> {
        let header = self.element(0, end)?;
        if header.id != EBML {
            return Err(DAMAGED);
        }
        self.clean_inside(&header, header_rule)?;
        let mut at = header.end.ok_or(DAMAGED)?;
        let mut has_segment = false;
        while at < end {
            let element = self.element(at, end)?;
            at = element.end.unwrap_or(end);
            match element.id {
                SEGMENT if !has_segment => {
                    has_segment = true;
                    self.clean_segment(element.data, at)?;
                }
                VOID => self.remove(&element)?,
                _ => return Err(DAMAGED),
            }
        }
        if self.tracks.is_empty() {
            return Err(DAMAGED);
        }
        Ok(())
    }

    fn clean_segment(&mut self, start: u64, end: u64) -> Result<()> {
        let mut cues = Vec::new();
        let mut at = start;
        while at < end {
            let element = self.element(at, end)?;
            match element.id {
                CLUSTER => {
                    at = self.clean_cluster(&element, end)?;
                    continue;
                }
                SEEK_HEAD => self.clean_seek_head(&element)?,
                INFO => self.clean_inside(&element, info_rule)?,
                TRACKS => self.clean_tracks(&element)?,
                // They can come before the tracks
                CUES => cues.push(element),
                _ => self.remove(&element)?,
            }
            at = element.end.ok_or(DAMAGED)?;
        }
        for element in cues {
            self.clean_cues(&element)?;
        }
        Ok(())
    }

    /// Reads the ID and the size of an element, which must be in the file up to `limit`.
    fn element(&mut self, start: u64, limit: u64) -> Result<Element> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(DAMAGED);
        }
        let mut buffer = [0; 12];
        let available = (limit - start).min(12) as usize;
        self.video.read(start, &mut buffer[..available])?;
        let bytes = &buffer[..available];

        let id_len = length(bytes)?;
        if id_len > 4 {
            return Err(DAMAGED);
        }
        let id = bytes.get(..id_len).ok_or(DAMAGED)?;
        let id = id.iter().fold(0, |n, b| n << 8 | u32::from(*b));
        let (size, size_len) = variable_number(&bytes[id_len..])?;
        let data = start + (id_len + size_len) as u64;
        let end = match size {
            Some(size) => Some(
                data.checked_add(size)
                    .filter(|end| *end <= limit)
                    .ok_or(DAMAGED)?,
            ),
            None => None,
        };
        Ok(Element {
            id,
            start,
            data,
            end,
        })
    }

    /// Calls `visit` for every element inside of `parent`.
    fn for_each(
        &mut self,
        parent: &Element,
        mut visit: impl FnMut(&mut Self, &Element) -> Result<()>,
    ) -> Result<()> {
        let end = parent.end.ok_or(DAMAGED)?;
        let mut at = parent.data;
        while at < end {
            let element = self.element(at, end)?;
            at = element.end.ok_or(DAMAGED)?;
            visit(self, &element)?;
        }
        Ok(())
    }

    /// Replaces an element with an empty one.
    fn remove(&mut self, element: &Element) -> Result<()> {
        let end = element.end.ok_or(DAMAGED)?;
        let mut header = [0; 9];
        let len = end - element.start;
        header[0] = VOID as u8;
        // The size takes one byte or, for longer elements, eight
        let header_len = match u8::try_from(len - 2) {
            Ok(size) if size < 0x7F => {
                header[1] = 0x80 | size;
                2
            }
            _ => {
                header[1..].copy_from_slice(&(len - 9).to_be_bytes());
                header[1] = 0x01;
                9
            }
        };
        let is_empty_void = element.id == VOID && element.data == end;
        if !is_empty_void {
            self.video.write(element.start, &header[..header_len])?;
            self.video.clear(element.start + header_len as u64, end)?;
        }
        Ok(())
    }

    fn clean_inside(&mut self, parent: &Element, rule: fn(u32) -> Option<Rule>) -> Result<()> {
        self.for_each(parent, |cleaner, element| {
            let end = element.end.ok_or(DAMAGED)?;
            match rule(element.id) {
                Some(Rule::Keep(len)) if end - element.data <= len => Ok(()),
                Some(Rule::Keep(_)) => Err(DAMAGED),
                Some(Rule::Clear) => cleaner.video.clear(element.data, end),
                Some(Rule::Inside(rule)) => cleaner.clean_inside(element, rule),
                Some(Rule::Refuse) => Err(UNSUPPORTED),
                None => cleaner.remove(element),
            }
        })
    }

    fn number(&mut self, element: &Element) -> Result<u64> {
        let end = element.end.ok_or(DAMAGED)?;
        let len = end - element.data;
        if len > 8 {
            return Err(DAMAGED);
        }
        let bytes = self.video.bytes(element.data, len)?;
        Ok(bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
    }

    fn clean_tracks(&mut self, tracks: &Element) -> Result<()> {
        const PICTURE: u64 = 1;
        const SOUND: u64 = 2;

        let mut unknown = Vec::new();
        self.for_each(tracks, |cleaner, track| {
            if track.id != TRACK_ENTRY {
                return cleaner.remove(track);
            }
            let (mut number, mut kind) = (None, None);
            let mut codec = Vec::new();
            let mut private = None;
            cleaner.for_each(track, |cleaner, element| {
                match element.id {
                    TRACK_NUMBER => number = Some(cleaner.number(element)?),
                    TRACK_TYPE => kind = Some(cleaner.number(element)?),
                    CODEC_ID => {
                        let end = element.end.ok_or(DAMAGED)?;
                        let len = (end - element.data).min(64);
                        codec = cleaner.video.bytes(element.data, len)?;
                    }
                    CODEC_PRIVATE => private = Some(*element),
                    _ => {}
                }
                Ok(())
            })?;
            let (number, kind) = (number.ok_or(DAMAGED)?, kind.ok_or(DAMAGED)?);
            let is_known = match kind {
                PICTURE => matches!(
                    codec.trim_ascii_end(),
                    b"V_VP8" | b"V_VP9" | b"V_AV1" | b"V_MPEG4/ISO/AVC" | b"V_MPEGH/ISO/HEVC"
                ),
                SOUND => {
                    matches!(
                        codec.as_slice(),
                        b"A_OPUS"
                            | b"A_VORBIS"
                            | b"A_FLAC"
                            | b"A_AC3"
                            | b"A_EAC3"
                            | b"A_MPEG/L3"
                            | b"A_PCM/INT/LIT"
                            | b"A_PCM/FLOAT/IEEE"
                    ) || codec.starts_with(b"A_AAC")
                }
                // Subtitles and metadata, for example
                _ => return cleaner.remove(track),
            };
            if !is_known {
                unknown.push(kind);
                return cleaner.remove(track);
            }
            if cleaner.tracks.insert(number, kind).is_some() {
                return Err(DAMAGED);
            }
            cleaner.clean_inside(track, track_rule)?;
            match (codec.as_slice(), private) {
                (b"A_VORBIS", Some(private)) => cleaner.clean_vorbis_headers(&private),
                (b"A_FLAC", Some(private)) => {
                    let end = private.end.ok_or(DAMAGED)?;
                    if &cleaner.video.array(private.data)? != b"fLaC" {
                        return Err(DAMAGED);
                    }
                    clean_flac_blocks(cleaner.video, private.data + 4, end)
                }
                _ => Ok(()),
            }
        })?;
        let is_kept = |kind: &u64| self.tracks.values().any(|kept| kept == kind);
        // For example a second sound track that only some players know can go, but not the only one
        if self.tracks.is_empty() || !unknown.iter().all(is_kept) {
            return Err(UNSUPPORTED);
        }
        Ok(())
    }

    /// Empties the second of the three headers of Vorbis sound, which can hold any texts.
    fn clean_vorbis_headers(&mut self, private: &Element) -> Result<()> {
        const START: &[u8] = b"\x03vorbis";
        /// The start, the lengths of the program name and of the list of texts, and the end
        const MIN_LEN: usize = START.len() + 4 + 4 + 1;

        let end = private.end.ok_or(DAMAGED)?;
        let len = end - private.data;
        if len > MAX_CODEC_PRIVATE {
            return Err(DAMAGED);
        }
        let bytes = self.video.bytes(private.data, len)?;
        let (&headers_before_last, mut rest) = bytes.split_first().ok_or(DAMAGED)?;
        if headers_before_last != 2 {
            return Err(DAMAGED);
        }
        let mut lengths = [0; 2];
        for length in &mut lengths {
            loop {
                let (&byte, after) = rest.split_first().ok_or(DAMAGED)?;
                rest = after;
                *length += usize::from(byte);
                if byte != 0xFF {
                    break;
                }
            }
        }
        let second = rest.get(lengths[0]..).and_then(|r| r.get(..lengths[1]));
        let second = second
            .filter(|second| second.starts_with(START) && second.len() >= MIN_LEN)
            .ok_or(DAMAGED)?;
        // One long program name of spaces, and no texts
        let name_len = second.len() - MIN_LEN;
        let mut empty = START.to_vec();
        empty.extend((name_len as u32).to_le_bytes());
        empty.resize(empty.len() + name_len, b' ');
        empty.extend(0_u32.to_le_bytes());
        empty.push(1);
        let position = bytes.len() - rest.len() + lengths[0];
        self.video.write(private.data + position as u64, &empty)
    }

    /// Returns the end of the cluster.
    fn clean_cluster(&mut self, cluster: &Element, limit: u64) -> Result<u64> {
        if self.tracks.is_empty() {
            return Err(DAMAGED);
        }
        let end = cluster.end.unwrap_or(limit);
        let mut at = cluster.data;
        while at < end {
            let element = self.element(at, end)?;
            let is_next = matches!(
                element.id,
                CLUSTER | CUES | TAGS | SEEK_HEAD | INFO | TRACKS | CHAPTERS | ATTACHMENTS
            );
            if is_next && cluster.end.is_none() {
                return Ok(at);
            }
            at = element.end.ok_or(DAMAGED)?;
            match element.id {
                SIMPLE_BLOCK => {
                    if !self.is_block_kept(&element)? {
                        self.remove(&element)?;
                    }
                }
                BLOCK_GROUP => {
                    let mut kept = None;
                    self.for_each(&element, |cleaner, element| {
                        if element.id == BLOCK && kept != Some(false) {
                            kept = Some(cleaner.is_block_kept(element)?);
                        }
                        Ok(())
                    })?;
                    if kept == Some(true) {
                        self.clean_inside(&element, block_group_rule)?;
                    } else {
                        self.remove(&element)?;
                    }
                }
                // Timestamp, position and size of the previous cluster
                0xE7 | 0xA7 | 0xAB if at - element.data <= 8 => {}
                _ => self.remove(&element)?,
            }
        }
        Ok(end)
    }

    /// A block starts with the number of its track.
    fn is_block_kept(&mut self, block: &Element) -> Result<bool> {
        let end = block.end.ok_or(DAMAGED)?;
        let mut buffer = [0; 8];
        let available = (end - block.data).min(8) as usize;
        self.video.read(block.data, &mut buffer[..available])?;
        let (number, _) = variable_number(&buffer[..available])?;
        Ok(number.is_some_and(|number| self.tracks.contains_key(&number)))
    }

    /// Removes entries for elements that were removed.
    fn clean_seek_head(&mut self, seek_head: &Element) -> Result<()> {
        self.for_each(seek_head, |cleaner, seek| {
            if seek.id != SEEK {
                return cleaner.remove(seek);
            }
            let mut target = None;
            cleaner.for_each(seek, |cleaner, element| {
                if element.id == SEEK_ID {
                    target = Some(cleaner.number(element)?);
                }
                Ok(())
            })?;
            let is_kept = target
                .and_then(|id| u32::try_from(id).ok())
                .is_some_and(|id| matches!(id, SEEK_HEAD | INFO | TRACKS | CUES | CLUSTER));
            if is_kept {
                cleaner.clean_inside(seek, seek_rule)
            } else {
                cleaner.remove(seek)
            }
        })
    }

    /// Removes positions of tracks that were removed.
    fn clean_cues(&mut self, cues: &Element) -> Result<()> {
        self.for_each(cues, |cleaner, point| {
            if point.id != CUE_POINT {
                return cleaner.remove(point);
            }
            let mut has_position = false;
            cleaner.for_each(point, |cleaner, element| {
                match element.id {
                    // CueTime
                    0xB3 if element.end.is_some_and(|end| end - element.data <= 8) => Ok(()),
                    CUE_TRACK_POSITIONS => {
                        let mut track = None;
                        cleaner.for_each(element, |cleaner, element| {
                            if element.id == CUE_TRACK {
                                track = Some(cleaner.number(element)?);
                            }
                            Ok(())
                        })?;
                        if track.is_some_and(|track| cleaner.tracks.contains_key(&track)) {
                            has_position = true;
                            cleaner.clean_inside(element, cue_position_rule)
                        } else {
                            cleaner.remove(element)
                        }
                    }
                    _ => cleaner.remove(element),
                }
            })?;
            if has_position {
                Ok(())
            } else {
                cleaner.remove(point)
            }
        })
    }
}

/// The length of an ID or a size, which its first byte tells.
fn length(bytes: &[u8]) -> Result<usize> {
    let first = bytes.first().ok_or(DAMAGED)?;
    let len = first.leading_zeros() as usize + 1;
    (len <= 8).then_some(len).ok_or(DAMAGED)
}

/// Reads a number that tells its own length, and returns that too. `None` means unknown.
fn variable_number(bytes: &[u8]) -> Result<(Option<u64>, usize)> {
    let len = length(bytes)?;
    let bytes = bytes.get(..len).ok_or(DAMAGED)?;
    let number = bytes.iter().fold(0, |n, b| n << 8 | u64::from(*b));
    let mask = (1 << (7 * len)) - 1;
    let value = number & mask;
    Ok(((value != mask).then_some(value), len))
}
