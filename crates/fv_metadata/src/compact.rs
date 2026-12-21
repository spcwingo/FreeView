use fv_core::{Error, Result};
use std::collections::HashMap;

const EXIF_POINTER: u16 = 0x8769;
const GPS_POINTER: u16 = 0x8825;
const INTEROP_POINTER: u16 = 0xa005;
const SUB_IFDS: u16 = 0x014a;
const JPEG_OFFSET: u16 = 0x0201;
const JPEG_LENGTH: u16 = 0x0202;
const STRIP_OFFSETS: u16 = 0x0111;
const STRIP_BYTE_COUNTS: u16 = 0x0117;
const TILE_OFFSETS: u16 = 0x0144;
const TILE_BYTE_COUNTS: u16 = 0x0145;

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

#[derive(Clone)]
struct Entry {
    raw: [u8; 12],
}

struct Ifd {
    entries: Vec<Entry>,
    next: u32,
}

pub(crate) fn compact(tiff: &[u8]) -> Result<Vec<u8>> {
    let endian = endian(tiff)?;
    let root = read_u32(tiff, 4, endian)?;
    if root == 0 {
        return Err(Error::Decode("EXIF has no primary IFD".into()));
    }
    let mut nodes = Vec::new();
    let mut discovered = HashMap::new();
    discover(tiff, root, endian, &mut nodes, &mut discovered)?;
    if nodes.is_empty() {
        return Err(Error::Decode("EXIF has no primary IFD".into()));
    }

    let mut output = tiff[..8].to_vec();
    let mut new_ifd_offsets = vec![0_u32; nodes.len()];
    let mut value_positions = Vec::new();
    let mut next_positions = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        new_ifd_offsets[index] = u32::try_from(output.len())
            .map_err(|_| Error::Invalid("compacted EXIF exceeds 4 GiB".into()))?;
        append_u16(&mut output, node.entries.len() as u16, endian);
        for entry in &node.entries {
            value_positions.push(output.len() + 8);
            output.extend_from_slice(&entry.raw);
        }
        next_positions.push(output.len());
        append_u32(&mut output, 0, endian);
    }
    write_u32(&mut output, 4, new_ifd_offsets[0], endian)?;

    for (node_index, node) in nodes.iter().enumerate() {
        for (entry_index, entry) in node.entries.iter().enumerate() {
            let position = value_positions[nodes[..node_index]
                .iter()
                .map(|node| node.entries.len())
                .sum::<usize>()
                + entry_index];
            let tag = read_u16(&entry.raw, 0, endian)?;
            let kind = read_u16(&entry.raw, 2, endian)?;
            if is_ifd_pointer(tag, kind) {
                let old = integer_values(tiff, &entry.raw, endian)?;
                let mapped = old
                    .into_iter()
                    .map(|offset| {
                        if offset == 0 {
                            Ok(0)
                        } else {
                            discovered
                                .get(&offset)
                                .copied()
                                .map(|index| new_ifd_offsets[index])
                                .ok_or_else(|| {
                                    Error::Decode(format!(
                                        "EXIF pointer 0x{tag:04x} targets an unknown IFD"
                                    ))
                                })
                        }
                    })
                    .collect::<Result<Vec<_>>>()?;
                write_integer_values(&mut output, position, kind, &mapped, endian)?;
            } else if let Some(blobs) = offset_blobs(tiff, node, entry_index, endian)? {
                let offsets = blobs
                    .into_iter()
                    .map(|(offset, length)| {
                        let start = usize::try_from(offset).map_err(|_| {
                            Error::Decode("EXIF image-data offset overflows".into())
                        })?;
                        let length = usize::try_from(length).map_err(|_| {
                            Error::Decode("EXIF image-data length overflows".into())
                        })?;
                        let end = start.checked_add(length).ok_or_else(|| {
                            Error::Decode("EXIF image-data range overflows".into())
                        })?;
                        let bytes = tiff
                            .get(start..end)
                            .ok_or_else(|| Error::Decode("EXIF image data is truncated".into()))?;
                        let new_offset = u32::try_from(output.len())
                            .map_err(|_| Error::Invalid("compacted EXIF exceeds 4 GiB".into()))?;
                        output.extend_from_slice(bytes);
                        Ok(new_offset)
                    })
                    .collect::<Result<Vec<_>>>()?;
                write_integer_values(&mut output, position, kind, &offsets, endian)?;
            } else if value_size(&entry.raw, endian)? > 4 {
                let bytes = entry_data(tiff, &entry.raw, endian)?;
                let new_offset = u32::try_from(output.len())
                    .map_err(|_| Error::Invalid("compacted EXIF exceeds 4 GiB".into()))?;
                output.extend_from_slice(&bytes);
                write_u32(&mut output, position, new_offset, endian)?;
            }
        }
        let next = if node.next == 0 {
            0
        } else {
            let index = discovered.get(&node.next).copied().ok_or_else(|| {
                Error::Decode("EXIF next-IFD pointer targets an unknown IFD".into())
            })?;
            new_ifd_offsets[index]
        };
        write_u32(&mut output, next_positions[node_index], next, endian)?;
    }
    Ok(output)
}

fn discover(
    tiff: &[u8],
    offset: u32,
    endian: Endian,
    nodes: &mut Vec<Ifd>,
    discovered: &mut HashMap<u32, usize>,
) -> Result<()> {
    if offset == 0 || discovered.contains_key(&offset) {
        return Ok(());
    }
    let ifd = parse_ifd(tiff, offset, endian)?;
    let index = nodes.len();
    discovered.insert(offset, index);
    let mut linked = Vec::new();
    for entry in &ifd.entries {
        let tag = read_u16(&entry.raw, 0, endian)?;
        let kind = read_u16(&entry.raw, 2, endian)?;
        if is_ifd_pointer(tag, kind) {
            linked.extend(integer_values(tiff, &entry.raw, endian)?);
        }
    }
    let next = ifd.next;
    nodes.push(ifd);
    for offset in linked.into_iter().chain(std::iter::once(next)) {
        discover(tiff, offset, endian, nodes, discovered)?;
    }
    Ok(())
}

fn parse_ifd(tiff: &[u8], offset: u32, endian: Endian) -> Result<Ifd> {
    let offset = offset as usize;
    let count = read_u16(tiff, offset, endian)? as usize;
    let entries_end = offset
        .checked_add(2 + count * 12)
        .ok_or_else(|| Error::Decode("EXIF IFD range overflows".into()))?;
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let position = offset + 2 + index * 12;
        let raw = tiff
            .get(position..position + 12)
            .ok_or_else(|| Error::Decode("EXIF IFD entry is truncated".into()))?
            .try_into()
            .expect("twelve-byte IFD entry");
        entries.push(Entry { raw });
    }
    let next = read_u32(tiff, entries_end, endian)?;
    Ok(Ifd { entries, next })
}

fn is_ifd_pointer(tag: u16, kind: u16) -> bool {
    matches!(tag, EXIF_POINTER | GPS_POINTER | INTEROP_POINTER | SUB_IFDS) && matches!(kind, 4 | 13)
}

fn offset_blobs(
    tiff: &[u8],
    ifd: &Ifd,
    entry_index: usize,
    endian: Endian,
) -> Result<Option<Vec<(u32, u32)>>> {
    let entry = &ifd.entries[entry_index];
    let tag = read_u16(&entry.raw, 0, endian)?;
    let length_tag = match tag {
        JPEG_OFFSET => JPEG_LENGTH,
        STRIP_OFFSETS => STRIP_BYTE_COUNTS,
        TILE_OFFSETS => TILE_BYTE_COUNTS,
        _ => return Ok(None),
    };
    let lengths = ifd
        .entries
        .iter()
        .find(|candidate| read_u16(&candidate.raw, 0, endian).is_ok_and(|tag| tag == length_tag))
        .map(|entry| integer_values(tiff, &entry.raw, endian))
        .transpose()?
        .ok_or_else(|| {
            Error::Decode(format!("EXIF offset tag 0x{tag:04x} has no byte-count tag"))
        })?;
    let offsets = integer_values(tiff, &entry.raw, endian)?;
    if offsets.len() != lengths.len() {
        return Err(Error::Decode(format!(
            "EXIF offset and byte-count arrays differ for tag 0x{tag:04x}"
        )));
    }
    Ok(Some(offsets.into_iter().zip(lengths).collect()))
}

fn integer_values(tiff: &[u8], raw: &[u8; 12], endian: Endian) -> Result<Vec<u32>> {
    let kind = read_u16(raw, 2, endian)?;
    let count = read_u32(raw, 4, endian)? as usize;
    let bytes = entry_data(tiff, raw, endian)?;
    let mut values = Vec::with_capacity(count);
    for index in 0..count {
        let value = match kind {
            1 | 7 => u32::from(bytes[index]),
            3 => u32::from(read_u16(&bytes, index * 2, endian)?),
            4 | 13 => read_u32(&bytes, index * 4, endian)?,
            _ => {
                return Err(Error::Decode(format!(
                    "EXIF field type {kind} is not an integer offset array"
                )));
            }
        };
        values.push(value);
    }
    Ok(values)
}

fn write_integer_values(
    output: &mut Vec<u8>,
    position: usize,
    kind: u16,
    values: &[u32],
    endian: Endian,
) -> Result<()> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        match kind {
            1 | 7 => bytes.push(
                u8::try_from(*value)
                    .map_err(|_| Error::Invalid("EXIF byte offset exceeds 255".into()))?,
            ),
            3 => append_u16(
                &mut bytes,
                u16::try_from(*value)
                    .map_err(|_| Error::Invalid("EXIF short offset exceeds 65535".into()))?,
                endian,
            ),
            4 | 13 => append_u32(&mut bytes, *value, endian),
            _ => {
                return Err(Error::Invalid(format!(
                    "EXIF field type {kind} cannot hold an offset array"
                )));
            }
        }
    }
    if bytes.len() <= 4 {
        let destination = output
            .get_mut(position..position + 4)
            .ok_or_else(|| Error::Decode("compacted EXIF value position is invalid".into()))?;
        destination.fill(0);
        destination[..bytes.len()].copy_from_slice(&bytes);
    } else {
        let new_offset = u32::try_from(output.len())
            .map_err(|_| Error::Invalid("compacted EXIF exceeds 4 GiB".into()))?;
        output.extend_from_slice(&bytes);
        write_u32(output, position, new_offset, endian)?;
    }
    Ok(())
}

fn entry_data(tiff: &[u8], raw: &[u8; 12], endian: Endian) -> Result<Vec<u8>> {
    let size = value_size(raw, endian)?;
    if size <= 4 {
        return Ok(raw[8..8 + size].to_vec());
    }
    let offset = read_u32(raw, 8, endian)? as usize;
    let end = offset
        .checked_add(size)
        .ok_or_else(|| Error::Decode("EXIF value range overflows".into()))?;
    Ok(tiff
        .get(offset..end)
        .ok_or_else(|| Error::Decode("EXIF external value is truncated".into()))?
        .to_vec())
}

fn value_size(raw: &[u8; 12], endian: Endian) -> Result<usize> {
    let kind = read_u16(raw, 2, endian)?;
    let count = read_u32(raw, 4, endian)? as usize;
    let unit = match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => {
            return Err(Error::Decode(format!(
                "EXIF field type {kind} is unsupported"
            )));
        }
    };
    count
        .checked_mul(unit)
        .ok_or_else(|| Error::Decode("EXIF value size overflows".into()))
}

fn endian(tiff: &[u8]) -> Result<Endian> {
    match tiff.get(..2) {
        Some(b"II") => Ok(Endian::Little),
        Some(b"MM") => Ok(Endian::Big),
        _ => Err(Error::Decode("EXIF TIFF byte order is invalid".into())),
    }
}

fn read_u16(bytes: &[u8], offset: usize, endian: Endian) -> Result<u16> {
    let bytes = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| Error::Decode("EXIF 16-bit value is truncated".into()))?;
    Ok(match endian {
        Endian::Little => u16::from_le_bytes(bytes.try_into().expect("two bytes")),
        Endian::Big => u16::from_be_bytes(bytes.try_into().expect("two bytes")),
    })
}

fn read_u32(bytes: &[u8], offset: usize, endian: Endian) -> Result<u32> {
    let bytes = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| Error::Decode("EXIF 32-bit value is truncated".into()))?;
    Ok(match endian {
        Endian::Little => u32::from_le_bytes(bytes.try_into().expect("four bytes")),
        Endian::Big => u32::from_be_bytes(bytes.try_into().expect("four bytes")),
    })
}

fn append_u16(output: &mut Vec<u8>, value: u16, endian: Endian) {
    match endian {
        Endian::Little => output.extend_from_slice(&value.to_le_bytes()),
        Endian::Big => output.extend_from_slice(&value.to_be_bytes()),
    }
}

fn append_u32(output: &mut Vec<u8>, value: u32, endian: Endian) {
    match endian {
        Endian::Little => output.extend_from_slice(&value.to_le_bytes()),
        Endian::Big => output.extend_from_slice(&value.to_be_bytes()),
    }
}

fn write_u32(output: &mut [u8], offset: usize, value: u32, endian: Endian) -> Result<()> {
    let destination = output
        .get_mut(offset..offset + 4)
        .ok_or_else(|| Error::Decode("EXIF output offset is truncated".into()))?;
    match endian {
        Endian::Little => destination.copy_from_slice(&value.to_le_bytes()),
        Endian::Big => destination.copy_from_slice(&value.to_be_bytes()),
    }
    Ok(())
}
