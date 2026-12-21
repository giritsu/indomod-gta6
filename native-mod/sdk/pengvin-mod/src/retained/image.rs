use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

const MAX_TEXTURE_DIM: u32 = 4096;
const MAX_JPEG_SCAN_BYTES: u64 = 4 << 20;

#[derive(Clone, Copy)]
pub enum JpegRead {
    Dimensions,
    FrameHeader,
}

/// Width and height from a PNG, JPEG, BMP, GIF or WebP header.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_dimensions(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        let limit = bytes.len().min(MAX_JPEG_SCAN_BYTES as usize);
        jpeg_dimensions(io::Cursor::new(&bytes[..limit]), JpegRead::Dimensions)?
    } else if bytes.starts_with(b"BM") {
        bmp_dimensions(bytes)?
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        gif_dimensions(bytes)?
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp_dimensions(bytes)?
    } else {
        return None;
    };
    ((1..=MAX_TEXTURE_DIM).contains(&width) && (1..=MAX_TEXTURE_DIM).contains(&height))
        .then_some((width, height))
}

pub fn file_dimensions(path: &Path, jpeg: JpegRead) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 32];
    let mut n = 0;
    while n < header.len() {
        match file.read(&mut header[n..]) {
            Ok(0) => break,
            Ok(read) => n += read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let prefix = &header[..n];
    if !prefix.starts_with(&[0xFF, 0xD8]) {
        return dimensions(prefix);
    }
    let chained = io::Cursor::new(prefix).chain(file.take(MAX_JPEG_SCAN_BYTES));
    let (width, height) = jpeg_dimensions(BufReader::new(chained), jpeg)?;
    ((1..=MAX_TEXTURE_DIM).contains(&width) && (1..=MAX_TEXTURE_DIM).contains(&height))
        .then_some((width, height))
}

fn png_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 24 || u32::from_be_bytes([b[8], b[9], b[10], b[11]]) != 13 || &b[12..16] != b"IHDR"
    {
        return None;
    }
    Some((
        u32::from_be_bytes([b[16], b[17], b[18], b[19]]),
        u32::from_be_bytes([b[20], b[21], b[22], b[23]]),
    ))
}

fn jpeg_dimensions(mut reader: impl Read, jpeg: JpegRead) -> Option<(u32, u32)> {
    let mut soi = [0_u8; 2];
    reader.read_exact(&mut soi).ok()?;
    if soi != [0xFF, 0xD8] {
        return None;
    }
    loop {
        let mut byte = [0_u8; 1];
        reader.read_exact(&mut byte).ok()?;
        if byte[0] != 0xFF {
            return None;
        }
        let marker = loop {
            reader.read_exact(&mut byte).ok()?;
            if byte[0] != 0xFF {
                break byte[0];
            }
        };
        match marker {
            0x00 | 0xD9 | 0xDA => return None,
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let mut len_bytes = [0_u8; 2];
        reader.read_exact(&mut len_bytes).ok()?;
        let payload_len = usize::from(u16::from_be_bytes(len_bytes)).checked_sub(2)?;
        if matches!(marker, 0xC0..=0xC2) {
            if payload_len < 5 {
                return None;
            }
            let mut sof = [0_u8; 5];
            reader.read_exact(&mut sof).ok()?;
            let height = u32::from(u16::from_be_bytes([sof[1], sof[2]]));
            let width = u32::from(u16::from_be_bytes([sof[3], sof[4]]));
            if matches!(jpeg, JpegRead::FrameHeader) {
                let tail = (payload_len - sof.len()) as u64;
                if io::copy(&mut reader.take(tail), &mut io::sink()).ok()? != tail {
                    return None;
                }
            }
            return Some((width, height));
        }
        let want = payload_len as u64;
        if io::copy(&mut (&mut reader).take(want), &mut io::sink()).ok()? != want {
            return None;
        }
    }
}

fn bmp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 22 {
        return None;
    }
    let dib_size = u32::from_le_bytes([b[14], b[15], b[16], b[17]]);
    if dib_size == 12 {
        return Some((
            u32::from(u16::from_le_bytes([b[18], b[19]])),
            u32::from(u16::from_le_bytes([b[20], b[21]])),
        ));
    }
    if b.len() < 26 || (dib_size < 40 && dib_size != 16) {
        return None;
    }
    let raw_w = i32::from_le_bytes([b[18], b[19], b[20], b[21]]);
    let raw_h = i32::from_le_bytes([b[22], b[23], b[24], b[25]]);
    if raw_w <= 0 || raw_h == 0 {
        return None;
    }
    Some((raw_w.unsigned_abs(), raw_h.unsigned_abs()))
}

fn gif_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    (b.len() >= 10).then(|| {
        (
            u32::from(u16::from_le_bytes([b[6], b[7]])),
            u32::from(u16::from_le_bytes([b[8], b[9]])),
        )
    })
}

fn webp_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 20 {
        return None;
    }
    let chunk_len = u32::from_le_bytes([b[16], b[17], b[18], b[19]]);
    match &b[12..16] {
        b"VP8 " => {
            if b.len() < 30 || chunk_len < 10 || (b[20] & 1) != 0 || b[23..26] != [0x9D, 0x01, 0x2A]
            {
                return None;
            }
            let width = u32::from(u16::from_le_bytes([b[26], b[27]]) & 0x3FFF);
            let height = u32::from(u16::from_le_bytes([b[28], b[29]]) & 0x3FFF);
            Some((width, height))
        }
        b"VP8L" => {
            if b.len() < 25 || chunk_len < 5 || b[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([b[21], b[22], b[23], b[24]]);
            if (bits >> 29) != 0 {
                return None;
            }
            Some(((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1))
        }
        b"VP8X" => {
            if b.len() < 30 || chunk_len < 10 {
                return None;
            }
            let width = (u32::from(b[24]) | (u32::from(b[25]) << 8) | (u32::from(b[26]) << 16)) + 1;
            let height =
                (u32::from(b[27]) | (u32::from(b[28]) << 8) | (u32::from(b[29]) << 16)) + 1;
            Some((width, height))
        }
        _ => None,
    }
}
