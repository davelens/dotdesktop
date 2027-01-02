//! Theme icon files (SVG, PNG) drawn to `wl_shm` ARGB8888 pixels.

use std::{error::Error, fs, path::Path};

use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform},
    usvg,
};

/// `size`×`size` ARGB8888 pixels of the icon, scaled to fit and centred, in the hue of `tint`
/// (see [`tint`]); `None` with a warning on error.
pub fn load(path: &Path, size: u32, tint_rgb: Option<u32>) -> Option<Vec<u8>> {
    match render(path, size) {
        Ok(mut pixmap) => {
            if let Some(accent) = tint_rgb {
                tint(pixmap.data_mut(), accent);
            }
            Some(rgba_to_argb8888(pixmap.data()))
        }
        Err(e) => {
            eprintln!("warning: icon {}: {e}", path.display());
            None
        }
    }
}

/// Keep both shortcuts recognizable even without an installed icon theme.
pub fn builtin(name: &str, size: u32) -> Option<Vec<u8>> {
    let shape = match name {
        "computer" => {
            r##"<path fill="#bac5d2" d="M25 42h14v12h10v5H15v-5h10z"/><rect x="2" y="6" width="60" height="41" rx="5" fill="#334155"/><path fill="#58adf5" d="M6 10h52v32H6z"/>"##
        }
        "user-trash-full" => {
            r##"<g stroke="#64748b" stroke-width="2">
              <path fill="#fff" d="M10 23 6 9l13-5 10 17zM33 20l5-17 18 6-7 17z"/>
              <path fill="#94caff" d="m19 21 5-18 17 6-3 15z"/>
              <path fill="#dbe4ed" d="M11 20h42l-4 39H15zM7 17h50v6H7z"/>
              <path stroke-width="4" d="M22 28l2 24m8-24v24m10-24-2 24"/>
            </g>"##
        }
        "user-trash" => {
            r##"<path fill="#dbe4ed" stroke="#64748b" stroke-width="2" d="M11 17h42l-4 42H15zM7 11h50v6H7zM24 11V5h16v6"/><path stroke="#64748b" stroke-width="4" d="M22 24l2 28m8-28v28m10-28-2 28"/>"##
        }
        _ => return None,
    };
    let svg =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">{shape}</svg>"#);
    let pixels = render_bytes(svg.as_bytes(), Some("svg"), size).ok()?;
    Some(rgba_to_argb8888(pixels.data()))
}

fn render(path: &Path, size: u32) -> Result<Pixmap, Box<dyn Error>> {
    render_bytes(
        &fs::read(path)?,
        path.extension().and_then(|e| e.to_str()),
        size,
    )
}

fn render_bytes(data: &[u8], extension: Option<&str>, size: u32) -> Result<Pixmap, Box<dyn Error>> {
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
    match extension {
        Some("svg") => {
            let tree = usvg::Tree::from_data(
                data,
                &usvg::Options::default(),
                &usvg::Resolvers::default(),
            )?;
            let s = tree.size();
            resvg::render(&tree, fit(s.width(), s.height()), &mut pixmap.as_mut());
        }
        Some("png") => {
            let png = Pixmap::decode_png(data)?;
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

/// Pixels below this saturation (white, grey, black and their edges) keep their colour.
const TINT_MIN_SATURATION: f32 = 0.1;

/// Gives the coloured pixels of premultiplied RGBA `pixels` the hue of `accent` (0xAARRGGBB,
/// alpha ignored). The mean saturation and lightness of those pixels map to the accent's, the
/// others keep their order around it: the icon's main colour becomes the accent, its shading a
/// variation of it. Works for any icon theme, not only Adwaita's blues.
pub fn tint(pixels: &mut [u8], accent: u32) {
    let [_, ar, ag, ab] = accent.to_be_bytes();
    let (hue, to_s, to_l) = hsl([ar, ag, ab]);
    let coloured = |p: &[u8; 4]| {
        let (_, s, l) = hsl(unpremultiply(*p)?);
        (s >= TINT_MIN_SATURATION).then_some((s, l))
    };
    let (mut sum_s, mut sum_l, mut weight) = (0.0, 0.0, 0.0);
    for p in pixels.as_chunks::<4>().0 {
        if let Some((s, l)) = coloured(p) {
            let w = f32::from(p[3]);
            (sum_s, sum_l, weight) = (sum_s + s * w, sum_l + l * w, weight + w);
        }
    }
    if weight == 0.0 {
        return;
    }
    let (from_s, from_l) = (sum_s / weight, sum_l / weight);
    for p in pixels.as_chunks_mut::<4>().0 {
        if let Some((s, l)) = coloured(p) {
            let [r, g, b] = rgb(hue, remap(s, from_s, to_s), remap(l, from_l, to_l));
            let pm = |c: u8| (f32::from(c) * f32::from(p[3]) / 255.0).round() as u8;
            *p = [pm(r), pm(g), pm(b), p[3]];
        }
    }
}

/// Maps 0 → 0, `from` → `to`, 1 → 1, linear in between.
fn remap(x: f32, from: f32, to: f32) -> f32 {
    if x <= from {
        if from == 0.0 { to } else { x * to / from }
    } else {
        to + (x - from) * (1.0 - to) / (1.0 - from)
    }
}

/// Non-premultiplied RGB of a premultiplied RGBA pixel; `None` when transparent.
fn unpremultiply([r, g, b, a]: [u8; 4]) -> Option<[u8; 3]> {
    let un = |c: u8| (f32::from(c) * 255.0 / f32::from(a)).round().min(255.0) as u8;
    (a > 0).then(|| [un(r), un(g), un(b)])
}

/// Hue (0–6, in sixths of the circle), saturation and lightness (0–1).
fn hsl([r, g, b]: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h, s, l)
}

fn rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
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
    fn full_trash_has_visible_contents_without_a_theme() {
        for size in [64, 96] {
            let empty = builtin("user-trash", size).unwrap();
            let full = builtin("user-trash-full", size).unwrap();
            assert_eq!(full.len(), (size * size * 4) as usize);
            assert_ne!(empty, full);
        }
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
        let pixels = load(&fixture("scalable/mimetypes/text-x-generic.svg"), 64, None).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(centre(&pixels), [0x69, 0xA2, 0x26, 0xFF]);
    }

    #[test]
    fn svg_fixture_at_physical_size() {
        let pixels = load(&fixture("scalable/mimetypes/text-x-generic.svg"), 85, None).unwrap();
        assert_eq!(pixels.len(), 85 * 85 * 4);
        let i = (42 * 85 + 42) * 4;
        assert_eq!(&pixels[i..i + 4], [0x69, 0xA2, 0x26, 0xFF]);
    }

    #[test]
    fn png_fixture_scaled() {
        let pixels = load(&fixture("48x48/places/folder.png"), 64, None).unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(centre(&pixels), [0x28, 0x1C, 0xC0, 0xFF]);
    }

    /// One premultiplied RGBA pixel of non-premultiplied `rgb` at `alpha`.
    fn px(rgb: u32, alpha: u8) -> [u8; 4] {
        let [_, r, g, b] = rgb.to_be_bytes();
        let pm = |c: u8| (u32::from(c) * u32::from(alpha) / 255) as u8;
        [pm(r), pm(g), pm(b), alpha]
    }

    #[test]
    fn tint_one_colour_becomes_the_accent() {
        let mut pixels = [px(0x62a0ea, 255), px(0x62a0ea, 255)].concat();
        tint(&mut pixels, 0xFFFA_B387);
        assert_eq!(pixels, [px(0xfab387, 255), px(0xfab387, 255)].concat());
    }

    #[test]
    fn tint_keeps_grey_transparent_and_shading() {
        // Adwaita's folder: body #62a0ea, back #438de6, highlight #afd4ff; a white sheet.
        let mut pixels = [
            px(0x62a0ea, 255),
            px(0x438de6, 255),
            px(0xafd4ff, 255),
            px(0xffffff, 255),
            [0, 0, 0, 0],
            px(0x62a0ea, 0x80),
        ]
        .concat();
        tint(&mut pixels, 0xFFFA_B387);
        let at = |i: usize| <[u8; 4]>::try_from(&pixels[i * 4..i * 4 + 4]).unwrap();
        assert_eq!(at(3), px(0xffffff, 255));
        assert_eq!(at(4), [0, 0, 0, 0]);
        // Orange now: red channel highest; the back darker and the highlight lighter than the body.
        let sum = |p: [u8; 4]| p[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
        for i in [0, 1, 2] {
            assert!(
                at(i)[0] > at(i)[1] && at(i)[1] > at(i)[2],
                "pixel {i}: {:?}",
                at(i)
            );
        }
        assert!(sum(at(1)) < sum(at(0)) && sum(at(0)) < sum(at(2)));
        assert_eq!(at(5)[3], 0x80);
        assert!(at(5)[0] > at(5)[2]);
    }

    #[test]
    fn tint_without_colour_is_unchanged() {
        let before = [px(0x808080, 255), px(0x000000, 255)].concat();
        let mut pixels = before.clone();
        tint(&mut pixels, 0xFFFA_B387);
        assert_eq!(pixels, before);
    }

    #[test]
    fn png_fixture_tinted() {
        let pixels = load(&fixture("48x48/places/folder.png"), 64, Some(0xFF89_B4FA)).unwrap();
        // The red fixture folder in Mocha's blue: bytes B, G, R, A.
        assert_eq!(centre(&pixels), [0xFA, 0xB4, 0x89, 0xFF]);
    }

    #[test]
    fn not_an_icon() {
        assert_eq!(
            load(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"),
                64,
                None
            ),
            None
        );
    }
}
