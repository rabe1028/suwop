//! A narrowly supported DNG layout: IFD0 is one complete display JPEG.
//! Offsets come from the directory, never a scan for JPEG-like bytes in RAW data.
use super::{HttpRequest, HttpResponse, Session, valid_id};
use serde::Serialize;

const HEADER: usize = 4096;
const MAX_BYTES: u32 = 24 << 20;
const ERROR: &str = "Immich のプレビューを取得できません。";

#[derive(Debug, Serialize)]
pub struct PreviewRead {
    request: HttpRequest,
    offset: u32,
    length: u32,
    orientation: u32,
    width: u32,
    height: u32,
}

impl Session {
    pub fn missing_preview_request(
        &self,
        id: &str,
        status: u16,
        metadata: Option<&HttpResponse>,
        header: Option<&[u8]>,
    ) -> Result<PreviewRead, String> {
        valid_id(id)?;
        if status != 404 {
            return Err(ERROR.into());
        }
        let Some(response) = metadata else {
            if header.is_some() {
                return Err(ERROR.into());
            }
            return Ok(PreviewRead {
                request: self.request(&format!("assets/{id}"), "GET", None),
                offset: 0,
                length: 0,
                orientation: 1,
                width: 0,
                height: 0,
            });
        };
        let a = &response.body;
        if response.status != 200
            || a["id"] != id
            || a["ownerId"] != self.user_id
            || a["type"] != "IMAGE"
            || a["isEdited"] != false
            || a["isOffline"] != false
            || a["isTrashed"] != false
            || !matches!(a["visibility"].as_str(), Some("timeline" | "archive"))
            || !a["originalFileName"]
                .as_str()
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".dng"))
        {
            return Err(ERROR.into());
        }
        let (offset, length, orientation, width, height) = match header {
            None => (0, u32::try_from(HEADER).map_err(|_| ERROR)?, 1, 0, 0),
            Some(bytes) => directory(bytes).ok_or(ERROR)?,
        };
        let end = offset.checked_add(length).ok_or(ERROR)?;
        let mut request = self.request(&format!("assets/{id}/original?edited=false"), "GET", None);
        request
            .headers
            .insert("Range".into(), format!("bytes={offset}-{}", end - 1));
        request
            .headers
            .insert("Accept".into(), "application/octet-stream, image/*".into());
        request
            .headers
            .insert("Accept-Encoding".into(), "identity".into());
        Ok(PreviewRead {
            request,
            offset,
            length,
            orientation,
            width,
            height,
        })
    }
}

fn directory(bytes: &[u8]) -> Option<(u32, u32, u32, u32, u32)> {
    if bytes.len() != HEADER {
        return None;
    }
    let (short, long) = match bytes.get(..4)? {
        b"II*\0" => (
            u16::from_le_bytes as fn([u8; 2]) -> u16,
            u32::from_le_bytes as fn([u8; 4]) -> u32,
        ),
        b"MM\0*" => (
            u16::from_be_bytes as fn([u8; 2]) -> u16,
            u32::from_be_bytes as fn([u8; 4]) -> u32,
        ),
        _ => return None,
    };
    let start = usize::try_from(long(bytes[4..8].try_into().ok()?)).ok()?;
    let dir = bytes.get(start..)?;
    let count = usize::from(short(dir.get(..2)?.try_into().ok()?));
    let entries = dir.get(2..2 + count * 12)?;
    let field = |tag: u16| -> Option<u32> {
        let mut matching = entries
            .as_chunks::<12>()
            .0
            .iter()
            .filter(|e| short([e[0], e[1]]) == tag);
        let e = matching.next()?;
        if matching.next().is_some() || long(e[4..8].try_into().ok()?) != 1 {
            return None;
        }
        match short([e[2], e[3]]) {
            3 => Some(u32::from(short([e[8], e[9]]))),
            4 => Some(long(e[8..12].try_into().ok()?)),
            _ => None,
        }
    };
    let (width, height, orientation, offset, length) = (
        field(256)?,
        field(257)?,
        field(274)?,
        field(273)?,
        field(279)?,
    );
    if field(254)? != 1
        || field(259)? != 7
        || field(262)? != 6
        || field(277)? != 3
        || field(278)? < height
        || !(1..=8).contains(&orientation)
        || width == 0
        || height == 0
        || width.checked_mul(height)? > 64_000_000
        || usize::try_from(offset).ok()? < start + 2 + entries.len() + 4
        || !(4..=MAX_BYTES).contains(&length)
    {
        return None;
    }
    offset.checked_add(length)?;
    Some((offset, length, orientation, width, height))
}

#[cfg(test)]
mod tests {
    use super::{HEADER, MAX_BYTES, directory};

    fn header(big_endian: bool, replace: Option<(u16, u32)>) -> Vec<u8> {
        let short = if big_endian {
            u16::to_be_bytes
        } else {
            u16::to_le_bytes
        };
        let long = if big_endian {
            u32::to_be_bytes
        } else {
            u32::to_le_bytes
        };
        let mut bytes = if big_endian {
            b"MM".to_vec()
        } else {
            b"II".to_vec()
        };
        bytes.extend(short(42));
        bytes.extend(long(8));
        let fields = [
            (254, 1),
            (256, 8064),
            (257, 6048),
            (259, 7),
            (262, 6),
            (273, 200_000),
            (274, 6),
            (277, 3),
            (278, 6048),
            (279, 14_000_000),
        ];
        bytes.extend(short(10));
        for (tag, value) in fields {
            let number = replace
                .filter(|(key, _)| *key == tag)
                .map_or(value, |(_, v)| v);
            bytes.extend(short(tag));
            if let Ok(v) = u16::try_from(number) {
                bytes.extend(short(3));
                bytes.extend(long(1));
                bytes.extend(short(v));
                bytes.extend(short(0));
            } else {
                bytes.extend(short(4));
                bytes.extend(long(1));
                bytes.extend(long(number));
            }
        }
        bytes.resize(HEADER, 0);
        bytes
    }

    #[test]
    fn embedded_jpeg_requires_a_single_bounded_display_strip() {
        for big in [false, true] {
            let bytes = header(big, None);
            assert_eq!(
                directory(&bytes),
                Some((200_000, 14_000_000, 6, 8064, 6048))
            );
            for (tag, value) in [
                (254, 0),
                (259, 52546),
                (262, 34892),
                (273, 8),
                (273, u32::MAX),
                (274, 9),
                (277, 1),
                (278, 123),
                (279, 0),
                (279, MAX_BYTES + 1),
                (256, 12000),
                (257, u32::MAX),
            ] {
                assert!(directory(&header(big, Some((tag, value)))).is_none());
            }
            assert!(directory(&bytes[..60]).is_none());
            for range in [0..4, 4..8, 8..10, 14..18] {
                let mut invalid = bytes.clone();
                invalid[range].fill(255);
                assert!(directory(&invalid).is_none());
            }
        }
    }
}
