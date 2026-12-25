//! Small videos with metadata in many places, for the tests of the export.
//!
//! The files in `test_videos` were made with ffmpeg from its test picture and a tone:
//! `ffmpeg -f lavfi -i testsrc=size=64x64:rate=10:duration=1 -f lavfi -i sine=duration=1`, as MP4
//! with H.264 and AAC, the same with `-movflags frag_keyframe+empty_moov -g 3`, and as WebM with VP9
//! and Opus. The metadata is added here.

pub const CLIP_MP4: &[u8] = include_bytes!("test_videos/clip.mp4");
pub const FRAGMENTS_MP4: &[u8] = include_bytes!("test_videos/fragments.mp4");
pub const CLIP_WEBM: &[u8] = include_bytes!("test_videos/clip.webm");

/// Is in all metadata of the test videos, except for times.
pub const SECRET: &str = "SECRET";
/// All times consist of this, read as numbers.
pub const TIME: &[u8] = b"TIME";
/// An invented place, as phones write it.
pub const PLACE: &str = "+12.3456-098.7654/";

/// The boxes of an MP4 file.
#[derive(Clone)]
enum Node {
    Data([u8; 4], Vec<u8>),
    Parent([u8; 4], Vec<Node>),
}

impl Node {
    fn read_all(mut bytes: &[u8]) -> Vec<Self> {
        let mut nodes = Vec::new();
        while !bytes.is_empty() {
            let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = bytes[4..8].try_into().unwrap();
            let data = &bytes[8..size];
            nodes.push(match &kind {
                b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"moof" | b"traf" | b"mvex" => {
                    Self::Parent(kind, Self::read_all(data))
                }
                _ => Self::Data(kind, data.to_vec()),
            });
            bytes = &bytes[size..];
        }
        nodes
    }

    fn kind(&self) -> &[u8; 4] {
        match self {
            Self::Data(kind, _) | Self::Parent(kind, _) => kind,
        }
    }

    fn write(&self) -> Vec<u8> {
        match self {
            Self::Data(kind, data) => mp4_box(kind, data),
            Self::Parent(kind, nodes) => mp4_box(kind, &write_all(nodes)),
        }
    }

    /// Calls `change` for this box and all boxes inside.
    fn visit(&mut self, change: &mut impl FnMut(&mut Node)) {
        change(self);
        if let Self::Parent(_, nodes) = self {
            for node in nodes {
                node.visit(change);
            }
        }
    }
}

fn write_all(nodes: &[Node]) -> Vec<u8> {
    nodes.iter().flat_map(Node::write).collect()
}

pub fn mp4_box(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let size = data.len() as u32 + 8;
    [&size.to_be_bytes()[..], kind, data].concat()
}

/// A track with the place for each second, as phones and action cameras record it.
fn place_track(samples_at: usize, samples_len: usize) -> Node {
    let numbers = |numbers: &[u32]| -> Vec<u8> {
        numbers
            .iter()
            .flat_map(|number| number.to_be_bytes())
            .collect()
    };
    let time = u32::from_be_bytes(TIME.try_into().unwrap());
    let data = |kind: &[u8; 4], data: &[u8]| Node::Data(*kind, data.to_vec());
    let tables = vec![
        data(
            b"stsd",
            &[
                numbers(&[0, 1]),
                mp4_box(b"mebx", b"\0\0\0\0\0\0\0\x01SECRET"),
            ]
            .concat(),
        ),
        data(b"stts", &numbers(&[0, 1, 1, 1000])),
        data(b"stsc", &numbers(&[0, 1, 1, 1, 1])),
        data(b"stsz", &numbers(&[0, samples_len as u32, 1])),
        data(b"stco", &numbers(&[0, 1, samples_at as u32])),
    ];
    let header = [numbers(&[0, time, time, 9, 0, 1000]), vec![0; 60]].concat();
    Node::Parent(
        *b"trak",
        vec![
            data(b"tkhd", &header),
            Node::Parent(
                *b"mdia",
                vec![
                    data(b"mdhd", &numbers(&[0, time, time, 1000, 1000, 0])),
                    data(b"hdlr", b"\0\0\0\0mhlrmetaappl\0\0\0\0\0\0\0\0\x06SECRET"),
                    Node::Parent(*b"minf", vec![Node::Parent(*b"stbl", tables)]),
                ],
            ),
        ],
    )
}

/// The metadata of a movie or a track: user data and lists of keys and values.
fn metadata_boxes() -> Vec<Node> {
    let place = [&[0, PLACE.len() as u8, 0x15, 0xC7][..], PLACE.as_bytes()].concat();
    let user_data = [
        mp4_box(b"\xA9xyz", &place),
        mp4_box(b"\xA9mod", b"\0\x06\0\0SECRET"),
        vec![0; 4],
    ]
    .concat();
    let keys = [
        &b"\0\0\0\0"[..],
        &mp4_box(b"keys", b"\0\0\0\0\0\0\0\x01\0\0\0\x0EmdtaSECRET"),
        &mp4_box(b"ilst", PLACE.as_bytes()),
    ]
    .concat();
    vec![
        Node::Data(*b"udta", user_data),
        Node::Data(*b"meta", keys),
        Node::Data(*b"uuid", [&[7; 16][..], b"<x>SECRET</x>"].concat()),
        Node::Data(*b"free", b"SECRET".to_vec()),
        Node::Data(*b"what", b"SECRET".to_vec()),
    ]
}

/// The boxes of `video` with metadata. The positions of its samples move by `distance`.
fn with_metadata(video: &[u8], distance: i64) -> Vec<Node> {
    let mut nodes = Node::read_all(video);
    for node in &mut nodes {
        node.visit(&mut |node| match node {
            Node::Data(kind, data) => match &*kind {
                b"mvhd" | b"tkhd" | b"mdhd" => data[4..12].copy_from_slice(&TIME.repeat(2)),
                b"hdlr" => {
                    data.truncate(24);
                    data[12..16].copy_from_slice(TIME);
                    data.extend(b"\x06SECRET");
                }
                // The manufacturer and the name of the encoder in the format of the video
                b"stsd" if &data[12..16] == b"avc1" => {
                    data[28..32].copy_from_slice(TIME);
                    data[58..65].copy_from_slice(b"\x06SECRET");
                }
                b"stsd" => data[28..32].copy_from_slice(TIME),
                b"dref" => {
                    data.truncate(8);
                    data.extend(mp4_box(b"alis", b"\0\0\0\x01/home/SECRET"));
                }
                // After the end of the table
                b"stts" => data.extend(b"SECRET"),
                b"stco" => {
                    for offset in data[8..].as_chunks_mut::<4>().0 {
                        let moved = i64::from(u32::from_be_bytes(*offset)) + distance;
                        *offset = u32::try_from(moved).unwrap().to_be_bytes();
                    }
                }
                _ => {}
            },
            Node::Parent(kind, nodes) => {
                if matches!(
                    &*kind,
                    b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"traf"
                ) {
                    nodes.extend(metadata_boxes());
                }
            }
        });
    }
    nodes
}

/// A video as a phone records it, with metadata wherever it can be, also as a track of its own and
/// in unused parts of the media data. Returns it with the part that is needed to play it.
pub fn phone_video(moov_first: bool, brand: &[u8; 4]) -> (Vec<u8>, Vec<u8>) {
    const TRACK_SAMPLES: &[u8] = b"SECRET+12.3456-098.7654/";

    let nodes = Node::read_all(CLIP_MP4);
    let mut old_start = 0;
    let mut samples = Vec::new();
    for node in &nodes {
        if let Node::Data(kind, data) = node {
            if kind == b"mdat" {
                samples = data.clone();
                break;
            }
        }
        old_start += node.write().len();
    }
    old_start += 8;
    let movie = |start: usize| {
        let distance = start as i64 - old_start as i64;
        let mut movie = with_metadata(CLIP_MP4, distance)
            .into_iter()
            .find(|node| node.kind() == b"moov")
            .unwrap();
        if let Node::Parent(_, nodes) = &mut movie {
            nodes.push(place_track(start + samples.len(), TRACK_SAMPLES.len()));
        }
        movie.write()
    };
    let start = [
        mp4_box(b"ftyp", &[brand, &b"\0\0\x02\0isom"[..], brand].concat()),
        mp4_box(b"wide", b""),
        mp4_box(b"uuid", &[&[7; 16][..], b"<x>SECRET</x>"].concat()),
        mp4_box(b"free", b"SECRET"),
    ]
    .concat();
    let media = mp4_box(
        b"mdat",
        &[&b"SECRET"[..], &samples, TRACK_SAMPLES, b"SECRET"].concat(),
    );
    let mut samples_at = start.len() + 8 + 6;
    let video = if moov_first {
        samples_at += movie(old_start).len();
        [start, movie(samples_at), media].concat()
    } else {
        [start, media, movie(samples_at)].concat()
    };
    (video, samples)
}

/// A video in fragments, with metadata in and between them.
pub fn fragmented_video() -> Vec<u8> {
    let between = Node::Data(*b"prft", b"SECRET".to_vec());
    let mut nodes = Vec::new();
    let original = Node::read_all(FRAGMENTS_MP4);
    for (mut node, original) in with_metadata(FRAGMENTS_MP4, 0).into_iter().zip(original) {
        if node.kind() == b"moof" {
            // Without the position in the file, positions count from the start of the fragment
            node.visit(&mut |node| match node {
                Node::Data(kind, data) if kind == b"tfhd" => {
                    data[1] = 0x02;
                    data[3] &= !1;
                    data.drain(8..16);
                }
                _ => {}
            });
            let added = node.write().len() + between.write().len() - original.write().len();
            node.visit(&mut |node| match node {
                Node::Data(kind, data) if kind == b"trun" => {
                    let offset = u32::from_be_bytes(data[8..12].try_into().unwrap());
                    data[8..12].copy_from_slice(&(offset + added as u32).to_be_bytes());
                }
                _ => {}
            });
        }
        nodes.push(node);
        nodes.push(between.clone());
    }
    write_all(&nodes)
}

/// The content of the media data of an MP4 file.
pub fn media_data(video: &[u8]) -> Vec<Vec<u8>> {
    Node::read_all(video)
        .into_iter()
        .filter_map(|node| match node {
            Node::Data(kind, data) if &kind == b"mdat" => Some(data),
            _ => None,
        })
        .collect()
}

/// The fixed-size form of an element, with eight bytes for its size.
pub fn element(id: &[u8], data: &[u8]) -> Vec<u8> {
    let size = (data.len() as u64 | 1 << 56).to_be_bytes();
    [id, &size, data].concat()
}

/// Reads the ID, the size and the content of an element. Returns the rest too.
pub fn read_element(bytes: &[u8]) -> (&[u8], &[u8], &[u8]) {
    let id_len = bytes[0].leading_zeros() as usize + 1;
    let (id, rest) = bytes.split_at(id_len);
    let size_len = rest[0].leading_zeros() as usize + 1;
    let (size, rest) = rest.split_at(size_len);
    let size = size.iter().fold(0, |n, b| n << 8 | usize::from(*b)) & ((1 << (7 * size_len)) - 1);
    let (data, rest) = rest.split_at(size.min(rest.len()));
    (id, data, rest)
}

/// The elements in `bytes` with their IDs.
pub fn elements(mut bytes: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut elements = Vec::new();
    while !bytes.is_empty() {
        let (id, data, rest) = read_element(bytes);
        elements.push((id, data));
        bytes = rest;
    }
    elements
}

pub const SEEK_HEAD: &[u8] = &[0x11, 0x4D, 0x9B, 0x74];
pub const SEEK: &[u8] = &[0x4D, 0xBB];
const INFO: &[u8] = &[0x15, 0x49, 0xA9, 0x66];
const TRACKS: &[u8] = &[0x16, 0x54, 0xAE, 0x6B];
const TRACK: &[u8] = &[0xAE];
const CLUSTER: &[u8] = &[0x1F, 0x43, 0xB6, 0x75];
const CUES: &[u8] = &[0x1C, 0x53, 0xBB, 0x6B];
const TAGS: &[u8] = &[0x12, 0x54, 0xC3, 0x67];
const VOID: &[u8] = &[0xEC];
pub const SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];

/// A WebM video with metadata wherever it can be, also as a track of its own. `open` leaves out the
/// sizes that are only known at the end of a recording. Returns it with its frames.
pub fn webm_video(open: bool) -> (Vec<u8>, Vec<Vec<u8>>) {
    let what = element(&[0x4F, 0xFF], b"SECRET");
    let place_block = |id: &[u8]| element(id, b"\x83\0\0\x80SECRET");
    let mut frames = Vec::new();
    // In this order: the information, the tracks, metadata, the clusters, the index
    let mut parts: Vec<(&[u8], Vec<u8>)> = Vec::new();
    let (_, _, segment) = read_element(CLIP_WEBM);
    let (_, segment, _) = read_element(segment);
    for (id, data) in elements(segment) {
        let mut out = Vec::new();
        match id {
            INFO => {
                for (id, data) in elements(data) {
                    // The programs are replaced below
                    if !matches!(id, [0x4D, 0x80] | [0x57, 0x41]) {
                        out.extend(element(id, data));
                    }
                }
                out.extend(element(&[0x4D, 0x80], b"SECRET muxer"));
                out.extend(element(&[0x57, 0x41], b"SECRET writer"));
                out.extend(element(&[0x44, 0x61], &TIME.repeat(2)));
                out.extend(element(&[0x7B, 0xA9], b"SECRET title"));
                out.extend(element(&[0x73, 0xA4], b"SECRET unique ID"));
                out.extend(&what);
            }
            TRACKS => {
                for (id, data) in elements(data).into_iter().filter(|(id, _)| *id == TRACK) {
                    let name = element(&[0x53, 0x6E], b"SECRET name");
                    out.extend(element(id, &[data, &name, &what].concat()));
                }
                let place_track = [
                    element(&[0xD7], &[3]),
                    element(&[0x73, 0xC5], &[3]),
                    element(&[0x83], &[33]),
                    element(&[0x86], b"D_WEBVTT/METADATA"),
                    element(&[0x63, 0xA2], b"SECRET"),
                ];
                out.extend(element(TRACK, &place_track.concat()));
            }
            CLUSTER => {
                for (i, (id, data)) in elements(data).into_iter().enumerate() {
                    if id != [0xA3] {
                        out.extend(element(id, data));
                        continue;
                    }
                    frames.push(data[4..].to_vec());
                    if i % 5 == 1 {
                        // The other form of a block, with additions
                        let addition = element(&[0xA6], &element(&[0xA5], b"SECRET"));
                        let group = [
                            element(&[0xA1], data),
                            // Refers to an earlier frame
                            element(&[0xFB], &[0x9C]),
                            element(&[0x75, 0xA1], &addition),
                            what.clone(),
                        ];
                        out.extend(element(&[0xA0], &group.concat()));
                        out.extend(element(&[0xA0], &place_block(&[0xA1])));
                    } else {
                        out.extend(element(id, data));
                        out.extend(place_block(&[0xA3]));
                    }
                }
                out.extend(element(VOID, b"SECRET"));
            }
            _ => continue,
        }
        parts.push((id, out));
        if id == TRACKS {
            let tag = element(&[0x73, 0x73], PLACE.as_bytes());
            parts.push((TAGS, [tag, b"\xEC\x86SECRET".to_vec()].concat()));
            parts.push((&[0x19, 0x41, 0xA4, 0x69], b"\xEC\x86SECRET".to_vec()));
            parts.push((&[0x10, 0x43, 0xA7, 0x70], b"\xEC\x86SECRET".to_vec()));
            parts.push((VOID, b"SECRET".repeat(100)));
            parts.push((&[0xBF], b"SECR".to_vec()));
        }
    }
    let cluster = parts.iter().position(|(id, _)| *id == CLUSTER).unwrap();
    let index = |positions: &[u64]| {
        let position = |track: u8| {
            let cluster = element(&[0xF1], &positions[cluster].to_be_bytes());
            element(&[0xB7], &[element(&[0xF7], &[track]), cluster].concat())
        };
        [
            element(
                &[0xBB],
                &[element(&[0xB3], &[0]), position(1), position(3)].concat(),
            ),
            element(&[0xBB], &[element(&[0xB3], &[1]), position(3)].concat()),
        ]
        .concat()
    };
    let no_positions = vec![0; parts.len() + 1];
    parts.push((CUES, index(&no_positions)));

    let seek_head = |positions: &[u64], parts: &[(&[u8], Vec<u8>)]| {
        let entries: Vec<u8> = parts
            .iter()
            .zip(positions)
            .filter(|((id, _), _)| id.len() == 4)
            .flat_map(|((id, _), position)| {
                let id = element(&[0x53, 0xAB], id);
                let position = element(&[0x53, 0xAC], &position.to_be_bytes());
                element(SEEK, &[id, position].concat())
            })
            .collect();
        element(SEEK_HEAD, &entries)
    };
    let mut position = seek_head(&no_positions, &parts).len() as u64;
    let positions: Vec<u64> = parts
        .iter()
        .map(|(id, data)| {
            let start = position;
            position += element(id, data).len() as u64;
            start
        })
        .collect();
    parts.last_mut().unwrap().1 = index(&positions);
    let mut segment = seek_head(&positions, &parts);
    for (id, data) in &parts {
        let start = segment.len();
        segment.extend(element(id, data));
        if open && *id == CLUSTER {
            segment[start + 4..start + 12].copy_from_slice(b"\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
        }
    }
    let (header_id, header, _) = read_element(CLIP_WEBM);
    let mut video = element(header_id, &[header, &what].concat());
    let start = video.len();
    video.extend(element(SEGMENT, &segment));
    if open {
        video[start + 4..start + 12].copy_from_slice(b"\x01\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
    } else {
        video.extend(element(VOID, b"SECRET"));
    }
    (video, frames)
}
