use flate2::read::ZlibDecoder;
use fv_core::{Error, Result};
use std::collections::BTreeMap;
use std::io::Read;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IccProfileInfo {
    pub description: String,
    pub version: String,
    pub device_class: String,
    pub color_space: String,
    pub profile_connection_space: String,
    pub rendering_intent: String,
    pub copyright: Option<String>,
    pub profile_id: Option<String>,
    pub size_bytes: usize,
}

pub fn extract(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.starts_with(&[0xff, 0xd8]) {
        extract_jpeg(bytes)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        extract_png(bytes)
    } else {
        Ok(None)
    }
}

pub fn inspect(bytes: &[u8]) -> Result<IccProfileInfo> {
    if bytes.len() < 132 {
        return Err(Error::Invalid(
            "ICC profile is shorter than its header and tag count".into(),
        ));
    }
    if &bytes[36..40] != b"acsp" {
        return Err(Error::Invalid(
            "ICC profile is missing the acsp signature".into(),
        ));
    }
    let declared_size = be_u32(bytes, 0)? as usize;
    if declared_size != bytes.len() {
        return Err(Error::Invalid(format!(
            "ICC profile declares {declared_size} bytes but contains {}",
            bytes.len()
        )));
    }
    let tag_count = be_u32(bytes, 128)? as usize;
    let table_size = tag_count
        .checked_mul(12)
        .and_then(|size| size.checked_add(132))
        .ok_or_else(|| Error::Invalid("ICC tag table size overflows".into()))?;
    if table_size > bytes.len() {
        return Err(Error::Invalid("ICC tag table is truncated".into()));
    }
    let major = bytes[8];
    let minor = bytes[9] >> 4;
    let bugfix = bytes[9] & 0x0f;
    let id = &bytes[84..100];
    Ok(IccProfileInfo {
        description: tag_text(bytes, *b"desc")?.unwrap_or_else(|| "(unnamed profile)".into()),
        version: format!("{major}.{minor}.{bugfix}"),
        device_class: fourcc(&bytes[12..16]),
        color_space: fourcc(&bytes[16..20]),
        profile_connection_space: fourcc(&bytes[20..24]),
        rendering_intent: match be_u32(bytes, 64)? {
            0 => "Perceptual",
            1 => "Relative colorimetric",
            2 => "Saturation",
            3 => "Absolute colorimetric",
            _ => "Unknown",
        }
        .into(),
        copyright: tag_text(bytes, *b"cprt")?,
        profile_id: (!id.iter().all(|byte| *byte == 0)).then(|| {
            id.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        }),
        size_bytes: bytes.len(),
    })
}

fn extract_jpeg(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut offset = 2_usize;
    let mut parts = BTreeMap::<u8, Vec<u8>>::new();
    let mut expected = None::<u8>;
    while offset + 4 <= bytes.len() {
        if bytes[offset] != 0xff {
            return Err(Error::Decode("JPEG marker boundary is invalid".into()));
        }
        while offset < bytes.len() && bytes[offset] == 0xff {
            offset += 1;
        }
        if offset >= bytes.len() {
            break;
        }
        let marker = bytes[offset];
        offset += 1;
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if offset + 2 > bytes.len() {
            return Err(Error::Decode("JPEG marker length is truncated".into()));
        }
        let length = u16::from_be_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        if length < 2 {
            return Err(Error::Decode("JPEG marker length is invalid".into()));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| Error::Decode("JPEG marker length overflows".into()))?;
        if end > bytes.len() {
            return Err(Error::Decode("JPEG marker payload is truncated".into()));
        }
        let payload = &bytes[offset + 2..end];
        if marker == 0xe2 && payload.starts_with(b"ICC_PROFILE\0") {
            if payload.len() < 14 {
                return Err(Error::Decode("JPEG ICC chunk header is truncated".into()));
            }
            let sequence = payload[12];
            let count = payload[13];
            if count == 0 || sequence == 0 || sequence > count {
                return Err(Error::Decode("JPEG ICC chunk sequence is invalid".into()));
            }
            if expected.is_some_and(|expected| expected != count) {
                return Err(Error::Decode("JPEG ICC chunk counts disagree".into()));
            }
            expected = Some(count);
            if parts.insert(sequence, payload[14..].to_vec()).is_some() {
                return Err(Error::Decode(
                    "JPEG ICC chunk sequence is duplicated".into(),
                ));
            }
        }
        offset = end;
    }
    let Some(expected) = expected else {
        return Ok(None);
    };
    if parts.len() != usize::from(expected) {
        return Err(Error::Decode(format!(
            "JPEG ICC profile has {} of {expected} chunks",
            parts.len()
        )));
    }
    let mut profile = Vec::new();
    for sequence in 1..=expected {
        let part = parts
            .get(&sequence)
            .ok_or_else(|| Error::Decode(format!("JPEG ICC chunk {sequence} is missing")))?;
        profile.extend_from_slice(part);
    }
    Ok(Some(profile))
}

fn extract_png(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut offset = 8_usize;
    while offset + 12 <= bytes.len() {
        let length = be_u32(bytes, offset)? as usize;
        let end = offset
            .checked_add(12)
            .and_then(|value| value.checked_add(length))
            .ok_or_else(|| Error::Decode("PNG chunk size overflows".into()))?;
        if end > bytes.len() {
            return Err(Error::Decode("PNG chunk is truncated".into()));
        }
        if &bytes[offset + 4..offset + 8] == b"iCCP" {
            let data = &bytes[offset + 8..offset + 8 + length];
            let separator = data
                .iter()
                .position(|byte| *byte == 0)
                .ok_or_else(|| Error::Decode("PNG iCCP profile name is unterminated".into()))?;
            if separator + 2 > data.len() {
                return Err(Error::Decode(
                    "PNG iCCP compression header is truncated".into(),
                ));
            }
            if data[separator + 1] != 0 {
                return Err(Error::Unsupported(
                    "PNG iCCP compression method is unsupported".into(),
                ));
            }
            let mut profile = Vec::new();
            ZlibDecoder::new(&data[separator + 2..])
                .read_to_end(&mut profile)
                .map_err(|error| {
                    Error::Decode(format!("PNG iCCP decompression failed: {error}"))
                })?;
            return Ok(Some(profile));
        }
        offset = end;
    }
    Ok(None)
}

fn tag_text(profile: &[u8], signature: [u8; 4]) -> Result<Option<String>> {
    let tag_count = be_u32(profile, 128)? as usize;
    for index in 0..tag_count {
        let entry = 132 + index * 12;
        if profile[entry..entry + 4] != signature {
            continue;
        }
        let offset = be_u32(profile, entry + 4)? as usize;
        let size = be_u32(profile, entry + 8)? as usize;
        let end = offset
            .checked_add(size)
            .ok_or_else(|| Error::Invalid("ICC tag range overflows".into()))?;
        if end > profile.len() || size < 8 {
            return Err(Error::Invalid("ICC text tag is truncated".into()));
        }
        let tag = &profile[offset..end];
        return match &tag[..4] {
            b"text" => Ok(Some(decode_ascii(&tag[8..]))),
            b"desc" => {
                if tag.len() < 12 {
                    return Err(Error::Invalid("ICC desc tag is truncated".into()));
                }
                let length = be_u32(tag, 8)? as usize;
                if 12 + length > tag.len() {
                    return Err(Error::Invalid("ICC desc text is truncated".into()));
                }
                Ok(Some(decode_ascii(&tag[12..12 + length])))
            }
            b"mluc" => decode_mluc(tag).map(Some),
            _ => Ok(None),
        };
    }
    Ok(None)
}

fn decode_mluc(tag: &[u8]) -> Result<String> {
    if tag.len() < 16 {
        return Err(Error::Invalid("ICC mluc tag is truncated".into()));
    }
    let count = be_u32(tag, 8)? as usize;
    let record_size = be_u32(tag, 12)? as usize;
    if record_size < 12 || 16 + count * record_size > tag.len() {
        return Err(Error::Invalid("ICC mluc records are truncated".into()));
    }
    let mut fallback = None;
    for index in 0..count {
        let record = 16 + index * record_size;
        let language = &tag[record..record + 2];
        let length = be_u32(tag, record + 4)? as usize;
        let offset = be_u32(tag, record + 8)? as usize;
        let end = offset
            .checked_add(length)
            .ok_or_else(|| Error::Invalid("ICC mluc text range overflows".into()))?;
        if end > tag.len() || !length.is_multiple_of(2) {
            return Err(Error::Invalid("ICC mluc UTF-16 text is truncated".into()));
        }
        let value = tag[offset..end]
            .chunks_exact(2)
            .map(|pair| {
                char::from_u32(u32::from(u16::from_be_bytes([pair[0], pair[1]])))
                    .unwrap_or(char::REPLACEMENT_CHARACTER)
            })
            .collect::<String>();
        if language == b"en" {
            return Ok(value);
        }
        fallback.get_or_insert(value);
    }
    fallback.ok_or_else(|| Error::Invalid("ICC mluc tag contains no records".into()))
}

fn decode_ascii(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
}

fn fourcc(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| {
            if byte.is_ascii_graphic() || *byte == b' ' {
                char::from(*byte)
            } else {
                '?'
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn be_u32(bytes: &[u8], offset: usize) -> Result<u32> {
    let value = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Invalid("ICC 32-bit value is truncated".into()))?;
    Ok(u32::from_be_bytes(
        value.try_into().expect("four-byte slice"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Vec<u8> {
        let text = b"Test profile\0";
        let mut profile = vec![0_u8; 132 + 12 + 8 + text.len()];
        let size = profile.len() as u32;
        profile[0..4].copy_from_slice(&size.to_be_bytes());
        profile[8] = 4;
        profile[9] = 0x30;
        profile[12..16].copy_from_slice(b"mntr");
        profile[16..20].copy_from_slice(b"RGB ");
        profile[20..24].copy_from_slice(b"XYZ ");
        profile[36..40].copy_from_slice(b"acsp");
        profile[64..68].copy_from_slice(&1_u32.to_be_bytes());
        profile[128..132].copy_from_slice(&1_u32.to_be_bytes());
        profile[132..136].copy_from_slice(b"desc");
        profile[136..140].copy_from_slice(&144_u32.to_be_bytes());
        profile[140..144].copy_from_slice(&((8 + text.len()) as u32).to_be_bytes());
        profile[144..148].copy_from_slice(b"text");
        profile[152..152 + text.len()].copy_from_slice(text);
        profile
    }

    #[test]
    fn inspects_header_and_description() {
        let info = inspect(&profile()).unwrap();
        assert_eq!(info.description, "Test profile");
        assert_eq!(info.version, "4.3.0");
        assert_eq!(info.device_class, "mntr");
        assert_eq!(info.color_space, "RGB");
        assert_eq!(info.profile_connection_space, "XYZ");
        assert_eq!(info.rendering_intent, "Relative colorimetric");
    }

    #[test]
    fn joins_multipart_jpeg_profiles() {
        let profile = profile();
        let split = profile.len() / 2;
        let mut jpeg = vec![0xff, 0xd8];
        for (index, chunk) in [profile[..split].to_vec(), profile[split..].to_vec()]
            .into_iter()
            .enumerate()
        {
            let mut payload = b"ICC_PROFILE\0".to_vec();
            payload.extend_from_slice(&[(index + 1) as u8, 2]);
            payload.extend_from_slice(&chunk);
            jpeg.extend_from_slice(&[0xff, 0xe2]);
            jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
            jpeg.extend_from_slice(&payload);
        }
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        assert_eq!(extract(&jpeg).unwrap(), Some(profile));
    }

    #[test]
    fn rejects_missing_jpeg_chunk() {
        let profile = profile();
        let mut payload = b"ICC_PROFILE\0".to_vec();
        payload.extend_from_slice(&[1, 2]);
        payload.extend_from_slice(&profile);
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe2];
        jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        jpeg.extend_from_slice(&payload);
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        assert!(extract(&jpeg).is_err());
    }

    #[test]
    fn rejects_bad_profile_signature() {
        let mut profile = profile();
        profile[36..40].copy_from_slice(b"nope");
        assert!(inspect(&profile).is_err());
    }
}
