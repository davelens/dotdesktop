//! Icon labels: the file name in white with a shadow, wrapped to two lines, drawn with ab_glyph.
//! Also the context menu pixels (`render_menu`).

use std::{ops::Range, path::PathBuf, process::Command};

use ab_glyph::{Font, FontRef, PxScale, PxScaleFont, ScaleFont, point};

use crate::menu;

/// Label buffer width: the grid cell width.
pub const WIDTH: u32 = 96;
const MAX_TEXT: f32 = 90.0;
const SCALE: f32 = 13.0;
const MAX_LINES: usize = 2;
const SHADOW_ALPHA: f32 = 0.6;
const ELLIPSIS: char = '…';
/// Edit look: white space on each side of the text; `WIDTH - 2 * EDIT_PAD` is `MAX_TEXT`.
const EDIT_PAD: u32 = 3;

/// The font file of fontconfig's `sans-serif`, through `fc-match` in a child process.
pub fn find_font() -> Option<PathBuf> {
    // shortcut: fixed sans-serif pattern, read the user's GTK font setting when another font is needed
    let output = Command::new("fc-match")
        .args(["--format=%{file}", "sans-serif"])
        .output();
    let reason = match output {
        Err(e) => format!("fc-match: {e}"),
        Ok(out) if !out.status.success() => format!("fc-match {}", out.status),
        Ok(out) => {
            let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            if path.is_absolute() {
                return Some(path);
            }
            format!("fc-match gave '{}'", path.display())
        }
    };
    eprintln!("warning: no font: {reason}");
    None
}

pub struct Label {
    /// Premultiplied little-endian ARGB8888, `WIDTH × height`.
    pub pixels: Vec<u8>,
    pub height: u32,
    pub lines: usize,
    pub elided: bool,
}

pub fn render(font: &FontRef, name: &str) -> Label {
    let scaled = font.as_scaled(PxScale::from(SCALE));
    let width = |s: &str| advance(&scaled, s.chars());
    let (lines, elided) = layout(name, MAX_TEXT, width);
    let line_height = scaled.height() + scaled.line_gap();
    // +1: room for the shadow.
    let height = (lines.len() as f32 * line_height).ceil() as u32 + 1;
    let (w, h) = (WIDTH as usize, height as usize);
    let mut coverage = vec![0f32; w * h];
    for (i, line) in lines.iter().enumerate() {
        let x = ((WIDTH as f32 - width(line)) / 2.0).max(0.0).floor();
        let baseline = scaled.ascent() + i as f32 * line_height;
        draw_line(&scaled, line.chars(), (x, baseline), w, &mut coverage);
    }
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let shadow = if x > 0 && y > 0 {
                coverage[(y - 1) * w + x - 1]
            } else {
                0.0
            };
            pixels.extend_from_slice(&compose(coverage[y * w + x], shadow));
        }
    }
    Label {
        pixels,
        height,
        lines: lines.len(),
        elided,
    }
}

/// The edit look of a label: black left-aligned text and a 1 px caret on opaque white, wrapped
/// by chars without a line limit.
pub fn render_edit(font: &FontRef, chars: &[char], caret: usize) -> Label {
    let scaled = font.as_scaled(PxScale::from(SCALE));
    let width = |s: &[char]| advance(&scaled, s.iter().copied());
    let lines = wrap(chars, MAX_TEXT, width);
    let line_height = scaled.height() + scaled.line_gap();
    let pad = EDIT_PAD as f32;
    let height = EDIT_PAD * 2 + (lines.len() as f32 * line_height).ceil() as u32;
    let (w, h) = (WIDTH as usize, height as usize);
    let mut coverage = vec![0f32; w * h];
    for (i, line) in lines.iter().enumerate() {
        let baseline = pad + scaled.ascent() + i as f32 * line_height;
        draw_line(
            &scaled,
            chars[line.clone()].iter().copied(),
            (pad, baseline),
            w,
            &mut coverage,
        );
    }
    let (i, line) = (lines.iter().enumerate())
        .rfind(|(_, line)| line.start <= caret)
        .expect("wrap gives at least one line");
    let x = ((pad + width(&chars[line.start..caret])) as usize).min(w - 1);
    let top = pad + i as f32 * line_height;
    for y in top as usize..((top + line_height).ceil() as usize).min(h) {
        coverage[y * w + x] = 1.0;
    }
    let pixels = (coverage.iter())
        .flat_map(|&c| {
            let v = (255.0 * (1.0 - c)).round() as u8;
            [v, v, v, 255]
        })
        .collect();
    Label {
        pixels,
        height,
        lines: lines.len(),
        elided: false,
    }
}

/// The advance width of `chars` with kerning.
fn advance(scaled: &PxScaleFont<&FontRef>, chars: impl Iterator<Item = char>) -> f32 {
    let mut prev = None;
    chars
        .map(|c| {
            let id = scaled.glyph_id(c);
            let kern = prev.map_or(0.0, |p| scaled.kern(p, id));
            prev = Some(id);
            kern + scaled.h_advance(id)
        })
        .sum()
}

/// Adds the glyph coverage of one line that starts at `(x, baseline)` to `coverage`, `w` wide.
fn draw_line(
    scaled: &PxScaleFont<&FontRef>,
    chars: impl Iterator<Item = char>,
    (mut x, baseline): (f32, f32),
    w: usize,
    coverage: &mut [f32],
) {
    let h = coverage.len() / w;
    let mut prev = None;
    for c in chars {
        let mut glyph = scaled.scaled_glyph(c);
        if let Some(p) = prev {
            x += scaled.kern(p, glyph.id);
        }
        prev = Some(glyph.id);
        glyph.position = point(x, baseline);
        x += scaled.h_advance(glyph.id);
        let Some(outline) = scaled.font.outline_glyph(glyph) else {
            continue;
        };
        let min = outline.px_bounds().min;
        outline.draw(|gx, gy, c| {
            let (px, py) = (min.x as i32 + gx as i32, min.y as i32 + gy as i32);
            if (0..w as i32).contains(&px) && (0..h as i32).contains(&py) {
                let cell = &mut coverage[py as usize * w + px as usize];
                *cell = (*cell + c).min(1.0);
            }
        });
    }
}

/// Menu text left edge.
const MENU_TEXT_X: f32 = 13.0;
/// Menu border colour #c0bfbc, bytes B, G, R, A.
const MENU_BORDER: [u8; 4] = [0xbc, 0xbf, 0xc0, 0xff];

/// The context menu: premultiplied ARGB8888, `menu::WIDTH × (2 + ITEM_H * n)`; opaque white with a
/// 1 px border, one black label per row. `None` font: no text.
pub fn render_menu(font: Option<&FontRef>, labels: &[&str]) -> Vec<u8> {
    let (w, h) = (
        menu::WIDTH as usize,
        2 + menu::ITEM_H as usize * labels.len(),
    );
    let mut coverage = vec![0f32; w * h];
    if let Some(font) = font {
        let scaled = font.as_scaled(PxScale::from(SCALE));
        // descent is negative: the text block is ascent - descent high.
        let pad = (menu::ITEM_H as f32 - (scaled.ascent() - scaled.descent())) / 2.0;
        for (i, label) in labels.iter().enumerate() {
            let baseline = (1 + menu::ITEM_H * i as i32) as f32 + pad + scaled.ascent();
            draw_line(
                &scaled,
                label.chars(),
                (MENU_TEXT_X, baseline.round()),
                w,
                &mut coverage,
            );
        }
    }
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                pixels.extend_from_slice(&MENU_BORDER);
            } else {
                let v = (255.0 * (1.0 - coverage[y * w + x])).round() as u8;
                pixels.extend_from_slice(&[v, v, v, 255]);
            }
        }
    }
    pixels
}

/// White `text` coverage over a black `shadow`, premultiplied, bytes B, G, R, A.
fn compose(text: f32, shadow: f32) -> [u8; 4] {
    let a = text + SHADOW_ALPHA * shadow * (1.0 - text);
    let [c, a] = [text, a].map(|v| (255.0 * v).round() as u8);
    [c, c, c, a]
}

/// Greedy line breaking of `text` into at most two lines no wider than `max`; the `bool` tells
/// whether the end was cut off and replaced by "…".
// shortcut: no shaping or font fallback, use a shaping crate when names in complex scripts or missing glyphs matter
fn layout(text: &str, max: f32, width: impl Fn(&str) -> f32) -> (Vec<String>, bool) {
    let chars: Vec<char> = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let string = |s: &[char]| s.iter().collect::<String>();
    // Longest prefix of `s`, of at least one char, that fits `max`.
    let fit = |s: &[char]| {
        (2..=s.len())
            .take_while(|&n| width(&string(&s[..n])) <= max)
            .last()
            .unwrap_or(1)
    };
    let mut lines = Vec::new();
    let (mut start, mut second) = (0, 0);
    while start < chars.len() && lines.len() < MAX_LINES {
        second = start;
        let rest = &chars[start..];
        let n = fit(rest);
        let (end, next) = if n == rest.len() || rest[n] == ' ' {
            (n, n + 1)
        } else if let Some(space) = rest[..n].iter().rposition(|&c| c == ' ') {
            (space, space + 1)
        } else {
            (n, n)
        };
        lines.push(string(&rest[..end]));
        start = (start + next).min(chars.len());
    }
    if start >= chars.len() {
        return (lines, false);
    }
    let rest = &chars[second..];
    let line = (0..=rest.len())
        .rev()
        .map(|n| string(&rest[..n]).trim_end().to_string() + &ELLIPSIS.to_string())
        .find(|line| width(line) <= max)
        .unwrap_or_else(|| ELLIPSIS.to_string());
    lines[MAX_LINES - 1] = line;
    (lines, true)
}

/// Edit lines: each one the longest prefix of the rest that fits `max`, at least one char; no
/// break at spaces and no char dropped, so each caret index has one place. Empty text: `[0..0]`.
fn wrap(chars: &[char], max: f32, width: impl Fn(&[char]) -> f32) -> Vec<Range<usize>> {
    let mut lines = vec![];
    let mut start = 0;
    while start < chars.len() || lines.is_empty() {
        let rest = &chars[start..];
        let n = (2..=rest.len())
            .take_while(|&n| width(&rest[..n]) <= max)
            .last()
            .unwrap_or(rest.len().min(1));
        lines.push(start..start + n);
        start += n;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{compose, layout, render_menu, wrap};

    fn lay(text: &str) -> (Vec<String>, bool) {
        layout(text, 90.0, |s| 10.0 * s.chars().count() as f32)
    }

    #[test]
    fn short_name_one_line() {
        assert_eq!(lay("b.txt"), (vec!["b.txt".into()], false));
    }

    #[test]
    fn breaks_at_space() {
        assert_eq!(lay("icon file.txt").0, ["icon", "file.txt"]);
    }

    #[test]
    fn breaks_inside_word_without_space() {
        assert_eq!(lay("abcdefghijklmno").0, ["abcdefghi", "jklmno"]);
    }

    #[test]
    fn two_full_lines_not_elided() {
        assert_eq!(
            lay("aaaa bbbb cccc dddd"),
            (vec!["aaaa bbbb".into(), "cccc dddd".into()], false)
        );
    }

    #[test]
    fn third_line_is_elided() {
        assert_eq!(
            lay("aaaa bbbb cccc dddd eeee"),
            (vec!["aaaa bbbb".into(), "cccc ddd…".into()], true)
        );
    }

    #[test]
    fn control_chars_become_spaces() {
        assert_eq!(lay("a\nb").0, ["a b"]);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn wrap_edit_lines() {
        let wrap10 = |chars: &[char]| wrap(chars, 90.0, |s| 10.0 * s.len() as f32);
        assert_eq!(wrap10(&['x'; 20]), [0..9, 9..18, 18..20]);
        assert_eq!(wrap10(&[]), [0..0]);
        let chars: Vec<char> = "ab cd".chars().collect();
        assert_eq!(wrap10(&chars), [0..5]);
    }

    #[test]
    fn menu_pixels_without_font() {
        let pixels = render_menu(None, &["Open", "Cut"]);
        assert_eq!(pixels.len(), 160 * 58 * 4);
        let at = |x: usize, y: usize| &pixels[(y * 160 + x) * 4..][..4];
        for (x, y) in [(0, 0), (159, 57), (80, 0)] {
            assert_eq!(at(x, y), [0xbc, 0xbf, 0xc0, 0xff], "({x}, {y})");
        }
        for (x, y) in [(80, 15), (80, 29)] {
            assert_eq!(at(x, y), [0xff; 4], "({x}, {y})");
        }
    }

    #[test]
    fn compose_values() {
        assert_eq!(compose(1.0, 0.3), [255, 255, 255, 255]);
        assert_eq!(compose(0.0, 1.0), [0, 0, 0, 153]);
        assert_eq!(compose(0.5, 0.0), [128, 128, 128, 128]);
        assert_eq!(compose(0.0, 0.0), [0, 0, 0, 0]);
    }
}
