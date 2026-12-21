use fv_core::{Error, Result};

#[derive(Debug, Clone)]
pub struct Mask {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Mask {
    pub fn opacity(&self, x: u32, y: u32) -> Option<u8> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.pixels
            .get(y as usize * self.width as usize + x as usize)
            .copied()
    }
}

pub fn read_masks(input: &[u8]) -> Result<Vec<Option<Mask>>> {
    if input.len() < 26 || &input[..9] != b"gimp xcf " {
        return Err(Error::Decode("invalid XCF header".into()));
    }
    let version = parse_version(&input[9..13])?;
    let offset_size = if version >= 11 { 8 } else { 4 };
    let mut cursor = 26_usize;
    if version >= 4 {
        cursor = cursor
            .checked_add(4)
            .ok_or_else(|| Error::Decode("XCF header overflow".into()))?;
    }
    skip_properties(input, &mut cursor)?;
    let mut layer_offsets = Vec::new();
    loop {
        let offset = read_offset(input, &mut cursor, offset_size)? as usize;
        if offset == 0 {
            break;
        }
        layer_offsets.push(offset);
    }
    let mut masks = Vec::with_capacity(layer_offsets.len());
    for offset in layer_offsets {
        let mut cursor = offset;
        skip_bytes(input, &mut cursor, 12)?;
        let name_length = be_u32(input, &mut cursor)? as usize;
        if name_length == 0 {
            return Err(Error::Decode("XCF layer name length is zero".into()));
        }
        skip_bytes(input, &mut cursor, name_length)?;
        skip_properties(input, &mut cursor)?;
        let _hierarchy = read_offset(input, &mut cursor, offset_size)?;
        let mask_offset = read_offset(input, &mut cursor, offset_size)? as usize;
        masks.push(if mask_offset == 0 {
            None
        } else {
            Some(read_mask(input, mask_offset, offset_size)?)
        });
    }
    Ok(masks)
}

fn read_mask(input: &[u8], offset: usize, offset_size: usize) -> Result<Mask> {
    let mut cursor = offset;
    let width = be_u32(input, &mut cursor)?;
    let height = be_u32(input, &mut cursor)?;
    let channels = be_u32(input, &mut cursor)?;
    if channels != 1 {
        return Err(Error::Unsupported(format!(
            "XCF mask has {channels} channels instead of one"
        )));
    }
    let level_offset = read_offset(input, &mut cursor, offset_size)? as usize;
    let mut level_cursor = level_offset;
    if be_u32(input, &mut level_cursor)? != width || be_u32(input, &mut level_cursor)? != height {
        return Err(Error::Decode("XCF mask level dimensions disagree".into()));
    }
    let tiles_x = width.div_ceil(64);
    let tiles_y = height.div_ceil(64);
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::Decode("XCF mask dimensions overflow".into()))?;
    let mut pixels = vec![0_u8; pixel_count];
    for tile_y in 0..tiles_y {
        for tile_x in 0..tiles_x {
            let tile_offset = read_offset(input, &mut level_cursor, offset_size)? as usize;
            decode_tile(
                input,
                tile_offset,
                width,
                height,
                tile_x,
                tile_y,
                &mut pixels,
            )?;
        }
    }
    Ok(Mask {
        width,
        height,
        pixels,
    })
}

fn decode_tile(
    input: &[u8],
    offset: usize,
    width: u32,
    height: u32,
    tile_x: u32,
    tile_y: u32,
    pixels: &mut [u8],
) -> Result<()> {
    let origin_x = tile_x * 64;
    let origin_y = tile_y * 64;
    let tile_width = (origin_x + 64).min(width) - origin_x;
    let tile_height = (origin_y + 64).min(height) - origin_y;
    let tile_pixels = tile_width * tile_height;
    let mut cursor = offset;
    let mut index = 0_u32;
    while index < tile_pixels {
        let determinant = read_u8(input, &mut cursor)?;
        if determinant < 127 {
            let run = u32::from(determinant) + 1;
            let value = read_u8(input, &mut cursor)?;
            write_run(
                pixels,
                width,
                origin_x,
                origin_y,
                tile_width,
                tile_height,
                index,
                run,
                value,
            )?;
            index += run;
        } else if determinant == 127 {
            let run = u32::from(be_u16(input, &mut cursor)?);
            let value = read_u8(input, &mut cursor)?;
            write_run(
                pixels,
                width,
                origin_x,
                origin_y,
                tile_width,
                tile_height,
                index,
                run,
                value,
            )?;
            index += run;
        } else {
            let run = if determinant == 128 {
                u32::from(be_u16(input, &mut cursor)?)
            } else {
                256 - u32::from(determinant)
            };
            for _ in 0..run {
                let value = read_u8(input, &mut cursor)?;
                write_run(
                    pixels,
                    width,
                    origin_x,
                    origin_y,
                    tile_width,
                    tile_height,
                    index,
                    1,
                    value,
                )?;
                index += 1;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_run(
    pixels: &mut [u8],
    width: u32,
    origin_x: u32,
    origin_y: u32,
    tile_width: u32,
    tile_height: u32,
    index: u32,
    run: u32,
    value: u8,
) -> Result<()> {
    if index + run > tile_width * tile_height {
        return Err(Error::Decode("XCF mask RLE run exceeds its tile".into()));
    }
    for offset in 0..run {
        let position = index + offset;
        let x = origin_x + position % tile_width;
        let y = origin_y + position / tile_width;
        let target = y as usize * width as usize + x as usize;
        let pixel = pixels
            .get_mut(target)
            .ok_or_else(|| Error::Decode("XCF mask RLE run exceeds the canvas".into()))?;
        *pixel = value;
    }
    Ok(())
}

fn parse_version(bytes: &[u8]) -> Result<u16> {
    if bytes == b"file" {
        return Ok(0);
    }
    if bytes.first() == Some(&b'v') {
        return std::str::from_utf8(&bytes[1..])
            .ok()
            .and_then(|version| version.parse().ok())
            .ok_or_else(|| Error::Decode("invalid XCF version".into()));
    }
    Err(Error::Decode("unknown XCF version".into()))
}

fn skip_properties(input: &[u8], cursor: &mut usize) -> Result<()> {
    loop {
        let kind = be_u32(input, cursor)?;
        let length = be_u32(input, cursor)? as usize;
        skip_bytes(input, cursor, length)?;
        if kind == 0 {
            return Ok(());
        }
    }
}

fn skip_bytes(input: &[u8], cursor: &mut usize, count: usize) -> Result<()> {
    let end = cursor
        .checked_add(count)
        .ok_or_else(|| Error::Decode("XCF offset overflow".into()))?;
    if end > input.len() {
        return Err(Error::Decode("XCF structure is truncated".into()));
    }
    *cursor = end;
    Ok(())
}

fn read_offset(input: &[u8], cursor: &mut usize, size: usize) -> Result<u64> {
    match size {
        4 => Ok(u64::from(be_u32(input, cursor)?)),
        8 => {
            let bytes = take(input, cursor, 8)?;
            Ok(u64::from_be_bytes(
                bytes.try_into().expect("eight-byte offset"),
            ))
        }
        _ => Err(Error::Unsupported("unsupported XCF offset size".into())),
    }
}

fn be_u32(input: &[u8], cursor: &mut usize) -> Result<u32> {
    let bytes = take(input, cursor, 4)?;
    Ok(u32::from_be_bytes(
        bytes.try_into().expect("four-byte integer"),
    ))
}

fn be_u16(input: &[u8], cursor: &mut usize) -> Result<u16> {
    let bytes = take(input, cursor, 2)?;
    Ok(u16::from_be_bytes(
        bytes.try_into().expect("two-byte integer"),
    ))
}

fn read_u8(input: &[u8], cursor: &mut usize) -> Result<u8> {
    let byte = *input
        .get(*cursor)
        .ok_or_else(|| Error::Decode("XCF data is truncated".into()))?;
    *cursor += 1;
    Ok(byte)
}

fn take<'a>(input: &'a [u8], cursor: &mut usize, count: usize) -> Result<&'a [u8]> {
    let end = cursor
        .checked_add(count)
        .ok_or_else(|| Error::Decode("XCF offset overflow".into()))?;
    let bytes = input
        .get(*cursor..end)
        .ok_or_else(|| Error::Decode("XCF data is truncated".into()))?;
    *cursor = end;
    Ok(bytes)
}
