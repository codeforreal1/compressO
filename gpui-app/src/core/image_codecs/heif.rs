//! The Windows libheif CLI enumerates all visible images. Hide non-primary
//! items in the private decoder input, leaving references, alpha channels,
//! orientation and the user's original file intact.
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::Path,
};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid HEIF item metadata")
}

fn read<const N: usize>(file: &mut File, region: &mut Range<u64>) -> io::Result<[u8; N]> {
    if region.end.saturating_sub(region.start) < N as u64 {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(region.start))?;
    let mut data = [0; N];
    file.read_exact(&mut data)?;
    region.start += N as u64;
    Ok(data)
}

// Skip media payloads without allocating memory proportional to the file size.
fn find_box(file: &mut File, region: &mut Range<u64>, kind: &[u8; 4]) -> io::Result<Range<u64>> {
    while region.start < region.end {
        let start = region.start;
        let size = u32::from_be_bytes(read(file, region)?);
        let name = read::<4>(file, region)?;
        let len = match size {
            0 => region.end - start,
            1 => u64::from_be_bytes(read(file, region)?),
            n => u64::from(n),
        };
        let end = start.checked_add(len).ok_or_else(invalid)?;
        if end < region.start || end > region.end {
            return Err(invalid());
        }
        let payload = region.start..end;
        region.start = end;
        if &name == kind {
            return Ok(payload);
        }
    }
    Err(invalid())
}

fn item_id(file: &mut File, region: &mut Range<u64>, wide: bool) -> io::Result<u32> {
    if wide {
        Ok(u32::from_be_bytes(read(file, region)?))
    } else {
        Ok(u16::from_be_bytes(read(file, region)?).into())
    }
}

pub(super) fn select_primary(copy: &Path) -> io::Result<()> {
    let mut file = File::options().read(true).write(true).open(copy)?;
    let mut root = 0..file.metadata()?.len();
    let mut meta = find_box(&mut file, &mut root, b"meta")?;
    read::<4>(&mut file, &mut meta)?;
    let mut primary = find_box(&mut file, &mut meta.clone(), b"pitm")?;
    let version = read::<4>(&mut file, &mut primary)?[0];
    let id = item_id(&mut file, &mut primary, version != 0)?;
    let mut info = find_box(&mut file, &mut meta, b"iinf")?;
    let version = read::<4>(&mut file, &mut info)?[0];
    let count = item_id(&mut file, &mut info, version != 0)?;
    let mut found = false;
    for _ in 0..count {
        let mut item = find_box(&mut file, &mut info, b"infe")?;
        let [version, _, _, flags] = read::<4>(&mut file, &mut item)?;
        let flag_offset = item.start - 1;
        if item_id(&mut file, &mut item, version >= 3)? == id {
            found = true;
        } else if flags & 1 == 0 {
            // ISO BMFF ItemInfoEntry flag bit 0 marks a hidden item.
            file.seek(SeekFrom::Start(flag_offset))?;
            file.write_all(&[flags | 1])?;
        }
    }
    if !found {
        return Err(invalid());
    }
    Ok(())
}
