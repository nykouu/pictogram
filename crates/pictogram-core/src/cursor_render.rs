//! Drawing SVG cursors at a given size, the way Plasma's own converter does.

use crate::{
    xcursor::{Image, MAX_SIDE},
    Error, Result,
};

pub(crate) struct Svg(resvg::usvg::Tree);

impl Svg {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let options = resvg::usvg::Options::default();
        // Pictures linked from other files aren't read: a pack can come from anyone.
        let image_href = resvg::usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() };
        let resolvers = resvg::usvg::Resolvers { image_href };
        resvg::usvg::Tree::from_data(data, &options, &resolvers).map(Self).map_err(|e| Error::BadSvg(e.to_string()))
    }

    /// The canvas, in the SVG's own pixels.
    pub fn size(&self) -> (f64, f64) {
        let size = self.0.size();
        (f64::from(size.width()), f64::from(size.height()))
    }

    /// The picture for the cursor size `size`, from a drawing made for
    /// `nominal`. The hotspot is in the drawing's own pixels.
    pub fn render(&self, size: u32, nominal: f64, hotspot: (f64, f64), delay: u32) -> Result<Image> {
        let scale = f64::from(size) / nominal;
        let (w, h) = self.size();
        let (width, height) = ((w * scale).floor().max(1.0) as u32, (h * scale).floor().max(1.0) as u32);
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::BadCursor(crate::trf("it would be {0} by {1} pixels at size {2}", &[&width, &height, &size])));
        }
        let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).expect("the size is checked");
        let transform = resvg::tiny_skia::Transform::from_scale(scale as f32, scale as f32);
        resvg::render(&self.0, transform, &mut pixmap.as_mut());
        let mut rgba = Vec::with_capacity(pixmap.data().len());
        for px in pixmap.pixels() {
            let c = px.demultiply();
            rgba.extend([c.red(), c.green(), c.blue(), c.alpha()]);
        }
        let at = |n: f64, end: u32| ((n * scale).floor().max(0.0) as u32).min(end - 1);
        Ok(Image { size, width, height, hotspot: (at(hotspot.0, width), at(hotspot.1, height)), delay, rgba })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds each of Adwair's cursors from its SVGs and compares it with the
    /// file that Adwair ships. Set `ADWAIR_DIR` to run it.
    #[test]
    fn adwairs_cursors_come_out_the_same() {
        let Some(root) = std::env::var_os("ADWAIR_DIR").map(std::path::PathBuf::from) else { return };
        let (svg_dir, x_dir) = (root.join("src/cursors_scalable"), root.join("src/cursors"));
        let (mut cursors, mut worst, mut total, mut count, mut hotspots_off) = (0, 0.0f64, 0.0, 0, 0);
        for entry in std::fs::read_dir(&svg_dir).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_symlink() {
                continue;
            }
            let name = entry.file_name().into_string().unwrap();
            let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(entry.path().join("metadata.json")).unwrap()).unwrap();
            let shipped = crate::xcursor::by_size(crate::xcursor::read(&std::fs::read(x_dir.join(&name)).unwrap()).unwrap());
            let frames: Vec<_> = meta
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let svg = Svg::parse(&std::fs::read(entry.path().join(f["filename"].as_str().unwrap())).unwrap()).unwrap();
                    let n = |k: &str| f[k].as_f64().unwrap_or(0.0);
                    (svg, n("nominal_size"), (n("hotspot_x"), n("hotspot_y")), n("delay") as u32)
                })
                .collect();
            for (size, theirs) in &shipped {
                assert_eq!(theirs.len(), frames.len(), "{name} at {size}: frames");
                for (frame, (svg, nominal, hotspot, delay)) in theirs.iter().zip(&frames) {
                    let ours = svg.render(*size, *nominal, *hotspot, *delay).unwrap();
                    assert_eq!((ours.width, ours.height, ours.delay), (frame.width, frame.height, frame.delay), "{name} at {size}");
                    // Adwair rounds hotspots up or down from one cursor to the next. This
                    // rounds down, as the format's description and Plasma do.
                    let near = |a: u32, b: u32| a.abs_diff(b) <= 1;
                    assert!(near(ours.hotspot.0, frame.hotspot.0) && near(ours.hotspot.1, frame.hotspot.1), "{name} at {size}");
                    hotspots_off += usize::from(ours.hotspot != frame.hotspot);
                    // Renderers differ a little at the edges of shapes.
                    let diff: u64 = ours.rgba.iter().zip(&frame.rgba).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
                    let mean = diff as f64 / ours.rgba.len() as f64;
                    worst = worst.max(mean);
                    total += mean;
                    count += 1;
                }
            }
            cursors += 1;
        }
        println!(
            "{cursors} cursors, {count} pictures, {hotspots_off} hotspots a pixel off, mean difference {:.3}, worst {worst:.3} of 255",
            total / f64::from(count)
        );
        // Only the edges of shapes differ, most at the smallest sizes.
        assert!(cursors > 30 && total / f64::from(count) < 3.0 && worst < 15.0);
    }
}
