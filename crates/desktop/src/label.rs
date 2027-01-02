//! Icon labels: the file name in white with a shadow, wrapped to two lines, drawn with ab_glyph.
//! Also the context menu pixels (`render_menu`).

use std::{ops::Range, path::PathBuf, process::Command};

use ab_glyph::{Font, FontRef, PxScale, PxScaleFont, ScaleFont, point};

use crate::{menu, theme::Theme};

/// Label width in logical pixels: the grid cell width.
pub const WIDTH: u32 = 96;
const MAX_TEXT: f32 = 90.0;
/// Font size in logical pixels.
const FONT_PX: f32 = 14.0;
const MAX_LINES: usize = 2;
const SHADOW_ALPHA: f32 = 0.6;
const ELLIPSIS: char = '…';
/// Edit look: white space on each side of the text; `WIDTH - 2 * EDIT_PAD` is `MAX_TEXT`.
const EDIT_PAD: u32 = 3;

/// The font file of `family` (the theme's `fontFamily`), else of `sans-serif`, through
/// `fc-match` in a child process; fontconfig falls back to its best match.
pub fn find_font(family: Option<&str>) -> Option<PathBuf> {
    let pattern = family.map_or("sans-serif".into(), font_pattern);
    let output = Command::new("fc-match")
        .args(["--format=%{file}", &pattern])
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

/// Physical pixels of `logical` pixels at `scale` (in 120ths, as `wp_fractional_scale_v1`),
/// rounded half up as the protocol asks.
pub fn scaled(logical: u32, scale: u32) -> u32 {
    (logical * scale + 60) / 120
}

/// The text is laid out in logical pixels, so the line breaks are the same at each scale, and
/// drawn in physical pixels.
pub struct Label {
    /// Premultiplied little-endian ARGB8888, `width × buffer_height` physical pixels.
    pub pixels: Vec<u8>,
    pub width: u32,
    pub buffer_height: u32,
    /// Logical height; the logical width is `WIDTH`.
    pub height: u32,
    pub lines: usize,
    pub elided: bool,
}

/// The font at the logical size (for the layout) and at the physical size (for drawing).
fn fonts<'a>(
    font: &'a FontRef<'a>,
    scale: u32,
) -> (PxScaleFont<&'a FontRef<'a>>, PxScaleFont<&'a FontRef<'a>>) {
    let physical = FONT_PX * scale as f32 / 120.0;
    (
        font.as_scaled(PxScale::from(FONT_PX)),
        font.as_scaled(PxScale::from(physical)),
    )
}

pub fn render(font: &FontRef, name: &str, scale: u32) -> Label {
    let (logical, scaled) = fonts(font, scale);
    let (lines, elided) = layout(name, MAX_TEXT, |s| advance(&logical, s.chars()));
    // +1: room for the shadow.
    let line_height = logical.height() + logical.line_gap();
    let height = (lines.len() as f32 * line_height).ceil() as u32 + 1;
    let (w, h) = (
        self::scaled(WIDTH, scale) as usize,
        self::scaled(height, scale) as usize,
    );
    let line_height = scaled.height() + scaled.line_gap();
    let mut coverage = vec![0f32; w * h];
    for (i, line) in lines.iter().enumerate() {
        let x = ((w as f32 - advance(&scaled, line.chars())) / 2.0)
            .max(0.0)
            .floor();
        let baseline = scaled.ascent() + i as f32 * line_height;
        draw_line(&scaled, line.chars(), (x, baseline), w, &mut coverage);
    }
    // The shadow is 1 logical pixel down and right.
    let d = self::scaled(1, scale).max(1) as usize;
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let shadow = if x >= d && y >= d {
                coverage[(y - d) * w + x - d]
            } else {
                0.0
            };
            pixels.extend_from_slice(&compose(coverage[y * w + x], shadow));
        }
    }
    Label {
        pixels,
        width: w as u32,
        buffer_height: h as u32,
        height,
        lines: lines.len(),
        elided,
    }
}

/// The edit look of a label: black left-aligned text and a 1 px caret on opaque white, wrapped
/// by chars without a line limit. A `selection` has `accent` at 25 % under its chars (libadwaita's
/// text selection) and no caret.
pub fn render_edit(
    font: &FontRef,
    chars: &[char],
    caret: usize,
    selection: Option<Range<usize>>,
    accent: u32,
    scale: u32,
) -> Label {
    let (logical, scaled) = fonts(font, scale);
    let lines = wrap(chars, MAX_TEXT, |s| advance(&logical, s.iter().copied()));
    let line_height = logical.height() + logical.line_gap();
    let height = EDIT_PAD * 2 + (lines.len() as f32 * line_height).ceil() as u32;
    let (w, h) = (
        self::scaled(WIDTH, scale) as usize,
        self::scaled(height, scale) as usize,
    );
    let line_height = scaled.height() + scaled.line_gap();
    let pad = self::scaled(EDIT_PAD, scale) as f32;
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
    let x_at = |line: &Range<usize>, end: usize| {
        (pad + advance(&scaled, chars[line.start..end].iter().copied())) as usize
    };
    let rows = |i: usize| {
        let top = pad + i as f32 * line_height;
        top as usize..((top + line_height).ceil() as usize).min(h)
    };
    let mut selected = vec![false; w * h];
    match &selection {
        Some(sel) => {
            for (i, line) in lines.iter().enumerate() {
                let (a, b) = (sel.start.max(line.start), sel.end.min(line.end));
                if a < b {
                    for y in rows(i) {
                        selected[y * w + x_at(line, a).min(w)..y * w + x_at(line, b).min(w)]
                            .fill(true);
                    }
                }
            }
        }
        None => {
            let (i, line) = (lines.iter().enumerate())
                .rfind(|(_, line)| line.start <= caret)
                .expect("wrap gives at least one line");
            let caret_w = self::scaled(1, scale).max(1) as usize;
            let x = x_at(line, caret).min(w - caret_w);
            for y in rows(i) {
                coverage[y * w + x..y * w + x + caret_w].fill(1.0);
            }
        }
    }
    let [_, ar, ag, ab] = accent.to_be_bytes();
    let tint = |c: u8| 255.0 - (255.0 - f32::from(c)) * 0.25;
    let select_bg = [tint(ab), tint(ag), tint(ar)];
    let pixels = (coverage.iter().zip(&selected))
        .flat_map(|(&c, &sel)| {
            let bg = if sel { select_bg } else { [255.0; 3] };
            let [b, g, r] = bg.map(|v| (v * (1.0 - c)).round() as u8);
            [b, g, r, 255]
        })
        .collect();
    Label {
        pixels,
        width: w as u32,
        buffer_height: h as u32,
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

/// A family name as a fontconfig pattern: `\`, `-`, `:` and `,` are escaped.
fn font_pattern(family: &str) -> String {
    family
        .chars()
        .flat_map(|c| match c {
            '\\' | '-' | ':' | ',' => vec!['\\', c],
            c => vec![c],
        })
        .collect()
}

/// Menu text left edge.
const MENU_TEXT_X: f32 = 13.0;

/// Opaque ARGB `color` as bytes B, G, R, A.
fn bgra(color: u32) -> [u8; 4] {
    let [_, r, g, b] = color.to_be_bytes();
    [b, g, r, 0xff]
}

/// The context menu: premultiplied ARGB8888, `menu::WIDTH × (2 + ITEM_H * n)` logical pixels at
/// `scale`; the theme's background with a 1 px border, one label per row in the text colour, the
/// `hovered` row in the hover colour. `None` font: no text.
pub fn render_menu(
    font: Option<&FontRef>,
    labels: &[&str],
    scale: u32,
    theme: &Theme,
    hovered: Option<usize>,
) -> Vec<u8> {
    let f = scale as f32 / 120.0;
    let (w, h) = (
        scaled(menu::WIDTH as u32, scale) as usize,
        scaled(2 + menu::ITEM_H as u32 * labels.len() as u32, scale) as usize,
    );
    let mut coverage = vec![0f32; w * h];
    if let Some(font) = font {
        let (_, scaled) = fonts(font, scale);
        let item_h = menu::ITEM_H as f32 * f;
        // descent is negative: the text block is ascent - descent high.
        let pad = (item_h - (scaled.ascent() - scaled.descent())) / 2.0;
        for (i, label) in labels.iter().enumerate() {
            let baseline = f + item_h * i as f32 + pad + scaled.ascent();
            draw_line(
                &scaled,
                label.chars(),
                ((MENU_TEXT_X * f).round(), baseline.round()),
                w,
                &mut coverage,
            );
        }
    }
    // The hovered row's physical rows, between the borders.
    let hover = hovered.map(|r| {
        let top = 1 + menu::ITEM_H as u32 * r as u32;
        scaled(top, scale) as usize..scaled(top + menu::ITEM_H as u32, scale) as usize
    });
    panel(w, h, coverage, theme, scale, |_, y| {
        if hover.as_ref().is_some_and(|rows| rows.contains(&y)) {
            theme.menu_hover
        } else {
            theme.menu_bg
        }
    })
}

pub fn render_confirmation(
    font: &FontRef,
    labels: &[&str],
    scale: u32,
    theme: &Theme,
    hovered: Option<usize>,
) -> Vec<u8> {
    let px = |v: i32| scaled(v as u32, scale) as usize;
    let (w, h) = (px(menu::DIALOG.0), px(menu::DIALOG.1));
    let mut coverage = vec![0f32; w * h];
    let (_, font) = fonts(font, scale);
    let mut center = |s: &str, x: usize, y: usize| {
        let left = x as f32 - advance(&font, s.chars()) / 2.0;
        let baseline = y as f32 + (font.ascent() + font.descent()) / 2.0;
        draw_line(
            &font,
            s.chars(),
            (left.round(), baseline.round()),
            w,
            &mut coverage,
        );
    };
    center("Empty Trash?", w / 2, px(23));
    center("Permanently delete all items", w / 2, px(48));
    center("in your home trash?", w / 2, px(66));
    let top = px(menu::BUTTON_Y.start);
    let bottom = px(menu::BUTTON_Y.end);
    let buttons = menu::BUTTONS.map(|(l, r)| (px(l), px(r)));
    for ((left, right), label) in buttons.iter().zip(labels) {
        center(label, (left + right) / 2, (top + bottom) / 2);
    }
    let b = px(1).max(1);
    panel(w, h, coverage, theme, scale, |x, y| {
        if (top..bottom).contains(&y) {
            for (i, (left, right)) in buttons.iter().copied().enumerate() {
                if (left..right).contains(&x) {
                    if x < left + b || x >= right - b || y < top + b || y >= bottom - b {
                        return theme.menu_border;
                    }
                    if hovered == Some(i) {
                        return theme.menu_hover;
                    }
                }
            }
        }
        theme.menu_bg
    })
}

fn panel(
    w: usize,
    h: usize,
    coverage: Vec<f32>,
    theme: &Theme,
    scale: u32,
    background: impl Fn(usize, usize) -> u32,
) -> Vec<u8> {
    let b = scaled(1, scale).max(1) as usize;
    let (border, text) = (bgra(theme.menu_border), bgra(theme.menu_text));
    let mut pixels = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            if x < b || y < b || x >= w - b || y >= h - b {
                pixels.extend_from_slice(&border);
            } else {
                let bg = bgra(background(x, y));
                let c = coverage[y * w + x];
                let mix =
                    |i: usize| (bg[i] as f32 + (text[i] as f32 - bg[i] as f32) * c).round() as u8;
                pixels.extend_from_slice(&[mix(0), mix(1), mix(2), 255]);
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
    use super::{compose, font_pattern, layout, render_menu, scaled, wrap};
    use crate::theme::Theme;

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
    fn scaled_rounds_half_up() {
        assert_eq!(scaled(96, 120), 96);
        assert_eq!(scaled(96, 160), 128);
        assert_eq!(scaled(64, 160), 85);
        assert_eq!(scaled(64, 180), 96);
        assert_eq!(scaled(1, 160), 1);
        assert_eq!(scaled(3, 140), 4);
    }

    #[test]
    fn menu_pixels_at_scale_2() {
        let pixels = render_menu(None, &["Open", "Cut"], 240, &Theme::default(), None);
        assert_eq!(pixels.len(), 320 * 116 * 4);
        let at = |x: usize, y: usize| &pixels[(y * 320 + x) * 4..][..4];
        for (x, y) in [(0, 0), (1, 1), (318, 114), (319, 115)] {
            assert_eq!(at(x, y), [0xbc, 0xbf, 0xc0, 0xff], "({x}, {y})");
        }
        assert_eq!(at(160, 30), [0xff; 4]);
    }

    #[test]
    fn menu_pixels_without_font() {
        let pixels = render_menu(None, &["Open", "Cut"], 120, &Theme::default(), None);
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
    fn menu_pixels_themed_with_hover() {
        let theme = Theme {
            menu_bg: 0xFF1E_1E2E,
            menu_border: 0xFF58_5B70,
            menu_hover: 0xFF45_475A,
            ..Theme::default()
        };
        let pixels = render_menu(None, &["Open", "Cut"], 120, &theme, Some(1));
        let at = |x: usize, y: usize| &pixels[(y * 160 + x) * 4..][..4];
        assert_eq!(at(0, 0), [0x70, 0x5b, 0x58, 0xff]);
        assert_eq!(at(80, 15), [0x2e, 0x1e, 0x1e, 0xff]);
        assert_eq!(at(80, 28), [0x2e, 0x1e, 0x1e, 0xff]);
        assert_eq!(at(80, 29), [0x5a, 0x47, 0x45, 0xff]);
        assert_eq!(at(80, 56), [0x5a, 0x47, 0x45, 0xff]);
        assert_eq!(at(80, 57), [0x70, 0x5b, 0x58, 0xff]);
    }

    #[test]
    fn font_pattern_escapes() {
        assert_eq!(font_pattern("Inter"), "Inter");
        assert_eq!(font_pattern("Noto Sans-CJK:x,y"), "Noto Sans\\-CJK\\:x\\,y");
    }

    #[test]
    fn compose_values() {
        assert_eq!(compose(1.0, 0.3), [255, 255, 255, 255]);
        assert_eq!(compose(0.0, 1.0), [0, 0, 0, 153]);
        assert_eq!(compose(0.5, 0.0), [128, 128, 128, 128]);
        assert_eq!(compose(0.0, 0.0), [0, 0, 0, 0]);
    }
}
