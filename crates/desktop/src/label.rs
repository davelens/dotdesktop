//! Icon labels: the file name in white with a shadow, wrapped to two lines, drawn with ab_glyph.

use std::{path::PathBuf, process::Command};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

/// Label buffer width: the grid cell width.
pub const WIDTH: u32 = 96;
const MAX_TEXT: f32 = 90.0;
const SCALE: f32 = 13.0;
const MAX_LINES: usize = 2;
const SHADOW_ALPHA: f32 = 0.6;
const ELLIPSIS: char = '…';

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
    let width = |s: &str| {
        let mut prev = None;
        s.chars()
            .map(|c| {
                let id = scaled.glyph_id(c);
                let kern = prev.map_or(0.0, |p| scaled.kern(p, id));
                prev = Some(id);
                kern + scaled.h_advance(id)
            })
            .sum::<f32>()
    };
    let (lines, elided) = layout(name, MAX_TEXT, width);
    let line_height = scaled.height() + scaled.line_gap();
    // +1: room for the shadow.
    let height = (lines.len() as f32 * line_height).ceil() as u32 + 1;
    let (w, h) = (WIDTH as usize, height as usize);
    let mut coverage = vec![0f32; w * h];
    for (i, line) in lines.iter().enumerate() {
        let mut x = ((WIDTH as f32 - width(line)) / 2.0).max(0.0).floor();
        let baseline = scaled.ascent() + i as f32 * line_height;
        let mut prev = None;
        for c in line.chars() {
            let mut glyph = scaled.scaled_glyph(c);
            if let Some(p) = prev {
                x += scaled.kern(p, glyph.id);
            }
            prev = Some(glyph.id);
            glyph.position = point(x, baseline);
            x += scaled.h_advance(glyph.id);
            let Some(outline) = font.outline_glyph(glyph) else {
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

#[cfg(test)]
mod tests {
    use super::{compose, layout};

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
    fn compose_values() {
        assert_eq!(compose(1.0, 0.3), [255, 255, 255, 255]);
        assert_eq!(compose(0.0, 1.0), [0, 0, 0, 153]);
        assert_eq!(compose(0.5, 0.0), [128, 128, 128, 128]);
        assert_eq!(compose(0.0, 0.0), [0, 0, 0, 0]);
    }
}
