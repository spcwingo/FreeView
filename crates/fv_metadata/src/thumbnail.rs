use fv_core::{Error, Image, ResizeFilter, Result};
use std::fs;
use std::path::Path;

const EXIF_HEADER: &[u8] = b"Exif\0\0";
const COMPRESSION: u16 = 0x0103;
const JPEG_OFFSET: u16 = 0x0201;
const JPEG_LENGTH: u16 = 0x0202;

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    let bytes = fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    let Some(segment) = find_exif(&bytes)? else {
        return Ok(None);
    };
    let tiff = &bytes[segment.tiff_start..segment.end];
    let (_, ifd1) = ifd0_next(tiff)?;
    if ifd1 == 0 {
        return Ok(None);
    }
    let entries = entries(tiff, ifd1)?.entries;
    let offset = entry_value(tiff, &entries, JPEG_OFFSET)? as usize;
    let length = entry_value(tiff, &entries, JPEG_LENGTH)? as usize;
    let end = offset
        .checked_add(length)
        .ok_or_else(|| Error::Decode("EXIF thumbnail range overflows".into()))?;
    Ok(Some(
        tiff.get(offset..end)
            .ok_or_else(|| Error::Decode("EXIF thumbnail is truncated".into()))?
            .to_vec(),
    ))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifEdit {
    pub artist: Option<String>,
    pub copyright: Option<String>,
    pub date_time_original: Option<String>,
    pub orientation: Option<u32>,
}

pub fn edit(path: &Path, edit: &ExifEdit) -> Result<()> {
    if edit.artist.is_none()
        && edit.copyright.is_none()
        && edit.date_time_original.is_none()
        && edit.orientation.is_none()
    {
        return Ok(());
    }
    if edit
        .orientation
        .is_some_and(|orientation| !(1..=8).contains(&orientation))
    {
        return Err(Error::Invalid(
            "EXIF orientation must be between 1 and 8".into(),
        ));
    }
    for value in [&edit.artist, &edit.copyright, &edit.date_time_original]
        .into_iter()
        .flatten()
    {
        if value.as_bytes().contains(&0) {
            return Err(Error::Invalid("EXIF text cannot contain NUL".into()));
        }
    }
    let bytes = fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Error::Unsupported(
            "EXIF editing requires a JPEG file".into(),
        ));
    }
    let segment = find_exif(&bytes)?;
    let mut tiff = match segment {
        Some(segment) => bytes[segment.tiff_start..segment.end].to_vec(),
        None => empty_tiff()?,
    };
    let root = read_u32(&tiff, 4, endian(&tiff)?)?;
    if let Some(artist) = &edit.artist {
        update_ascii_ifd(&mut tiff, root, 0x013b, artist, IfdLink::Header)?;
    }
    if let Some(orientation) = edit.orientation {
        update_orientation_ifd(&mut tiff, root, orientation)?;
    }
    let root = read_u32(&tiff, 4, endian(&tiff)?)?;
    if let Some(copyright) = &edit.copyright {
        update_ascii_ifd(&mut tiff, root, 0x8298, copyright, IfdLink::Header)?;
    }
    if let Some(date) = &edit.date_time_original {
        let exif_ifd = ensure_exif_ifd(&mut tiff)?;
        update_ascii_ifd(&mut tiff, exif_ifd, 0x9003, date, IfdLink::ExifPointer)?;
    }
    let tiff = crate::compact::compact(&tiff)?;
    let updated = replace_exif(&bytes, segment, &tiff)?;
    super::iptc::atomic_write(path, &updated)
}

#[derive(Clone, Copy)]
enum IfdLink {
    Header,
    ExifPointer,
}

fn update_orientation_ifd(tiff: &mut Vec<u8>, ifd_offset: u32, orientation: u32) -> Result<()> {
    let entry = Entry {
        tag: 0x0112,
        raw: entry_raw(tiff, 0x0112, 3, 1, orientation)?,
    };
    rebuild_ifd(tiff, ifd_offset, Some(0x0112), Some(entry), IfdLink::Header)
}

fn update_ascii_ifd(
    tiff: &mut Vec<u8>,
    ifd_offset: u32,
    tag: u16,
    value: &str,
    link: IfdLink,
) -> Result<()> {
    let new_ifd_offset = tiff.len();
    let existing = entries(tiff, ifd_offset)?;
    let retained = existing
        .entries
        .iter()
        .filter(|entry| entry.tag != tag)
        .count();
    let text_offset = new_ifd_offset + 2 + (retained + 1) * 12 + 4;
    let addition = (!value.is_empty())
        .then(|| ascii_entry(tiff, tag, value, text_offset))
        .transpose()?;
    rebuild_ifd(tiff, ifd_offset, Some(tag), addition, link)?;
    if !value.is_empty() {
        tiff.extend_from_slice(value.as_bytes());
        tiff.push(0);
    }
    Ok(())
}

fn ensure_exif_ifd(tiff: &mut Vec<u8>) -> Result<u32> {
    let root = read_u32(tiff, 4, endian(tiff)?)?;
    let root_entries = entries(tiff, root)?.entries;
    if let Some(pointer) = root_entries.iter().find(|entry| entry.tag == 0x8769) {
        return read_u32(&pointer.raw, 8, endian(tiff)?);
    }
    let exif_offset = tiff.len() as u32;
    let endian = endian(tiff)?;
    append_u16(tiff, 0, endian);
    append_u32(tiff, 0, endian);
    let pointer = Entry {
        tag: 0x8769,
        raw: entry_raw(tiff, 0x8769, 4, 1, exif_offset)?,
    };
    rebuild_ifd(tiff, root, None, Some(pointer), IfdLink::Header)?;
    Ok(exif_offset)
}

fn rebuild_ifd(
    tiff: &mut Vec<u8>,
    ifd_offset: u32,
    remove_tag: Option<u16>,
    addition: Option<Entry>,
    link: IfdLink,
) -> Result<()> {
    let old = entries(tiff, ifd_offset)?;
    let mut entries = old
        .entries
        .into_iter()
        .filter(|entry| remove_tag != Some(entry.tag))
        .collect::<Vec<_>>();
    if let Some(addition) = addition {
        entries.push(addition);
    }
    entries.sort_by_key(|entry| entry.tag);
    let new_offset = tiff.len() as u32;
    let endian = endian(tiff)?;
    append_u16(tiff, entries.len() as u16, endian);
    for entry in entries {
        tiff.extend_from_slice(&entry.raw);
    }
    append_u32(tiff, old.next, endian);
    match link {
        IfdLink::Header => write_u32(tiff, 4, new_offset, endian),
        IfdLink::ExifPointer => {
            let root = read_u32(tiff, 4, endian)?;
            let root = root as usize;
            let count = read_u16(tiff, root, endian)? as usize;
            for index in 0..count {
                let entry_offset = root + 2 + index * 12;
                if read_u16(tiff, entry_offset, endian)? == 0x8769 {
                    return write_u32(tiff, entry_offset + 8, new_offset, endian);
                }
            }
            Err(Error::Decode("EXIF sub-IFD pointer is missing".into()))
        }
    }
}

fn ascii_entry(tiff: &[u8], tag: u16, value: &str, text_offset: usize) -> Result<Entry> {
    let endian = endian(tiff)?;
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    let count = bytes.len() as u32;
    let raw_value = if bytes.len() <= 4 {
        let mut inline = [0_u8; 4];
        inline[..bytes.len()].copy_from_slice(&bytes);
        match endian {
            Endian::Little => u32::from_le_bytes(inline),
            Endian::Big => u32::from_be_bytes(inline),
        }
    } else {
        text_offset as u32
    };
    Ok(Entry {
        tag,
        raw: entry_raw(tiff, tag, 2, count, raw_value)?,
    })
}

fn append_u16(tiff: &mut Vec<u8>, value: u16, endian: Endian) {
    match endian {
        Endian::Little => tiff.extend_from_slice(&value.to_le_bytes()),
        Endian::Big => tiff.extend_from_slice(&value.to_be_bytes()),
    }
}

pub fn update(path: &Path, thumbnail: Option<&Image>) -> Result<()> {
    let bytes = fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Error::Unsupported(
            "EXIF thumbnail editing requires a JPEG file".into(),
        ));
    }
    let segment = find_exif(&bytes)?;
    let mut tiff = match segment {
        Some(segment) => bytes[segment.tiff_start..segment.end].to_vec(),
        None if thumbnail.is_some() => empty_tiff()?,
        None => return Ok(()),
    };
    match thumbnail {
        Some(image) => {
            let jpeg = encode_thumbnail(image)?;
            replace_thumbnail(&mut tiff, &jpeg)?;
        }
        None => remove_thumbnail(&mut tiff)?,
    }
    let tiff = crate::compact::compact(&tiff)?;
    let updated = replace_exif(&bytes, segment, &tiff)?;
    super::iptc::atomic_write(path, &updated)
}

#[derive(Clone, Copy)]
struct Segment {
    start: usize,
    end: usize,
    tiff_start: usize,
}

fn find_exif(bytes: &[u8]) -> Result<Option<Segment>> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Error::Unsupported("not a JPEG file".into()));
    }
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
        if marker == 0xe1 && bytes[offset + 4..end].starts_with(EXIF_HEADER) {
            return Ok(Some(Segment {
                start: offset,
                end,
                tiff_start: offset + 4 + EXIF_HEADER.len(),
            }));
        }
        offset = end;
    }
    Ok(None)
}

fn replace_exif(bytes: &[u8], segment: Option<Segment>, tiff: &[u8]) -> Result<Vec<u8>> {
    let payload_length = EXIF_HEADER.len() + tiff.len();
    let segment_length = payload_length + 2;
    if segment_length > u16::MAX as usize {
        return Err(Error::Invalid(format!(
            "EXIF segment is too large ({segment_length} bytes)"
        )));
    }
    let mut output = Vec::with_capacity(bytes.len() + tiff.len());
    match segment {
        Some(segment) => {
            output.extend_from_slice(&bytes[..segment.start]);
            write_app1(&mut output, tiff)?;
            output.extend_from_slice(&bytes[segment.end..]);
        }
        None => {
            output.extend_from_slice(&bytes[..2]);
            write_app1(&mut output, tiff)?;
            output.extend_from_slice(&bytes[2..]);
        }
    }
    Ok(output)
}

fn write_app1(output: &mut Vec<u8>, tiff: &[u8]) -> Result<()> {
    output.extend_from_slice(&[0xff, 0xe1]);
    let length = u16::try_from(EXIF_HEADER.len() + tiff.len() + 2)
        .map_err(|_| Error::Invalid("EXIF APP1 segment is too large".into()))?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(EXIF_HEADER);
    output.extend_from_slice(tiff);
    Ok(())
}

fn empty_tiff() -> Result<Vec<u8>> {
    let mut tiff = Vec::with_capacity(14);
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&42_u16.to_le_bytes());
    tiff.extend_from_slice(&8_u32.to_le_bytes());
    tiff.extend_from_slice(&0_u16.to_le_bytes());
    tiff.extend_from_slice(&0_u32.to_le_bytes());
    Ok(tiff)
}

fn replace_thumbnail(tiff: &mut Vec<u8>, jpeg: &[u8]) -> Result<()> {
    let (next_pointer, old_ifd1) = ifd0_next(tiff)?;
    let old_entries = if old_ifd1 == 0 {
        Vec::new()
    } else {
        entries(tiff, old_ifd1)?.entries
    };
    let new_ifd_offset = tiff.len();
    let mut retained = old_entries
        .into_iter()
        .filter(|entry| ![COMPRESSION, JPEG_OFFSET, JPEG_LENGTH].contains(&entry.tag))
        .collect::<Vec<_>>();
    let ifd_size = 2 + (retained.len() + 3) * 12 + 4;
    let thumbnail_offset = new_ifd_offset
        .checked_add(ifd_size)
        .ok_or_else(|| Error::Invalid("EXIF thumbnail offset overflows".into()))?;
    retained.push(Entry {
        tag: COMPRESSION,
        raw: entry_raw(tiff, COMPRESSION, 3, 1, 6)?,
    });
    retained.push(Entry {
        tag: JPEG_OFFSET,
        raw: entry_raw(tiff, JPEG_OFFSET, 4, 1, thumbnail_offset as u32)?,
    });
    retained.push(Entry {
        tag: JPEG_LENGTH,
        raw: entry_raw(tiff, JPEG_LENGTH, 4, 1, jpeg.len() as u32)?,
    });
    retained.sort_by_key(|entry| entry.tag);
    let endian = endian(tiff)?;
    write_u32(tiff, next_pointer, new_ifd_offset as u32, endian)?;
    write_u16(tiff, retained.len() as u16, endian)?;
    for entry in retained {
        tiff.extend_from_slice(&entry.raw);
    }
    append_u32(tiff, 0, endian);
    tiff.extend_from_slice(jpeg);
    Ok(())
}

fn remove_thumbnail(tiff: &mut [u8]) -> Result<()> {
    let (next_pointer, ifd1) = ifd0_next(tiff)?;
    if ifd1 == 0 {
        return Ok(());
    }
    let ifd_entries = entries(tiff, ifd1)?.entries;
    if let (Ok(offset), Ok(length)) = (
        entry_value(tiff, &ifd_entries, JPEG_OFFSET),
        entry_value(tiff, &ifd_entries, JPEG_LENGTH),
    ) {
        let start = offset as usize;
        let end = start.saturating_add(length as usize).min(tiff.len());
        if start < end {
            tiff[start..end].fill(0);
        }
    }
    let endian = endian(tiff)?;
    write_u32(tiff, next_pointer, 0, endian)
}

#[derive(Clone)]
struct Entry {
    tag: u16,
    raw: [u8; 12],
}

struct Ifd {
    entries: Vec<Entry>,
    next: u32,
}

fn ifd0_next(tiff: &[u8]) -> Result<(usize, u32)> {
    let endian = endian(tiff)?;
    let ifd0 = read_u32(tiff, 4, endian)? as usize;
    let count = read_u16(tiff, ifd0, endian)? as usize;
    let next = ifd0
        .checked_add(2 + count * 12)
        .ok_or_else(|| Error::Decode("EXIF IFD0 offset overflows".into()))?;
    Ok((next, read_u32(tiff, next, endian)?))
}

fn entries(tiff: &[u8], offset: u32) -> Result<Ifd> {
    let endian = endian(tiff)?;
    let offset = offset as usize;
    let count = read_u16(tiff, offset, endian)? as usize;
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let position = offset + 2 + index * 12;
        let raw: [u8; 12] = tiff
            .get(position..position + 12)
            .ok_or_else(|| Error::Decode("EXIF IFD entry is truncated".into()))?
            .try_into()
            .expect("twelve-byte IFD entry");
        let tag = read_u16(tiff, position, endian)?;
        entries.push(Entry { tag, raw });
    }
    let next = read_u32(tiff, offset + 2 + count * 12, endian)?;
    Ok(Ifd { entries, next })
}

fn entry_value(tiff: &[u8], entries: &[Entry], tag: u16) -> Result<u32> {
    let entry = entries
        .iter()
        .find(|entry| entry.tag == tag)
        .ok_or_else(|| Error::Decode(format!("EXIF tag 0x{tag:04x} is missing")))?;
    let endian = endian(tiff)?;
    read_u32(&entry.raw, 8, endian)
}

fn entry_raw(tiff: &[u8], tag: u16, kind: u16, count: u32, value: u32) -> Result<[u8; 12]> {
    let endian = endian(tiff)?;
    let mut raw = [0_u8; 12];
    match endian {
        Endian::Little => {
            raw[..2].copy_from_slice(&tag.to_le_bytes());
            raw[2..4].copy_from_slice(&kind.to_le_bytes());
            raw[4..8].copy_from_slice(&count.to_le_bytes());
            raw[8..12].copy_from_slice(&value.to_le_bytes());
        }
        Endian::Big => {
            raw[..2].copy_from_slice(&tag.to_be_bytes());
            raw[2..4].copy_from_slice(&kind.to_be_bytes());
            raw[4..8].copy_from_slice(&count.to_be_bytes());
            if kind == 3 {
                raw[8..10].copy_from_slice(&(value as u16).to_be_bytes());
            } else {
                raw[8..12].copy_from_slice(&value.to_be_bytes());
            }
        }
    }
    Ok(raw)
}

fn endian(tiff: &[u8]) -> Result<Endian> {
    match tiff.get(..2) {
        Some(b"II") => Ok(Endian::Little),
        Some(b"MM") => Ok(Endian::Big),
        _ => Err(Error::Decode("EXIF TIFF byte order is invalid".into())),
    }
}

fn read_u16(tiff: &[u8], offset: usize, endian: Endian) -> Result<u16> {
    let bytes = tiff
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Decode("EXIF 16-bit value is truncated".into()))?;
    Ok(match endian {
        Endian::Little => u16::from_le_bytes(bytes.try_into().expect("two bytes")),
        Endian::Big => u16::from_be_bytes(bytes.try_into().expect("two bytes")),
    })
}

fn read_u32(tiff: &[u8], offset: usize, endian: Endian) -> Result<u32> {
    let bytes = tiff
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Decode("EXIF 32-bit value is truncated".into()))?;
    Ok(match endian {
        Endian::Little => u32::from_le_bytes(bytes.try_into().expect("four bytes")),
        Endian::Big => u32::from_be_bytes(bytes.try_into().expect("four bytes")),
    })
}

fn write_u16(tiff: &mut Vec<u8>, value: u16, endian: Endian) -> Result<()> {
    match endian {
        Endian::Little => tiff.extend_from_slice(&value.to_le_bytes()),
        Endian::Big => tiff.extend_from_slice(&value.to_be_bytes()),
    }
    Ok(())
}

fn append_u32(tiff: &mut Vec<u8>, value: u32, endian: Endian) {
    match endian {
        Endian::Little => tiff.extend_from_slice(&value.to_le_bytes()),
        Endian::Big => tiff.extend_from_slice(&value.to_be_bytes()),
    }
}

fn write_u32(tiff: &mut [u8], offset: usize, value: u32, endian: Endian) -> Result<()> {
    let target = tiff
        .get_mut(offset..offset + 4)
        .ok_or_else(|| Error::Decode("EXIF pointer is truncated".into()))?;
    match endian {
        Endian::Little => target.copy_from_slice(&value.to_le_bytes()),
        Endian::Big => target.copy_from_slice(&value.to_be_bytes()),
    }
    Ok(())
}

fn encode_thumbnail(image: &Image) -> Result<Vec<u8>> {
    let resized = image.resize(160, 160, true, ResizeFilter::Lanczos3)?;
    let rgba = image::RgbaImage::from_raw(resized.width(), resized.height(), resized.into_rgba())
        .ok_or_else(|| Error::Invalid("thumbnail RGBA storage mismatch".into()))?;
    let rgb = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode_image(&image::DynamicImage::ImageRgb8(rgb))
        .map_err(|error| Error::Encode(error.to_string()))?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn exif_fields_can_be_created_and_updated_without_losing_thumbnail() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-exif-edit-{}-{nonce}.jpg",
            std::process::id()
        ));
        fv_core::save(&path, &Image::solid(2, 1, [20, 40, 60, 255]).unwrap()).unwrap();
        let thumbnail = Image::solid(160, 160, [1, 2, 3, 255]).unwrap();
        update(&path, Some(&thumbnail)).unwrap();
        edit(
            &path,
            &ExifEdit {
                artist: Some("Example Artist".into()),
                copyright: Some("Example Copyright".into()),
                date_time_original: Some("2026:12:15 01:02:03".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let metadata = crate::read(&path).unwrap();
        for (name, expected) in [
            ("Artist", "Example Artist"),
            ("Copyright", "Example Copyright"),
            ("DateTimeOriginal", "2026-12-15 01:02:03"),
        ] {
            assert!(
                metadata
                    .fields
                    .iter()
                    .any(|field| { field.name == name && field.value.contains(expected) }),
                "{name}: {expected}"
            );
        }
        assert!(read(&path).unwrap().is_some());
        assert_eq!(fv_core::load(&path).unwrap().dimensions(), (2, 1));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn repeated_metadata_edits_are_stable_and_shrink_obsolete_values() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-exif-compaction-{}-{nonce}.jpg",
            std::process::id()
        ));
        fv_core::save(&path, &Image::solid(2, 1, [20, 40, 60, 255]).unwrap()).unwrap();
        let thumbnail = Image::solid(160, 160, [1, 2, 3, 255]).unwrap();
        let short_edit = ExifEdit {
            artist: Some("A".into()),
            copyright: Some("C".into()),
            date_time_original: Some("2026:12:15 01:02:03".into()),
            ..Default::default()
        };
        update(&path, Some(&thumbnail)).unwrap();
        edit(&path, &short_edit).unwrap();
        let expected = fs::read(&path).unwrap();

        for _ in 0..40 {
            edit(&path, &short_edit).unwrap();
            update(&path, Some(&thumbnail)).unwrap();
            assert_eq!(fs::read(&path).unwrap(), expected);
        }
        edit(
            &path,
            &ExifEdit {
                artist: Some("Long Artist ".repeat(100)),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(fs::read(&path).unwrap().len() > expected.len());
        edit(&path, &short_edit).unwrap();
        update(&path, Some(&thumbnail)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert!(read(&path).unwrap().is_some());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn thumbnail_update_round_trip_and_removal_preserve_primary_image() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-thumbnail-{}-{nonce}.jpg",
            std::process::id()
        ));
        fv_core::save(&path, &Image::solid(2, 1, [20, 40, 60, 255]).unwrap()).unwrap();
        let thumbnail = Image::solid(320, 160, [200, 100, 50, 255]).unwrap();
        update(&path, Some(&thumbnail)).unwrap();
        let embedded = read(&path).unwrap().unwrap();
        let decoded = fv_core::decode_with_options(&embedded, &Default::default()).unwrap();
        assert_eq!(decoded.dimensions(), (160, 80));
        assert_eq!(fv_core::load(&path).unwrap().dimensions(), (2, 1));

        update(&path, None).unwrap();
        assert!(read(&path).unwrap().is_none());
        assert_eq!(fv_core::load(&path).unwrap().dimensions(), (2, 1));
        fs::remove_file(path).unwrap();
    }
}
