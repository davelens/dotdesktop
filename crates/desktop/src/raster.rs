//! Theme icon files (SVG, PNG) drawn to `wl_shm` ARGB8888 pixels.

use std::{error::Error, fs, path::Path};

use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform},
    usvg,
};

/// `size`×`size` ARGB8888 pixels of the icon, scaled to fit and centred; `None` with a warning on error.
pub fn load(path: &Path, size: u32) -> Option<Vec<u8>> {
    match render(path, size) {
        Ok(pixmap) => Some(rgba_to_argb8888(pixmap.data())),
        Err(e) => {
            eprintln!("warning: icon {}: {e}", path.display());
            None
        }
    }
}

fn render(path: &Path, size: u32) -> Result<Pixmap, Box<dyn Error>> {
    let data = fs::read(path)?;
    let mut pixmap = Pixmap::new(size, size).ok_or("icon size is zero")?;
    let side = size as f32;
    let fit = |w: f32, h: f32| {
        let scale = side / w.max(h);
        Transform::from_row(
            scale,
            0.0,
            0.0,
            scale,
            (side - w * scale) / 2.0,
            (side - h * scale) / 2.0,
        )
    };
    match path.extension().and_then(|e| e.to_str()) {
        Some("svg") => {
            let tree = usvg::Tree::from_data(
                &data,
                &usvg::Options::default(),
                &usvg::Resolvers::default(),
            )?;
            let s = tree.size();
            resvg::render(&tree, fit(s.width(), s.height()), &mut pixmap.as_mut());
        }
        Some("png") => {
            let png = Pixmap::decode_png(&data)?;
            let paint = PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..PixmapPaint::default()
            };
            let transform = fit(png.width() as f32, png.height() as f32);
            pixmap.draw_pixmap(0, 0, png.as_ref(), &paint, transform, None);
        }
        _ => return Err("not an SVG or PNG file".into()),
    }
    Ok(pixmap)
}

/// Premultiplied RGBA to little-endian ARGB8888 (bytes B, G, R, A).
pub fn rgba_to_argb8888(pixmap_bytes: &[u8]) -> Vec<u8> {
    pixmap_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| [b, g, r, a])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(rel: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/smoke/share/icons/hicolor")
            .join(rel)
    }

    fn centre(pixels: &[u8]) -> &[u8] {
        let i = (32 * 64 + 32) * 4;
        &pixels[i..i + 4]
    }

    #[test]
    fn half_transparent_pixel() {
        assert_eq!(
            rgba_to_argb8888(&[0x80, 0x40, 0x20, 0x80]),
            [0x20, 0x40, 0x80, 0x80]
        );
    }

    #[test]
    fn svg_fixture() {
        let pixels = load(&fixture("scalable/mimetypes/text-x-generic.svg"), 64).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(centre(&pixels), [0x69, 0xA2, 0x26, 0xFF]);
    }

    #[test]
    fn svg_fixture_at_physical_size() {
        let pixels = load(&fixture("scalable/mimetypes/text-x-generic.svg"), 85).unwrap();
        assert_eq!(pixels.len(), 85 * 85 * 4);
        let i = (42 * 85 + 42) * 4;
        assert_eq!(&pixels[i..i + 4], [0x69, 0xA2, 0x26, 0xFF]);
    }

    #[test]
    fn png_fixture_scaled() {
        let pixels = load(&fixture("48x48/places/folder.png"), 64).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(centre(&pixels), [0x28, 0x1C, 0xC0, 0xFF]);
    }

    #[test]
    fn not_an_icon() {
        assert_eq!(
            load(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
                64
            ),
            None
        );
    }
}
