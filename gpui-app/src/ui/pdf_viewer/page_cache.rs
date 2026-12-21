//! One viewer owns two rotating anonymous files. Only background workers
//! access them. Any I/O failure is a cache miss, so preview still works.
use super::{Arc, Frame, RenderImage, RgbaImage};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    sync::Mutex,
};

const SEGMENT_BYTES: u64 = 256 * 1024 * 1024;
pub(super) type Key = (usize, u32, i32); // page, exact scale bits, rotation

struct Entry {
    offset: u64,
    length: usize,
    width: u32,
    height: u32,
}

struct Segment {
    file: File,
    entries: HashMap<Key, Entry>,
}

#[derive(Default)]
struct Files {
    current: Option<Segment>,
    previous: Option<Segment>,
}

#[derive(Default)]
pub(super) struct PageCache(Mutex<Files>);

impl PageCache {
    fn read(&self, key: Key) -> Option<(Vec<u8>, u32, u32)> {
        let mut files = self.0.lock().ok()?;
        let Files { current, previous } = &mut *files;
        for segment in current.iter_mut().chain(previous) {
            if let Some(entry) = segment.entries.get(&key) {
                segment.file.seek(SeekFrom::Start(entry.offset)).ok()?;
                let mut bytes = vec![0; entry.length];
                segment.file.read_exact(&mut bytes).ok()?;
                return Some((bytes, entry.width, entry.height));
            }
        }
        None
    }

    pub(super) fn get(&self, key: Key) -> Option<Arc<RenderImage>> {
        let (bytes, w, h) = self.read(key)?;
        let mut image = RgbaImage::new(w, h);
        ZlibDecoder::new(bytes.as_slice())
            .read_exact(image.as_mut())
            .ok()?;
        Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
    }

    pub(super) fn put(&self, key: Key, image: &RenderImage, limit: u64) -> Option<()> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(image.as_bytes(0)?).ok()?;
        let bytes = encoder.finish().ok()?;
        let length = bytes.len();
        if length as u64 > limit {
            return None;
        }
        let size = image.size(0);
        let mut files = self.0.lock().ok()?;
        let mut offset = match files.current.as_mut() {
            Some(segment) => segment.file.seek(SeekFrom::End(0)).ok()?,
            None => 0,
        };
        if files.current.is_none() || offset + length as u64 > limit {
            let file = tempfile::tempfile().ok()?;
            files.previous = files.current.replace(Segment {
                file,
                entries: HashMap::new(),
            });
            offset = 0;
        }
        let segment = files.current.as_mut()?;
        segment.file.write_all(&bytes).ok()?;
        segment.entries.insert(
            key,
            Entry {
                offset,
                length,
                width: size.width.into(),
                height: size.height.into(),
            },
        );
        Some(())
    }

    pub(super) fn store(&self, key: Key, image: &RenderImage) {
        let _ = self.put(key, image, SEGMENT_BYTES);
    }
}

// Cheap, small fallback while the full bitmap is read back from disk.
pub(super) fn thumbnail(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let size = image.size(0);
    let (w, h) = (u32::from(size.width), u32::from(size.height));
    let step = w.max(h).div_ceil(128).max(1);
    let bytes = image.as_bytes(0)?;
    let small = RgbaImage::from_fn(w.div_ceil(step), h.div_ceil(step), |x, y| {
        let pos = ((y * step) as usize * w as usize + (x * step) as usize) * 4;
        image::Rgba(bytes[pos..pos + 4].try_into().unwrap())
    });
    Some(Arc::new(RenderImage::new(vec![Frame::new(small)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_exact_pixels_and_rotates_bounded_files() {
        let cache = PageCache::default();
        let image = RenderImage::new(vec![Frame::new(RgbaImage::from_fn(255, 130, |x, y| {
            image::Rgba([x as u8, y as u8, 42, 255])
        }))]);
        let key = (0, 1f32.to_bits(), 0);
        cache.put(key, &image, SEGMENT_BYTES).unwrap();
        let limit = cache.read(key).unwrap().0.len() as u64;
        assert_eq!(cache.get(key).unwrap().as_bytes(0), image.as_bytes(0));
        assert!(PageCache::default().get(key).is_none());
        assert!(cache.get((0, 2f32.to_bits(), 0)).is_none());
        assert!(cache.get((0, key.1, 90)).is_none());
        cache.put((1, key.1, 0), &image, limit).unwrap();
        assert!(cache.get(key).is_some());
        cache.put((2, key.1, 0), &image, limit).unwrap();
        assert!(cache.get(key).is_none());
        assert!(cache.get((1, key.1, 0)).is_some());
        assert!(thumbnail(&image).unwrap().as_bytes(0).unwrap().len() <= 128 * 128 * 4);
    }
}
