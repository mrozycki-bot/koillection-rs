//! Removes metadata such as the GPS position from videos, without encoding them again.
//!
//! As for images, only the parts that are known to be needed to play the video are kept. Everything
//! else is overwritten in place, so all positions in the file stay right and a video of any size
//! needs little memory. A video whose structure is not fully understood is refused.
//!
//! The compressed pictures and sounds themselves are not checked.

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::{mp4_metadata, webm_metadata};

pub const DAMAGED: &str = "The video is damaged, so its metadata cannot be removed";
pub const UNSUPPORTED: &str = "Metadata cannot be removed from videos of this format";
pub const NO_VIDEO: &str = "The file is not a valid video, so it may contain metadata";
const NOT_READ: &str = "The video could not be read";

/// More changes than any sensible video needs. They are kept in memory.
const MAX_CHANGES: usize = 1_000_000;

pub type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoKind {
    /// MP4, MOV and other files with the same structure, also if they hold only sound
    Mp4,
    /// WebM and Matroska
    WebM,
    /// A video that can hold metadata, which [`remove_metadata`] cannot remove.
    Unsupported,
}

/// Recognizes a video by the start of its content. Images must be recognized first, as some use the
/// structure of MP4.
pub fn detect(head: &[u8]) -> Option<VideoKind> {
    const MP4_STARTS: [&[u8]; 7] = [
        b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot",
    ];
    if head
        .get(4..8)
        .is_some_and(|kind| MP4_STARTS.contains(&kind))
    {
        Some(VideoKind::Mp4)
    } else if head.starts_with(webm_metadata::SIGNATURE) {
        Some(VideoKind::WebM)
    } else if has_unsupported_signature(head) {
        Some(VideoKind::Unsupported)
    } else {
        None
    }
}

/// AVI, MPEG program and transport streams, WMV, FLV, RealMedia and Ogg with a video.
fn has_unsupported_signature(head: &[u8]) -> bool {
    const SIGNATURES: [&[u8]; 5] = [
        b"\0\0\x01\xBA",
        b"\0\0\x01\xB3",
        b"\x30\x26\xB2\x75\x8E\x66\xCF\x11",
        b"FLV\x01",
        b".RMF",
    ];
    let has_sync_bytes = |first: usize, distance: usize| {
        (0..4).all(|i| head.get(first + i * distance) == Some(&0x47))
    };
    let has = |text: &[u8]| head.windows(text.len()).any(|part| part == text);
    SIGNATURES.iter().any(|start| head.starts_with(start))
        || (head.starts_with(b"RIFF") && head.get(8..11) == Some(b"AVI"))
        || has_sync_bytes(0, 188)
        || has_sync_bytes(4, 192)
        || (head.starts_with(b"OggS")
            && [&b"\x80theora"[..], b"\x01video\0", b"BBCD\0", b"fishead\0"]
                .into_iter()
                .any(has))
}

pub fn has_video_extension(path: &Path) -> bool {
    const EXTENSIONS: [&str; 21] = [
        "mp4", "m4v", "mov", "qt", "webm", "mkv", "avi", "wmv", "asf", "flv", "f4v", "mpg", "mpeg",
        "m2v", "ts", "mts", "m2ts", "vob", "ogv", "3gp", "3g2",
    ];
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    EXTENSIONS
        .iter()
        .any(|video| extension.eq_ignore_ascii_case(video))
}

/// Removes the metadata from the video at `path`, which must be a copy of the upload. If this fails,
/// the copy must not be published.
pub fn remove_metadata(kind: VideoKind, path: &Path) -> Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(not_read)?;
    let mut video = Video::new(&file)?;
    match kind {
        VideoKind::Mp4 => mp4_metadata::clean(&mut video)?,
        VideoKind::WebM => webm_metadata::clean(&mut video)?,
        VideoKind::Unsupported => return Err(UNSUPPORTED),
    }
    let changes = video.changes;
    write_changes(&mut file, &changes).map_err(not_read)
}

fn not_read(error: io::Error) -> &'static str {
    tracing::warn!(%error, "Failed to remove the metadata of a video for the export");
    NOT_READ
}

enum Change {
    Zeros { at: u64, len: u64 },
    Bytes { at: u64, bytes: Box<[u8]> },
}

/// A video that is being read, and the changes to make. Later changes win.
pub struct Video<'a> {
    reader: BufReader<&'a File>,
    position: u64,
    len: u64,
    changes: Vec<Change>,
}

impl<'a> Video<'a> {
    fn new(file: &'a File) -> Result<Self> {
        let len = file.metadata().map_err(not_read)?.len();
        // The position of the file is 0, as it was just opened
        Ok(Self {
            reader: BufReader::new(file),
            position: 0,
            len,
            changes: Vec::new(),
        })
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    /// Reads bytes at a position, which must be in the file.
    pub fn read(&mut self, at: u64, buffer: &mut [u8]) -> Result<()> {
        let len = buffer.len() as u64;
        if at.checked_add(len).is_none_or(|end| end > self.len) {
            return Err(DAMAGED);
        }
        let distance = at as i64 - self.position as i64;
        self.reader
            .seek_relative(distance)
            .and_then(|()| self.reader.read_exact(buffer))
            .map_err(not_read)?;
        self.position = at + len;
        Ok(())
    }

    pub fn array<const N: usize>(&mut self, at: u64) -> Result<[u8; N]> {
        let mut bytes = [0; N];
        self.read(at, &mut bytes)?;
        Ok(bytes)
    }

    pub fn u32(&mut self, at: u64) -> Result<u32> {
        self.array(at).map(u32::from_be_bytes)
    }

    /// Reads a part of the file into memory. The caller must limit `len`.
    pub fn bytes(&mut self, at: u64, len: u64) -> Result<Vec<u8>> {
        // Checked first, so that a wrong length does not reserve memory
        if at.checked_add(len).is_none_or(|end| end > self.len) {
            return Err(DAMAGED);
        }
        let mut bytes = vec![0; usize::try_from(len).map_err(|_| DAMAGED)?];
        self.read(at, &mut bytes)?;
        Ok(bytes)
    }

    /// Overwrites the bytes from `start` up to `end` with zeros.
    pub fn clear(&mut self, start: u64, end: u64) -> Result<()> {
        if start < end {
            let len = end - start;
            self.change(Change::Zeros { at: start, len })?;
        }
        Ok(())
    }

    pub fn write(&mut self, at: u64, bytes: &[u8]) -> Result<()> {
        let bytes = bytes.into();
        self.change(Change::Bytes { at, bytes })
    }

    fn change(&mut self, change: Change) -> Result<()> {
        if self.changes.len() == MAX_CHANGES {
            return Err(DAMAGED);
        }
        self.changes.push(change);
        Ok(())
    }
}

fn write_changes(file: &mut File, changes: &[Change]) -> io::Result<()> {
    let mut writer = BufWriter::new(file);
    for change in changes {
        match change {
            Change::Zeros { at, len } => {
                writer.seek(SeekFrom::Start(*at))?;
                io::copy(&mut io::repeat(0).take(*len), &mut writer)?;
            }
            Change::Bytes { at, bytes } => {
                writer.seek(SeekFrom::Start(*at))?;
                writer.write_all(bytes)?;
            }
        }
    }
    writer.flush()
}

/// Clears all metadata blocks of FLAC sound except those that describe the sound. They can hold
/// texts and pictures.
pub fn clean_flac_blocks(video: &mut Video, start: u64, end: u64) -> Result<()> {
    const PADDING: u8 = 1;
    let mut at = start;
    loop {
        let [kind, len @ ..] = video.array::<4>(at)?;
        let data = at + 4;
        let next = data + u64::from(u32::from_be_bytes([0, len[0], len[1], len[2]]));
        if next > end {
            return Err(DAMAGED);
        }
        let is_last = kind & 0x80 != 0;
        // The properties of the sound and the table for seeking
        if !matches!(kind & 0x7F, 0 | 3) {
            video.write(at, &[kind & 0x80 | PADDING])?;
            video.clear(data, next)?;
        }
        at = next;
        if is_last {
            return video.clear(at, end);
        }
        if at == end {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::image_metadata::test_images::contains;
    use super::super::test_videos::{
        self, element, elements, fragmented_video, media_data, mp4_box, phone_video, read_element,
        webm_video, PLACE, SECRET, SEEK, SEEK_HEAD, SEGMENT, TIME,
    };
    use super::*;
    use std::fs;

    fn cleaned(video: &[u8]) -> Result<Vec<u8>> {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), video).unwrap();
        let kind = detect(video).ok_or(NO_VIDEO)?;
        remove_metadata(kind, file.path())?;
        Ok(fs::read(file.path()).unwrap())
    }

    /// Cleans a video and checks that no metadata is left and that nothing moved.
    fn assert_cleaned(video: &[u8]) -> Vec<u8> {
        assert!(contains(video, SECRET.as_bytes()));
        let clean = cleaned(video).unwrap();
        for text in [SECRET.as_bytes(), PLACE.as_bytes(), TIME] {
            assert!(contains(video, text));
            assert!(!contains(&clean, text), "{}", text.escape_ascii());
        }
        assert_eq!(clean.len(), video.len());
        // The result is a complete video, and always the same
        assert_eq!(cleaned(&clean).unwrap(), clean);
        assert_eq!(cleaned(video).unwrap(), clean);
        clean
    }

    #[test]
    fn mp4_and_mov_keep_only_what_is_needed_to_play_them() {
        for moov_first in [true, false] {
            for brand in [b"mp42", b"qt  "] {
                let (video, samples) = phone_video(moov_first, brand);
                let clean = assert_cleaned(&video);
                assert_eq!(&clean[8..12], brand);
                let media = &media_data(&clean)[0];
                assert_eq!(&media[6..6 + samples.len()], samples);
                assert!(media[..6].iter().all(|byte| *byte == 0));
                assert!(media[6 + samples.len()..].iter().all(|byte| *byte == 0));
            }
        }
    }

    #[test]
    fn names_of_manufacturers_are_replaced() {
        let clean = assert_cleaned(&phone_video(true, b"XAVC").0);
        assert!(!contains(&clean, b"XAVC"));
        assert_eq!(&clean[8..24], b"isom\0\0\0\0isomisom");
    }

    #[test]
    fn fragments_are_cleaned_too() {
        let clean = assert_cleaned(&fragmented_video());
        let media = media_data(test_videos::FRAGMENTS_MP4);
        assert_eq!(media_data(&clean), media);
        assert!(media.len() > 2);
    }

    #[test]
    fn webm_keeps_only_what_is_needed_to_play_it() {
        for open in [false, true] {
            let (video, frames) = webm_video(open);
            let clean = assert_cleaned(&video);
            for frame in frames {
                assert!(contains(&clean, &frame));
            }

            // The list of positions has only elements that are still there
            let (_, _, segment) = read_element(&clean);
            let (id, segment, _) = read_element(segment);
            assert_eq!(id, SEGMENT);
            let (id, seek_head, _) = read_element(segment);
            assert_eq!(id, SEEK_HEAD);
            let mut found = 0;
            for (_, seek) in elements(seek_head).iter().filter(|(id, _)| *id == SEEK) {
                let entry = elements(seek);
                let position = u64::from_be_bytes(entry[1].1.try_into().unwrap());
                assert!(segment[position as usize..].starts_with(entry[0].1));
                found += 1;
            }
            // Information, tracks, cluster and index
            assert_eq!(found, 4);
        }
    }

    #[test]
    fn texts_of_vorbis_and_flac_are_cleared() {
        let track = |codec: &[u8], private: &[u8]| {
            let track = [
                element(&[0xD7], &[1]),
                element(&[0x83], &[2]),
                element(&[0x86], codec),
                element(&[0x63, 0xA2], private),
            ];
            let tracks = element(
                &[0x16, 0x54, 0xAE, 0x6B],
                &element(&[0xAE], &track.concat()),
            );
            let header = element(&[0x1A, 0x45, 0xDF, 0xA3], &element(&[0x42, 0x82], b"webm"));
            [header, element(SEGMENT, &tracks)].concat()
        };
        let comments = b"\x03vorbis\x06\0\0\0SECRET\x01\0\0\0\x06\0\0\0SECRET\x01";
        let headers = [&b"\x02\x07"[..], &[comments.len() as u8], b"\x01vorbis"].concat();
        let headers = |comments: &[u8]| [&headers, comments, b"\x05vorbis setup"].concat();
        let clean = cleaned(&track(b"A_VORBIS", &headers(comments))).unwrap();
        let empty = [b"\x03vorbis\x10\0\0\0", &[b' '; 16][..], b"\0\0\0\0\x01"].concat();
        assert_eq!(clean, track(b"A_VORBIS", &headers(&empty)));
        for wrong in [
            &b""[..],
            b"\x02",
            b"\x02\xFF\xFF",
            b"\x02\x01\x20\x01\x03vorbis",
        ] {
            assert_eq!(cleaned(&track(b"A_VORBIS", wrong)), Err(DAMAGED));
        }

        let flac = |kind: u8, text: &[u8]| {
            [
                &b"fLaC\0\0\0\x04INFO"[..],
                &[kind, 0, 0, 6],
                text,
                b"\x81\0\0\x01\0",
            ]
            .concat()
        };
        let clean = cleaned(&track(b"A_FLAC", &flac(4, b"SECRET"))).unwrap();
        assert_eq!(clean, track(b"A_FLAC", &flac(1, &[0; 6])));
        for len in 0..10 {
            let cut = &flac(4, b"SECRET")[..len];
            assert_eq!(cleaned(&track(b"A_FLAC", cut)), Err(DAMAGED), "{len}");
        }
    }

    #[test]
    fn videos_that_are_not_understood_are_refused() {
        let replaced = |video: &[u8], from: &[u8], to: &[u8]| {
            let mut video = video.to_vec();
            let positions: Vec<usize> = (0..=video.len() - from.len())
                .filter(|at| video[*at..].starts_with(from))
                .collect();
            assert!(!positions.is_empty());
            for at in positions {
                video[at..at + to.len()].copy_from_slice(to);
            }
            cleaned(&video)
        };
        let mp4 = test_videos::CLIP_MP4;
        let webm = test_videos::CLIP_WEBM;
        assert_eq!(replaced(mp4, b"avc1\0\0\0\0", b"encv"), Err(UNSUPPORTED));
        assert_eq!(replaced(webm, b"V_VP9", b"V_XXX"), Err(UNSUPPORTED));
        // The media data in another file
        let external = replaced(mp4, b"url \0\0\0\x01", b"url \0\0\0\0");
        assert!(external.unwrap_err().contains("other files"));
        // A box that is larger than the rest
        assert_eq!(replaced(mp4, b"\x03\x08trak", b"\xFF\xFF"), Err(DAMAGED));
        // Samples outside of the media data
        let at = mp4.windows(4).position(|kind| kind == b"stco").unwrap();
        for offset in [0, 8, mp4.len() as u32 - 10, u32::MAX] {
            let mut video = mp4.to_vec();
            video[at + 12..at + 16].copy_from_slice(&offset.to_be_bytes());
            assert_eq!(cleaned(&video), Err(DAMAGED), "{offset}");
        }
        // Data after the end
        assert_eq!(cleaned(&[mp4, b"SECRET SECRET"].concat()), Err(DAMAGED));
        assert_eq!(cleaned(&[webm, b"SECRET"].concat()), Err(DAMAGED));
        // No video at all
        assert_eq!(cleaned(&mp4_box(b"ftyp", b"isom\0\0\0\0")), Err(DAMAGED));
        assert_eq!(cleaned(SIGNATURE_ONLY), Err(DAMAGED));
    }

    const SIGNATURE_ONLY: &[u8] = b"\x1A\x45\xDF\xA3\x80";

    #[test]
    fn damaged_videos_never_cause_a_panic() {
        for video in [
            phone_video(true, b"qt  ").0,
            fragmented_video(),
            webm_video(false).0,
            webm_video(true).0,
        ] {
            for len in (0..video.len()).step_by(97) {
                let _ = cleaned(&video[..len]);
            }
            for at in (0..video.len()).step_by(53) {
                for value in [0, 0xFF, video[at] ^ 0x01] {
                    let mut damaged = video.clone();
                    damaged[at] = value;
                    let _ = cleaned(&damaged);
                }
            }
        }
    }

    #[test]
    fn huge_videos_need_little_memory() {
        // The media data is mostly a hole, which takes no space on the disk
        const HOLE: u64 = 6 * 1024 * 1024 * 1024;
        let mp4 = test_videos::CLIP_MP4;
        let file = tempfile::NamedTempFile::new().unwrap();
        let free = [&b"\0\0\0\x01mdat"[..], &(HOLE + 16).to_be_bytes()].concat();
        let mut video = OpenOptions::new().write(true).open(file.path()).unwrap();
        video.write_all(mp4).unwrap();
        video.write_all(&free).unwrap();
        video
            .set_len((mp4.len() + free.len()) as u64 + HOLE)
            .unwrap();
        let mut reader = Video::new(&video).unwrap();
        assert_eq!(reader.bytes(HOLE * 2, 1), Err(DAMAGED));
        assert_eq!(reader.bytes(1, u64::MAX), Err(DAMAGED));
        let opened = File::open(file.path()).unwrap();
        let mut reader = Video::new(&opened).unwrap();
        mp4_metadata::clean(&mut reader).unwrap();
        assert!(reader.changes.len() < 100);
    }

    #[test]
    fn recognizes_formats() {
        for (head, kind) in [
            (&b"\0\0\0\x14ftypqt  "[..], Some(VideoKind::Mp4)),
            (b"\0\0\0\x08wide", Some(VideoKind::Mp4)),
            (b"\x1A\x45\xDF\xA3", Some(VideoKind::WebM)),
            (b"RIFF\0\0\0\0AVI LIST", Some(VideoKind::Unsupported)),
            (b"OggS..\x80theora", Some(VideoKind::Unsupported)),
            (b"OggS..\x01vorbis", None),
            (b"RIFF\0\0\0\0WAVEfmt ", None),
            (b"%PDF-1.7", None),
            (b"", None),
        ] {
            assert_eq!(detect(head), kind, "{}", head.escape_ascii());
        }
        for (first, distance) in [(0, 188), (4, 192)] {
            let mut stream = vec![0; 1000];
            for i in 0..4 {
                stream[first + i * distance] = 0x47;
            }
            assert_eq!(detect(&stream), Some(VideoKind::Unsupported));
        }
        assert!(has_video_extension(Path::new("a.MOV")));
        assert!(!has_video_extension(Path::new("a.mp3")));
    }
}
