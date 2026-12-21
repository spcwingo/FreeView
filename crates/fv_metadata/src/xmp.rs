use flate2::read::ZlibDecoder;
use fv_core::{Error, Result};
use std::io::Read;

const JPEG_XMP_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

pub fn extract(bytes: &[u8]) -> Result<Option<String>> {
    if bytes.starts_with(&[0xff, 0xd8]) {
        extract_jpeg(bytes)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        extract_png(bytes)
    } else {
        Ok(None)
    }
}

fn extract_jpeg(bytes: &[u8]) -> Result<Option<String>> {
    let mut offset = 2_usize;
    while offset + 4 <= bytes.len() {
        if bytes[offset] != 0xff {
            return Err(Error::Decode("JPEG marker boundary is invalid".into()));
        }
        let marker = bytes[offset + 1];
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            offset += 2;
            continue;
        }
        let length = u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
        if length < 2 || offset + 2 + length > bytes.len() {
            return Err(Error::Decode("JPEG marker payload is truncated".into()));
        }
        let payload = &bytes[offset + 4..offset + 2 + length];
        if marker == 0xe1 && payload.starts_with(JPEG_XMP_HEADER) {
            return Ok(Some(
                String::from_utf8_lossy(&payload[JPEG_XMP_HEADER.len()..])
                    .trim()
                    .to_owned(),
            ));
        }
        offset += 2 + length;
    }
    Ok(None)
}

fn extract_png(bytes: &[u8]) -> Result<Option<String>> {
    let mut offset = 8_usize;
    while offset + 12 <= bytes.len() {
        let length = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .expect("four-byte PNG chunk length"),
        ) as usize;
        let end = offset
            .checked_add(12)
            .and_then(|value| value.checked_add(length))
            .ok_or_else(|| Error::Decode("PNG chunk size overflows".into()))?;
        if end > bytes.len() {
            return Err(Error::Decode("PNG chunk is truncated".into()));
        }
        if &bytes[offset + 4..offset + 8] == b"iTXt" {
            let data = &bytes[offset + 8..offset + 8 + length];
            if let Some(packet) = parse_itxt(data)? {
                return Ok(Some(packet));
            }
        }
        offset = end;
    }
    Ok(None)
}

fn parse_itxt(data: &[u8]) -> Result<Option<String>> {
    let Some(keyword_end) = data.iter().position(|byte| *byte == 0) else {
        return Ok(None);
    };
    if &data[..keyword_end] != b"XML:com.adobe.xmp" {
        return Ok(None);
    }
    if keyword_end + 3 > data.len() {
        return Err(Error::Decode("PNG XMP flags are truncated".into()));
    }
    let compressed = data[keyword_end + 1] == 1;
    let remainder = &data[keyword_end + 3..];
    let Some(language_end) = remainder.iter().position(|byte| *byte == 0) else {
        return Err(Error::Decode("PNG XMP language is unterminated".into()));
    };
    let remainder = &remainder[language_end + 1..];
    let Some(translated_end) = remainder.iter().position(|byte| *byte == 0) else {
        return Err(Error::Decode(
            "PNG XMP translated keyword is unterminated".into(),
        ));
    };
    let text = &remainder[translated_end + 1..];
    if compressed {
        let mut decoded = Vec::new();
        ZlibDecoder::new(text)
            .read_to_end(&mut decoded)
            .map_err(|error| Error::Decode(format!("PNG XMP decompression failed: {error}")))?;
        Ok(Some(String::from_utf8_lossy(&decoded).trim().to_owned()))
    } else {
        Ok(Some(String::from_utf8_lossy(text).trim().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_jpeg_xmp_packet() {
        let packet = b"<x:xmpmeta>test</x:xmpmeta>";
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
        let length = JPEG_XMP_HEADER.len() + packet.len() + 2;
        jpeg.extend_from_slice(&(length as u16).to_be_bytes());
        jpeg.extend_from_slice(JPEG_XMP_HEADER);
        jpeg.extend_from_slice(packet);
        jpeg.extend_from_slice(&[0xff, 0xd9]);
        assert_eq!(
            extract(&jpeg).unwrap(),
            Some("<x:xmpmeta>test</x:xmpmeta>".into())
        );
    }
}
