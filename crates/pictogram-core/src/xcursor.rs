//! The Xcursor file format: every size of a cursor, each with its hotspot and
//! animation frames, in one file.

use std::collections::BTreeMap;

use crate::{Error, Result};

const MAGIC: &[u8; 4] = b"Xcur";
const IMAGE: u32 = 0xfffd_0002;
const FILE_HEADER: u32 = 16;
const IMAGE_HEADER: u32 = 36;
/// The format allows nothing larger.
pub(crate) const MAX_SIDE: u32 = 0x7fff;

/// One picture of a cursor at one size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    /// The size that the user picks, which the picture may be larger than.
    pub size: u32,
    pub width: u32,
    pub height: u32,
    pub hotspot: (u32, u32),
    /// Milliseconds until the next frame.
    pub delay: u32,
    /// Straight, not premultiplied, RGBA.
    pub rgba: Vec<u8>,
}

impl Image {
    fn pixel_count(&self) -> usize {
        self.width as usize * self.height as usize
    }
}

pub(crate) fn read(data: &[u8]) -> Result<Vec<Image>> {
    let bad = |what: &str| Error::BadCursor(what.to_owned());
    let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("four bytes")));
    if data.get(..4) != Some(MAGIC) {
        return Err(bad(crate::tr("it isn't an Xcursor file")));
    }
    let header = word(4).ok_or_else(|| bad(crate::tr("it is cut short")))? as usize;
    let count = word(12).ok_or_else(|| bad(crate::tr("it is cut short")))? as usize;
    let mut images = Vec::new();
    for i in 0..count.min(data.len() / 12) {
        let entry = header + i * 12;
        let (Some(kind), Some(position)) = (word(entry), word(entry + 8)) else { return Err(bad(crate::tr("its table is cut short"))) };
        if kind != IMAGE {
            continue;
        }
        let at = position as usize;
        let field = |n: usize| word(at + 4 * n).ok_or_else(|| bad(crate::tr("an image is cut short")));
        if field(1)? != IMAGE {
            return Err(bad(crate::tr("its table points to the wrong place")));
        }
        let (size, width, height) = (field(2)?, field(4)?, field(5)?);
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(bad(crate::tr("an image has an impossible size")));
        }
        let start = at + field(0)? as usize;
        let bytes = data.get(start..start + width as usize * height as usize * 4).ok_or_else(|| bad(crate::tr("an image is cut short")))?;
        let mut rgba = Vec::with_capacity(bytes.len());
        for px in bytes.as_chunks::<4>().0 {
            // Stored as premultiplied ARGB in a little-endian word: B, G, R, A.
            let a = u32::from(px[3]);
            let straight = |c: u8| (u32::from(c) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
            rgba.extend([straight(px[2]), straight(px[1]), straight(px[0]), px[3]]);
        }
        let (x, y, delay) = (field(6)?, field(7)?, field(8)?);
        images.push(Image { size, width, height, hotspot: (x.min(width - 1), y.min(height - 1)), delay, rgba });
    }
    if images.is_empty() {
        return Err(bad(crate::tr("it holds no pictures")));
    }
    Ok(images)
}

pub(crate) fn write(images: &[Image]) -> Vec<u8> {
    let count = images.len() as u32;
    let mut out = Vec::with_capacity(16 + images.iter().map(|i| 48 + i.pixel_count() * 4).sum::<usize>());
    let put = |out: &mut Vec<u8>, n: u32| out.extend(n.to_le_bytes());
    out.extend(MAGIC);
    for n in [FILE_HEADER, 0x1_0000, count] {
        put(&mut out, n);
    }
    let mut position = FILE_HEADER + 12 * count;
    for image in images {
        for n in [IMAGE, image.size, position] {
            put(&mut out, n);
        }
        position += IMAGE_HEADER + image.pixel_count() as u32 * 4;
    }
    for image in images {
        let fields = [IMAGE_HEADER, IMAGE, image.size, 1, image.width, image.height, image.hotspot.0, image.hotspot.1, image.delay];
        for n in fields {
            put(&mut out, n);
        }
        for px in image.rgba.as_chunks::<4>().0 {
            let a = u32::from(px[3]);
            let pre = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
            out.extend([pre(px[2]), pre(px[1]), pre(px[0]), px[3]]);
        }
    }
    out
}

/// The sizes in a file, smallest first, with each one's frames.
pub(crate) fn by_size(images: Vec<Image>) -> BTreeMap<u32, Vec<Image>> {
    let mut sizes: BTreeMap<u32, Vec<Image>> = BTreeMap::new();
    for image in images {
        sizes.entry(image.size).or_default().push(image);
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back() {
        let image = |size, delay| Image { size, width: 2, height: 1, hotspot: (1, 0), delay, rgba: vec![255, 0, 0, 255, 10, 20, 30, 128] };
        let images = vec![image(24, 40), image(24, 40), image(48, 0)];
        let data = write(&images);
        assert_eq!(read(&data).unwrap(), images);
        assert_eq!(by_size(images).into_iter().map(|(s, i)| (s, i.len())).collect::<Vec<_>>(), [(24, 2), (48, 1)]);
        for cut in [3, 20, 60, data.len() - 1] {
            assert!(matches!(read(&data[..cut]), Err(Error::BadCursor(_))), "cut at {cut}");
        }
    }
}
