use fv_core::{Error, Result};
use std::path::Path;

pub fn transfer_from_snapshot(source: &[u8], destination: &Path, strip_icc: bool) -> Result<()> {
    transfer_from_snapshot_with_orientation(source, destination, strip_icc, true)
}

pub fn transfer_from_snapshot_with_orientation(
    source: &[u8],
    destination: &Path,
    strip_icc: bool,
    normalize_orientation: bool,
) -> Result<()> {
    let destination_bytes = std::fs::read(destination).map_err(|source| Error::Io {
        path: destination.to_path_buf(),
        source,
    })?;
    if source.starts_with(&[0xff, 0xd8]) && destination_bytes.starts_with(&[0xff, 0xd8]) {
        let updated = transfer_jpeg(source, &destination_bytes, strip_icc, normalize_orientation)?;
        return crate::iptc::atomic_write(destination, &updated);
    }
    if source.starts_with(b"\x89PNG\r\n\x1a\n")
        && destination_bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        let updated = transfer_png(source, &destination_bytes, strip_icc)?;
        return crate::iptc::atomic_write(destination, &updated);
    }
    if source.starts_with(&[0xff, 0xd8]) && destination_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut chunks = Vec::new();
        for (start, end, marker) in jpeg_segments(source)? {
            let payload = &source[start + 4..end];
            match marker {
                0xe1 if payload.starts_with(b"Exif\0\0") => {
                    chunks.push((*b"eXIf", payload[6..].to_vec()));
                }
                0xe1 if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0") => {
                    let text = String::from_utf8_lossy(&payload[29..]);
                    chunks.push((*b"iTXt", png_itxt("XML:com.adobe.xmp", &text)));
                }
                0xe2 if !strip_icc && payload.starts_with(b"ICC_PROFILE\0") => {
                    let profile = crate::icc::extract(source)?.unwrap_or_default();
                    let mut data = b"ICC\0\0".to_vec();
                    let compressed = {
                        use std::io::Write;
                        let mut encoder = flate2::write::ZlibEncoder::new(
                            Vec::new(),
                            flate2::Compression::default(),
                        );
                        encoder
                            .write_all(&profile)
                            .map_err(|error| Error::Encode(error.to_string()))?;
                        encoder
                            .finish()
                            .map_err(|error| Error::Encode(error.to_string()))?
                    };
                    data.extend_from_slice(&compressed);
                    chunks.push((*b"iCCP", data));
                }
                _ => {}
            }
        }
        let updated = insert_png_chunks(&destination_bytes, &chunks)?;
        return crate::iptc::atomic_write(destination, &updated);
    }
    Ok(())
}

fn png_itxt(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(keyword.len() + text.len() + 5);
    data.extend_from_slice(keyword.as_bytes());
    data.extend_from_slice(&[0, 0, 0, 0, 0]);
    data.extend_from_slice(text.as_bytes());
    data
}

fn insert_png_chunks(destination: &[u8], chunks: &[([u8; 4], Vec<u8>)]) -> Result<Vec<u8>> {
    let existing = png_chunks(destination)?;
    let mut output = Vec::with_capacity(destination.len());
    output.extend_from_slice(&destination[..8]);
    let mut color_written = false;
    for (start, end, kind) in existing {
        if matches!(&kind, b"PLTE" | b"IDAT") && !color_written {
            for (chunk, data) in chunks {
                if png_color_chunk(*chunk, false) {
                    append_png_chunk(&mut output, chunk, data);
                }
            }
            color_written = true;
        }
        if kind == *b"IEND" {
            for (chunk, data) in chunks {
                if png_text_chunk(*chunk) {
                    append_png_chunk(&mut output, chunk, data);
                }
            }
        }
        if !png_metadata_chunk(kind, false) {
            output.extend_from_slice(&destination[start..end]);
        }
    }
    Ok(output)
}

fn append_png_chunk(output: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_be_bytes());
    output.extend_from_slice(kind);
    output.extend_from_slice(data);
    let crc = crc32fast::hash(&output[output.len() - data.len() - 4..]);
    output.extend_from_slice(&crc.to_be_bytes());
}

fn transfer_jpeg(
    source: &[u8],
    destination: &[u8],
    strip_icc: bool,
    normalize_orientation: bool,
) -> Result<Vec<u8>> {
    let source_segments = jpeg_segments(source)?;
    let destination_segments = jpeg_segments(destination)?;
    let insertion = destination_segments
        .first()
        .filter(|(start, _, marker)| *start == 2 && *marker == 0xe0)
        .map(|(_, end, _)| *end)
        .unwrap_or(2);
    let mut output = Vec::with_capacity(destination.len());
    output.extend_from_slice(&destination[..insertion]);
    for (start, end, marker) in &source_segments {
        if jpeg_metadata_segment(source, *start, *end, *marker, strip_icc) {
            if *marker == 0xe1 && source[*start + 4..*end].starts_with(b"Exif\0\0") {
                let mut segment = source[*start..*end].to_vec();
                if normalize_orientation {
                    normalize_exif_orientation(&mut segment[4..]);
                }
                output.extend_from_slice(&segment);
            } else {
                output.extend_from_slice(&source[*start..*end]);
            }
        }
    }
    let mut cursor = insertion;
    for (start, end, marker) in destination_segments {
        if start < insertion {
            continue;
        }
        output.extend_from_slice(&destination[cursor..start]);
        if !jpeg_metadata_segment(destination, start, end, marker, strip_icc) {
            output.extend_from_slice(&destination[start..end]);
        }
        cursor = end;
    }
    output.extend_from_slice(&destination[cursor..]);
    Ok(output)
}

fn normalize_exif_orientation(exif: &mut [u8]) {
    if exif.len() < 14 {
        return;
    }
    let big_endian = match &exif[6..8] {
        b"MM" => true,
        b"II" => false,
        _ => return,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes: [u8; 2] = exif.get(offset..offset + 2)?.try_into().ok()?;
        Some(if big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes: [u8; 4] = exif.get(offset..offset + 4)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let Some(ifd) = read_u32(10).map(|value| 6 + value as usize) else {
        return;
    };
    let Some(count) = read_u16(ifd) else {
        return;
    };
    for index in 0..count as usize {
        let entry = ifd + 2 + index * 12;
        if read_u16(entry) == Some(0x0112) && read_u16(entry + 2) == Some(3) {
            if let Some(value) = exif.get_mut(entry + 8..entry + 10) {
                let orientation = if big_endian {
                    1_u16.to_be_bytes()
                } else {
                    1_u16.to_le_bytes()
                };
                value.copy_from_slice(&orientation);
            }
            return;
        }
    }
}

fn jpeg_segments(bytes: &[u8]) -> Result<Vec<(usize, usize, u8)>> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Error::Unsupported("not a JPEG file".into()));
    }
    let mut segments = Vec::new();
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
            return Err(Error::Decode("JPEG marker is truncated".into()));
        }
        let end = offset + 2 + length;
        segments.push((offset, end, marker));
        offset = end;
    }
    Ok(segments)
}

fn jpeg_metadata_segment(
    bytes: &[u8],
    start: usize,
    end: usize,
    marker: u8,
    strip_icc: bool,
) -> bool {
    let payload = &bytes[start + 4..end];
    match marker {
        0xe1 => {
            payload.starts_with(b"Exif\0\0")
                || payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0")
        }
        0xe2 => !strip_icc && payload.starts_with(b"ICC_PROFILE\0"),
        0xed => payload.starts_with(b"Photoshop 3.0\0"),
        0xfe => true,
        _ => false,
    }
}

fn transfer_png(source: &[u8], destination: &[u8], strip_icc: bool) -> Result<Vec<u8>> {
    let source_chunks = png_chunks(source)?;
    let destination_chunks = png_chunks(destination)?;
    let mut output = Vec::with_capacity(destination.len());
    output.extend_from_slice(&destination[..8]);
    let mut color_written = false;
    for (start, end, kind) in destination_chunks {
        if matches!(&kind, b"PLTE" | b"IDAT") && !color_written {
            for (source_start, source_end, source_kind) in &source_chunks {
                if png_color_chunk(*source_kind, strip_icc) {
                    output.extend_from_slice(&source[*source_start..*source_end]);
                }
            }
            color_written = true;
        }
        if kind == *b"IEND" {
            for (source_start, source_end, source_kind) in &source_chunks {
                if png_text_chunk(*source_kind) {
                    output.extend_from_slice(&source[*source_start..*source_end]);
                }
            }
        }
        if !png_metadata_chunk(kind, strip_icc) {
            output.extend_from_slice(&destination[start..end]);
        }
    }
    Ok(output)
}

fn png_color_chunk(kind: [u8; 4], strip_icc: bool) -> bool {
    matches!(&kind, b"cHRM" | b"gAMA" | b"sRGB") || (!strip_icc && kind == *b"iCCP")
}

fn png_text_chunk(kind: [u8; 4]) -> bool {
    matches!(&kind, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt")
}

fn png_chunks(bytes: &[u8]) -> Result<Vec<(usize, usize, [u8; 4])>> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::Unsupported("not a PNG file".into()));
    }
    let mut chunks = Vec::new();
    let mut offset = 8_usize;
    while offset + 12 <= bytes.len() {
        let length = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let end = offset
            .checked_add(12 + length)
            .ok_or_else(|| Error::Decode("PNG chunk size overflows".into()))?;
        if end > bytes.len() {
            return Err(Error::Decode("PNG chunk is truncated".into()));
        }
        let kind: [u8; 4] = bytes[offset + 4..offset + 8].try_into().unwrap();
        chunks.push((offset, end, kind));
        offset = end;
        if kind == *b"IEND" {
            break;
        }
    }
    Ok(chunks)
}

fn png_metadata_chunk(kind: [u8; 4], strip_icc: bool) -> bool {
    matches!(
        &kind,
        b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"cHRM" | b"gAMA" | b"sRGB"
    ) || (!strip_icc && kind == *b"iCCP")
}

#[cfg(test)]
mod tests {
    use super::*;
    use fv_core::Image;

    #[test]
    fn jpeg_snapshot_preserves_exif_after_in_place_save() {
        let directory =
            std::env::temp_dir().join(format!("freeview-metadata-transfer-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("image.jpg");
        fv_core::save(&path, &Image::solid(1, 1, [1, 2, 3, 255]).unwrap()).unwrap();
        crate::thumbnail::edit(
            &path,
            &crate::thumbnail::ExifEdit {
                artist: Some("Snapshot Artist".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let snapshot = std::fs::read(&path).unwrap();
        fv_core::save(&path, &Image::solid(1, 1, [4, 5, 6, 255]).unwrap()).unwrap();
        assert!(
            crate::read(&path)
                .unwrap()
                .fields
                .iter()
                .all(|field| field.name != "Artist")
        );
        transfer_from_snapshot(&snapshot, &path, false).unwrap();
        let metadata = crate::read(&path).unwrap();
        assert!(
            metadata
                .fields
                .iter()
                .any(|field| field.name == "Artist" && field.value.contains("Snapshot Artist")),
            "{:?}",
            metadata.fields
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn png_transfer_can_strip_icc_while_preserving_exif() {
        let directory =
            std::env::temp_dir().join(format!("freeview-png-transfer-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("source.png");
        let destination = directory.join("destination.png");
        let image = Image::solid(1, 1, [1, 2, 3, 255]).unwrap();
        let rgba = image::RgbaImage::from_raw(1, 1, image.into_rgba()).unwrap();
        let mut bytes = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
        image::ImageEncoder::set_icc_profile(&mut encoder, vec![1, 2, 3, 4]).unwrap();
        image::ImageEncoder::set_exif_metadata(&mut encoder, vec![5, 6, 7]).unwrap();
        image::ImageEncoder::write_image(
            encoder,
            rgba.as_raw(),
            1,
            1,
            image::ExtendedColorType::Rgba8,
        )
        .unwrap();
        std::fs::write(&source, &bytes).unwrap();
        fv_core::save(&destination, &Image::solid(1, 1, [4, 5, 6, 255]).unwrap()).unwrap();
        transfer_from_snapshot(&bytes, &destination, true).unwrap();
        let transferred = std::fs::read(&destination).unwrap();
        let kinds: Vec<_> = png_chunks(&transferred)
            .unwrap()
            .into_iter()
            .map(|(_, _, kind)| kind)
            .collect();
        assert!(kinds.contains(b"eXIf"));
        assert!(!kinds.contains(b"iCCP"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn png_color_chunks_are_written_before_idat() {
        let mut source = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, payload) in [
            (*b"IHDR", [0; 0].as_slice()),
            (*b"gAMA", &[0, 0, 177, 143][..]),
            (*b"IDAT", &[][..]),
            (*b"IEND", &[][..]),
        ] {
            let start = source.len();
            source.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            source.extend_from_slice(&kind);
            source.extend_from_slice(payload);
            let crc = crc32fast::hash(&source[start + 4..]);
            source.extend_from_slice(&crc.to_be_bytes());
        }
        let mut destination = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, payload) in [
            (*b"IHDR", [0; 0].as_slice()),
            (*b"IDAT", &[][..]),
            (*b"IEND", &[][..]),
        ] {
            let start = destination.len();
            destination.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            destination.extend_from_slice(&kind);
            destination.extend_from_slice(payload);
            let crc = crc32fast::hash(&destination[start + 4..]);
            destination.extend_from_slice(&crc.to_be_bytes());
        }
        let transferred = transfer_png(&source, &destination, false).unwrap();
        let chunks = png_chunks(&transferred).unwrap();
        let gamma = chunks
            .iter()
            .position(|(_, _, kind)| kind == b"gAMA")
            .unwrap();
        let idat = chunks
            .iter()
            .position(|(_, _, kind)| kind == b"IDAT")
            .unwrap();
        assert!(gamma < idat);
        for (start, end, _) in chunks {
            assert_eq!(
                u32::from_be_bytes(transferred[end - 4..end].try_into().unwrap()),
                crc32fast::hash(&transferred[start + 4..end - 4])
            );
        }
    }

    #[test]
    fn jpeg_orientation_is_normalized_when_pixels_are_saved() {
        let mut tiff = b"II*\0\x08\0\0\0\x01\0".to_vec();
        tiff.extend_from_slice(&[0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00]);
        tiff.extend_from_slice(&[6, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let mut source = vec![0xff, 0xd8, 0xff, 0xe1];
        source.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
        source.extend_from_slice(b"Exif\0\0");
        source.extend_from_slice(&tiff);
        source.extend_from_slice(&[0xff, 0xda, 0, 2, 0xff, 0xd9]);
        let destination = vec![0xff, 0xd8, 0xff, 0xda, 0, 2, 0xff, 0xd9];
        let transferred = transfer_jpeg(&source, &destination, false, true).unwrap();
        let orientation = transferred
            .windows(2)
            .position(|pair| pair == [0x12, 0x01])
            .unwrap();
        assert_eq!(&transferred[orientation + 8..orientation + 10], &[1, 0]);
    }
}
