//! KakaoTalk Windows Unicode clipboard records and the visible chat-room list parser.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use crate::win32_image::Frame;

#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn message_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?is)^\[(?P<sender>.+?)\] \[(?P<time>(?:(?:오전|오후|AM|PM) )?\d{1,2}:\d{2}(?: (?:AM|PM))?)\](?: (?P<body>[\s\S]*))?$",
        )
        .unwrap()
    })
}

fn date_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:[-─━]+ *)?(?:\d{4}년 \d{1,2}월 \d{1,2}일(?: [월화수목금토일]요일)?|(?:(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday),? )?(?:January|February|March|April|May|June|July|August|September|October|November|December) \d{1,2}, \d{4}|\d{4}[./-] *\d{1,2}[./-] *\d{1,2}\.?)(?: *[-─━]+)?$",
        )
        .unwrap()
    })
}

fn system_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?:님이 (?:들어왔습니다|나갔습니다|초대했습니다)\.|삭제된 메시지입니다\.|This message was deleted\.)$")
            .unwrap()
    })
}

fn photo_count_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^사진 \d+장$").unwrap())
}

fn attachment_type(body: &str) -> Option<&'static str> {
    match body {
        "사진" | "Photo" | "Image" => Some("image"),
        "동영상" | "Video" => Some("video"),
        "이모티콘" | "Emoticon" => Some("emoticon"),
        "음성메시지" | "Voice Message" => Some("audio"),
        "파일" | "File" => Some("file"),
        _ if body.starts_with("파일: ") || body.starts_with("File: ") => Some("file"),
        _ if photo_count_regex().is_match(body) => Some("image"),
        _ => None,
    }
}

pub fn transcript_rows(text: &str) -> Vec<Value> {
    let separator = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut records: Vec<&str> = text.split(separator).collect();
    if records.last() == Some(&"") {
        records.pop();
    }
    let msg_re = message_regex();
    let date_re = date_regex();
    let sys_re = system_regex();

    let mut date: Option<String> = None;
    let mut rows: Vec<Value> = Vec::new();

    for line in records {
        let matched = msg_re.captures(line);
        let is_date = date_re.is_match(line);
        let is_system = sys_re.is_match(line);

        if matched.is_none()
            && !is_date
            && !is_system
            && separator == "\n"
            && rows
                .last()
                .and_then(|r| r.get("sender"))
                .and_then(|s| s.as_str())
                .is_some()
        {
            if let Some(last) = rows.last_mut().and_then(|r| r.as_object_mut()) {
                let prev = last
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                last.insert("text".to_string(), Value::String(format!("{prev}\n{line}")));
            }
            continue;
        }
        if is_date {
            date = Some(line.to_string());
        }
        let (kind, sender, time_text, body) = if let Some(caps) = matched {
            let s = caps.name("sender").map(|m| m.as_str().to_string());
            let t = caps.name("time").map(|m| m.as_str().to_string());
            let b = caps
                .name("body")
                .map(|m| m.as_str().to_string())
                .unwrap_or_default();
            ("text", s, t, b)
        } else {
            (
                if is_date { "date" } else { "unclassified" },
                None,
                None,
                line.to_string(),
            )
        };
        let row_index = rows.len();
        rows.push(json!({
            "rowIndex": row_index,
            "kind": kind,
            "sender": sender,
            "timeText": time_text,
            "dateText": date,
            "text": body,
            "attachments": [],
            "links": [],
            "axParts": [],
        }));
    }

    for row in &mut rows {
        let is_text = row.get("kind").and_then(|v| v.as_str()) == Some("text");
        if !is_text {
            continue;
        }
        let body = row
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(att_type) = attachment_type(&body) {
            if let Some(obj) = row.as_object_mut() {
                obj.insert("kind".to_string(), json!("attachment"));
                obj.insert(
                    "attachments".to_string(),
                    json!([{
                        "type": att_type,
                        "description": body,
                        "title": Value::Null,
                        "textSource": "clipboard_marker",
                    }]),
                );
            }
        }
    }
    rows
}

pub fn badge_present(frame: &Frame, top: usize, bottom: usize, dpi: u32) -> bool {
    let scale = dpi as f64 / 96.0;
    let left = frame.width.saturating_sub((57.0 * scale).round() as usize);
    let right = frame
        .width
        .saturating_sub((13.0 * scale).round() as usize)
        .max(left);
    let mut occupied = 0usize;
    for y in top..bottom.min(frame.height) {
        for x in left..right.min(frame.width) {
            let (b, g, r) = frame.pixel(x, y);
            if r >= 205 && (r as i32) >= (g as i32) + 65 && (r as i32) >= (b as i32) + 55 {
                occupied += 1;
            }
        }
    }
    occupied >= (14.0 * scale * scale).round() as usize
}

pub fn self_badge_present(frame: &Frame, top: usize, bottom: usize, dpi: u32) -> bool {
    let scale = dpi as f64 / 96.0;
    let left = (79.0 * scale).round() as usize;
    let right = frame.width.min((96.0 * scale).round() as usize);
    let upper = top.max(top + (18.0 * scale).round() as usize);
    let lower = bottom.min(top + (35.0 * scale).round() as usize).min(frame.height);
    if right <= left || lower <= upper {
        return false;
    }
    let mut slate = 0usize;
    for y in upper..lower {
        for x in left..right {
            let (b, g, r) = frame.pixel(x, y);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            if (55..=125).contains(&r)
                && (60..=130).contains(&g)
                && (65..=140).contains(&b)
                && b >= r
                && (mx - mn) <= 28
            {
                slate += 1;
            }
        }
    }
    if slate < (80.0 * scale * scale).round() as usize {
        return false;
    }
    let core_left = (83.0 * scale).round() as usize;
    let core_right = frame.width.min((92.0 * scale).round() as usize);
    let core_top = top.max(top + (22.0 * scale).round() as usize);
    let core_bottom = bottom
        .min(top + (30.0 * scale).round() as usize)
        .min(frame.height);
    let mut glyph = 0usize;
    for y in core_top..core_bottom {
        for x in core_left..core_right {
            let (b, g, r) = frame.pixel(x, y);
            if b >= 230 && g >= 230 && r >= 230 {
                glyph += 1;
            }
        }
    }
    glyph >= ((6.0 * scale * scale).round() as usize).max(4)
}

#[derive(Debug, Clone)]
pub struct RoomItem {
    pub row_index: usize,
    /// OCR'd room name. Empty when OCR found no name line: the row is still listed (its
    /// avatar marks a room), so a short or odd preview cannot hide a room from `rooms`.
    pub name: String,
    pub preview: Option<String>,
    pub unread: bool,
    pub is_self: Option<bool>,
    pub point: (i32, i32),
    /// Fingerprint of the row's avatar and name pixels (see `row_fingerprint`). `open_room_row`
    /// checks it right before the click, which also covers rows whose name OCR failed.
    pub row_hash: String,
}

impl RoomItem {
    pub fn to_public_json(&self) -> Value {
        json!({
            "rowIndex": self.row_index,
            "name": if self.name.is_empty() { Value::Null } else { json!(self.name) },
            "preview": self.preview,
            "unread": self.unread,
            "isSelf": self.is_self,
            "rowHash": self.row_hash,
            "textExact": false,
            "source": "windows_ocr",
        })
    }
}

/// Length of a `rowHash`: a 64-bit avatar signature and a 192-bit name signature, in hex.
pub const ROW_HASH_HEX_LEN: usize = 64;
/// Bits a row's avatar / name signature may differ by and still count as the same row.
/// Same-row noise (hover or selection tint, rounding) stays far below these; another room in
/// the slot differs by far more, unless both avatar and name look alike.
const ROW_HASH_AVATAR_TOLERANCE: u32 = 6;
const ROW_HASH_NAME_TOLERANCE: u32 = 8;

fn luma(p: (u8, u8, u8)) -> u64 {
    // Frame pixels are (b, g, r).
    (p.2 as u64 * 299 + p.1 as u64 * 587 + p.0 as u64 * 114) / 1000
}

fn ink(p: (u8, u8, u8), bg: (u8, u8, u8)) -> u64 {
    let d = (p.0 as i32 - bg.0 as i32)
        .abs()
        .max((p.1 as i32 - bg.1 as i32).abs())
        .max((p.2 as i32 - bg.2 as i32).abs());
    (d as u64).saturating_sub(6)
}

/// Difference-hash bits of a `cols+1` x `rows` grid of cell means over `[x0,x1) x [y0,y1)`:
/// bit = the cell is clearly denser than its right neighbour. Means, not sums: integer cell
/// edges make neighbouring cells a pixel wider or narrower. A hover tint scales a row's ink
/// together, and the comparison is by ratio, so the tint leaves the bits alone.
fn dhash_bits<F>(
    frame: &Frame,
    (x0, x1): (usize, usize),
    (y0, y1): (usize, usize),
    cols: usize,
    rows: usize,
    clip_right: usize,
    value: F,
) -> Vec<bool>
where
    F: Fn(usize, usize) -> u64,
{
    let cells_x = cols + 1;
    let width = x1.saturating_sub(x0).max(cells_x);
    let height = y1.saturating_sub(y0).max(rows);
    let mut bits = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        let cy0 = y0 + height * r / rows;
        let cy1 = y0 + height * (r + 1) / rows;
        let mut means = Vec::with_capacity(cells_x);
        for c in 0..cells_x {
            let cx0 = x0 + width * c / cells_x;
            let cx1 = x0 + width * (c + 1) / cells_x;
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in cy0..cy1.min(frame.height) {
                for x in cx0..cx1.min(frame.width).min(clip_right) {
                    sum += value(x, y);
                    count += 1;
                }
            }
            // x16 keeps fractions of a level.
            means.push(if count == 0 { 0 } else { sum * 16 / count });
        }
        for c in 0..cols {
            let (left, right) = (means[c], means[c + 1]);
            bits.push(left > right + right / 16 + 32);
        }
    }
    bits
}

/// The text lines of one room row, found from pixels rather than from OCR: runs of pixel rows
/// in `[x0, x1)` (left of the time column) that hold ink against the row's own background,
/// as `(top, bottom)` frame rows. The first is the room name; any below are the preview. Where
/// the name sits depends on the row (it is lower without a preview line), so this, not a fixed
/// offset, decides which OCR text is the name.
pub fn text_lines(
    frame: &Frame,
    top: usize,
    bottom: usize,
    (x0, x1): (usize, usize),
    bg_x: usize,
    scale: f64,
) -> Vec<(usize, usize)> {
    if frame.width == 0 {
        return Vec::new();
    }
    let bx = bg_x.min(frame.width - 1);
    let gap = ((3.0 * scale).round() as usize).max(2);
    let min_height = ((3.0 * scale).round() as usize).max(2);
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    for y in top..bottom.min(frame.height) {
        let bg = frame.pixel(bx, y);
        let inked = (x0..x1.min(frame.width))
            .filter(|&x| ink(frame.pixel(x, y), bg) > 48)
            .take(2)
            .count();
        if inked < 2 {
            continue;
        }
        run = Some(match run {
            Some((start, end)) if y - end <= gap => (start, y + 1),
            Some(done) => {
                lines.push(done);
                (y, y + 1)
            }
            None => (y, y + 1),
        });
    }
    lines.extend(run);
    lines.retain(|&(start, end)| end - start >= min_height);
    lines
}

fn bits_hex(bits: &[bool]) -> String {
    bits.chunks(4)
        .map(|nibble| {
            let v = nibble.iter().fold(0u32, |acc, &b| (acc << 1) | b as u32);
            char::from_digit(v, 16).unwrap_or('0')
        })
        .collect()
}

/// A signature of one room row, from the pixels that identify the room: the avatar and the name
/// line (`name_center`, from `text_lines`) left of the time column. The preview, time and unread
/// badge are left out, so a new message in the same room keeps it, while another room sliding
/// into the slot changes it. Name pixels are measured against the row's own background
/// (sampled at `bg_x` on each line), so a hover or selection tint does not change them.
/// Compare signatures with `row_hash_matches`, never with `==`: antialiased edges can flip a bit.
pub fn row_fingerprint(
    frame: &Frame,
    midpoint: usize,
    name_center: usize,
    avatar_x: (usize, usize),
    name_x: (usize, usize),
    bg_x: usize,
    scale: f64,
) -> String {
    let px = |v: f64| (v * scale).round() as usize;
    if frame.width == 0 || frame.height == 0 {
        return "0".repeat(ROW_HASH_HEX_LEN);
    }
    let bx = bg_x.min(frame.width - 1);

    let inset = px(3.0);
    let ax0 = avatar_x.0 + inset;
    let ax1 = avatar_x.1.saturating_sub(inset).max(ax0 + 9);
    let half = px(20.0);
    let avatar = dhash_bits(
        frame,
        (ax0, ax1),
        (midpoint.saturating_sub(half), midpoint + half),
        8,
        8,
        usize::MAX,
        |x, y| luma(frame.pixel(x, y)),
    );

    let (name_left, name_right) = name_x;
    let name_half = px(9.0).max(4);
    let name = dhash_bits(
        frame,
        (name_left, name_left + 49 * px(3.0).max(1)),
        (name_center.saturating_sub(name_half), name_center + name_half),
        48,
        4,
        name_right,
        |x, y| ink(frame.pixel(x, y), frame.pixel(bx, y)),
    );
    let mut out = bits_hex(&avatar);
    out.push_str(&bits_hex(&name));
    out
}

fn parse_row_hash(h: &str) -> Option<(u64, [u64; 3])> {
    if h.len() != ROW_HASH_HEX_LEN || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let word = |i: usize| u64::from_str_radix(&h[i * 16..(i + 1) * 16], 16).ok();
    Some((word(0)?, [word(1)?, word(2)?, word(3)?]))
}

/// Whether `rowHash` has the shape `row_fingerprint` produces.
pub fn row_hash_is_valid(h: &str) -> bool {
    parse_row_hash(h).is_some()
}

/// Whether two row signatures describe the same room row (see `row_fingerprint`).
pub fn row_hash_matches(expected: &str, actual: &str) -> bool {
    match (parse_row_hash(expected), parse_row_hash(actual)) {
        (Some((ea, en)), Some((aa, an))) => {
            let name_diff: u32 = en.iter().zip(an.iter()).map(|(a, b)| (a ^ b).count_ones()).sum();
            (ea ^ aa).count_ones() <= ROW_HASH_AVATAR_TOLERANCE && name_diff <= ROW_HASH_NAME_TOLERANCE
        }
        _ => false,
    }
}

/// Drops the "나" self-badge misread ("0 ", "O ", "ㅇ ") from the front of a self-chat name.
fn strip_self_prefix(name: String, is_self: bool) -> String {
    if is_self && (name.starts_with("0 ") || name.starts_with("O ") || name.starts_with("ㅇ ")) {
        let stripped = name.chars().skip(2).collect::<String>().trim_start().to_string();
        if !stripped.is_empty() {
            return stripped;
        }
    }
    name
}

/// `[x0, x1) x [y0, y1)` of `source` redrawn for OCR: each pixel's difference from its row's
/// background (`background(y)`) as gray on white, inside a white `margin`.
fn text_on_white<B>(
    source: &Frame,
    (x0, x1): (usize, usize),
    (y0, y1): (usize, usize),
    background: B,
    margin: usize,
) -> Frame
where
    B: Fn(usize) -> (u8, u8, u8),
{
    let x1 = x1.min(source.width).max(x0);
    let y1 = y1.min(source.height).max(y0);
    let width = x1 - x0 + 2 * margin;
    let height = y1 - y0 + 2 * margin;
    let mut data = vec![255u8; width * height * 4];
    for px in data.chunks_exact_mut(4) {
        px[3] = 0;
    }
    for y in y0..y1 {
        let bg = background(y);
        for x in x0..x1 {
            let p = source.pixel(x, y);
            let d = (p.0 as i32 - bg.0 as i32)
                .abs()
                .max((p.1 as i32 - bg.1 as i32).abs())
                .max((p.2 as i32 - bg.2 as i32).abs());
            // Stretch a little: text on a gray hover background has less contrast.
            let v = 255 - (d * 5 / 4).min(255) as u8;
            let i = ((y - y0 + margin) * width + (x - x0 + margin)) * 4;
            data[i] = v;
            data[i + 1] = v;
            data[i + 2] = v;
        }
    }
    Frame::new(width, height, data)
}

/// The right end of the text that starts at `x0`, over the pixel rows `[y0, y1)`: the last
/// inked column (against each row's own background) before a blank stretch of `gap` columns.
/// The gap keeps the time column out: a date there ("2025-12-05") reaches left of `x1`.
fn ink_right(
    frame: &Frame,
    (y0, y1): (usize, usize),
    (x0, x1): (usize, usize),
    bg_x: usize,
    gap: usize,
) -> Option<usize> {
    if frame.width == 0 {
        return None;
    }
    let bx = bg_x.min(frame.width - 1);
    let y1 = y1.min(frame.height);
    let backgrounds: Vec<(u8, u8, u8)> = (y0..y1).map(|y| frame.pixel(bx, y)).collect();
    let mut rightmost: Option<usize> = None;
    for x in x0..x1.min(frame.width) {
        if x - rightmost.unwrap_or(x0) > gap {
            break;
        }
        if (y0..y1).any(|y| ink(frame.pixel(x, y), backgrounds[y - y0]) > 48) {
            rightmost = Some(x);
        }
    }
    rightmost
}

/// The rows of the room list as centre lines, from the avatar runs and the row pitch. Rows are
/// evenly spaced, but an avatar is only found where its pixels differ from the background, so a
/// pale or mostly white profile picture is found in part or not at all. So: the pitch comes from
/// neighbouring full avatars; a partial avatar inside the list is snapped onto that spacing; and
/// a slot with no avatar between two rows (or past the last one) is a row when `has_text` finds
/// text in it. Avatar runs cut by the frame edge keep their own centre, as before.
pub fn row_centers<T>(
    frame: &Frame,
    avatars: &[(usize, usize)],
    expected_height: usize,
    scale: f64,
    has_text: T,
) -> (usize, Vec<usize>)
where
    T: Fn(usize, usize) -> bool,
{
    if avatars.is_empty() {
        return (expected_height, Vec::new());
    }
    let mut heights: Vec<usize> = avatars.iter().map(|(a, b)| b - a).collect();
    heights.sort_unstable();
    let typical = heights[heights.len() / 2];
    let slack = ((4.0 * scale).round() as usize).max(2);
    let inside = |&(a, b): &(usize, usize)| a > 0 && b < frame.height;
    let full = |r: &(usize, usize)| inside(r) && (r.1 - r.0).abs_diff(typical) <= slack;
    let mid = |&(a, b): &(usize, usize)| (a + b) as f64 / 2.0;

    let expected = expected_height as f64;
    let mut steps: Vec<f64> = avatars
        .windows(2)
        .filter(|w| full(&w[0]) && full(&w[1]))
        .map(|w| mid(&w[1]) - mid(&w[0]))
        .filter(|d| *d >= 0.8 * expected && *d <= 1.25 * expected)
        .collect();
    steps.sort_by(|a, b| a.total_cmp(b));
    let pitch = steps.get(steps.len() / 2).copied().unwrap_or(expected);

    // Snap partial avatars inside the list onto the spacing of the nearest full one.
    let mut centers: Vec<f64> = Vec::with_capacity(avatars.len());
    for (i, run) in avatars.iter().enumerate() {
        let m = mid(run);
        if full(run) || !inside(run) {
            centers.push(m);
            continue;
        }
        let anchor = avatars[..i]
            .iter()
            .rev()
            .chain(avatars[i + 1..].iter())
            .filter(|r| full(r))
            .map(mid)
            .min_by(|a, b| (a - m).abs().total_cmp(&(b - m).abs()));
        let snapped = anchor.map(|a| a + ((m - a) / pitch).round() * pitch);
        centers.push(match snapped {
            Some(sn) if (sn - m).abs() <= 0.3 * pitch => sn,
            _ => m,
        });
    }

    let half = pitch / 2.0;
    let text_at = |c: f64| {
        let top = (c - half).max(0.0) as usize;
        let bottom = ((c + half) as usize).min(frame.height);
        bottom > top && has_text(top, bottom)
    };
    let edge = 12.0 * scale;
    let mut rows: Vec<f64> = Vec::with_capacity(centers.len() + 4);
    // Above the first avatar.
    let mut above = Vec::new();
    let mut c = centers[0] - pitch;
    while c - edge >= 0.0 && text_at(c) {
        above.push(c);
        c -= pitch;
    }
    rows.extend(above.into_iter().rev());
    // Between avatars: only where the gap is a whole number of rows.
    for (i, &m) in centers.iter().enumerate() {
        if let Some(&prev) = centers[..i].last() {
            let gap = m - prev;
            let k = (gap / pitch).round();
            if k >= 2.0 && (gap - k * pitch).abs() <= 0.15 * pitch {
                for j in 1..k as usize {
                    let c = prev + gap * j as f64 / k;
                    if text_at(c) {
                        rows.push(c);
                    }
                }
            }
        }
        rows.push(m);
    }
    // Below the last avatar.
    let mut c = centers[centers.len() - 1] + pitch;
    while c + edge <= frame.height as f64 && text_at(c) {
        rows.push(c);
        c += pitch;
    }
    let pitch_px = pitch.round().max(1.0) as usize;
    let mut out: Vec<usize> = Vec::with_capacity(rows.len());
    for c in rows {
        let c = c.round().max(0.0) as usize;
        if out.last().map_or(true, |&last| c > last + pitch_px / 2) {
            out.push(c);
        }
    }
    (pitch_px, out)
}

pub fn room_items<F>(frame: &Frame, mut recognize: F, dpi: u32) -> Vec<RoomItem>
where
    F: FnMut(&Frame) -> Vec<OcrLine>,
{
    let scale = dpi as f64 / 96.0;
    let expected_height = (70.0 * scale).round() as usize;
    let anchor_left = (17.0 * scale).round() as usize;
    let anchor_right = (63.0 * scale).round() as usize;
    let text_left = (78.0 * scale).round() as usize;
    if frame.width <= text_left + (45.0 * scale).round() as usize {
        return Vec::new();
    }

    let bg_x = (5.0 * scale).round() as usize;
    let min_count = ((5.0 * scale).round() as usize).max(4);
    let mut sampled = Vec::with_capacity(frame.height);
    for y in 0..frame.height {
        let bg = frame.pixel(bg_x.min(frame.width - 1), y);
        let mut count = 0usize;
        let mut x = anchor_left;
        while x < anchor_right.min(frame.width) {
            let p = frame.pixel(x, y);
            let diff = (p.0 as i32 - bg.0 as i32)
                .abs()
                .max((p.1 as i32 - bg.1 as i32).abs())
                .max((p.2 as i32 - bg.2 as i32).abs());
            if diff > 18 {
                count += 1;
            }
            x += 2;
        }
        sampled.push(count >= min_count);
    }

    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut y = 0usize;
    while y < frame.height {
        if !sampled[y] {
            y += 1;
            continue;
        }
        let start = y;
        while y < frame.height && sampled[y] {
            y += 1;
        }
        if let Some(last) = runs.last_mut() {
            if ((start - last.1) as f64) < 6.0 * scale {
                last.1 = y;
                continue;
            }
        }
        runs.push((start, y));
    }

    let avatars: Vec<(usize, usize)> = runs
        .into_iter()
        .filter(|(a, b)| ((b - a) as f64) >= 23.0 * scale)
        .collect();
    if avatars.is_empty() {
        return Vec::new();
    }

    let right = frame
        .width
        .saturating_sub((14.0 * scale).round() as usize)
        .max(text_left + 1)
        .min(frame.width);
    let text_right_px = right
        .saturating_sub((55.0 * scale).round() as usize)
        .max(text_left + (50.0 * scale).round() as usize);
    // Where to look for a row's text lines: the left part of the text column, well clear of
    // the time column (a date like "2025-12-05" is wider than a time and reaches into it).
    let line_x = (text_left, text_right_px.min(text_left + (160.0 * scale).round() as usize));
    let (pitch, centers) = row_centers(frame, &avatars, expected_height, scale, |top, bottom| {
        !text_lines(frame, top, bottom, line_x, bg_x, scale).is_empty()
    });

    let mut items = Vec::new();
    for (index, midpoint) in centers.into_iter().enumerate() {
        let top = midpoint.saturating_sub(pitch / 2);
        let bottom = frame.height.min(top + pitch);
        let is_self = self_badge_present(frame, top, bottom, dpi);
        let text_gap = (80.0 * scale).round() as usize;
        // OCR only the part of the row that holds its name and preview. Windows OCR returns
        // nothing, or misplaced lines, for a very wide and mostly empty image: on a 2493 px
        // wide list every row with a short name and preview came back empty.
        let ocr_right = match ink_right(frame, (top, bottom), (text_left, text_right_px), bg_x, text_gap) {
            Some(x) => (x + (16.0 * scale).round() as usize)
                .max(text_left + (240.0 * scale).round() as usize)
                .min(text_right_px),
            None => text_right_px.min(right),
        }
        .max(text_left + 1)
        .min(frame.width);
        let Ok(mut cropped) = frame.crop(text_left, top, ocr_right, bottom) else {
            continue;
        };
        if is_self {
            let bg_y = (top + (8.0 * scale).round() as usize).min(frame.height - 1);
            let bg = frame.pixel(bg_x.min(frame.width - 1), bg_y);
            cropped = cropped.fill(
                0,
                (17.0 * scale).round() as usize,
                (19.0 * scale).round() as usize,
                (36.0 * scale).round() as usize,
                bg,
            );
        }
        let raw_lines = recognize(&cropped.scale(2));
        let text_right = text_right_px as f64;
        let name_limit = 30.0 * scale;
        let mut lines: Vec<OcrLine> = raw_lines
            .into_iter()
            .map(|l| OcrLine {
                text: l.text,
                x: l.x / 2.0 + text_left as f64,
                y: l.y / 2.0,
                width: l.width / 2.0,
                height: l.height / 2.0,
            })
            // By the middle, not the left edge: a date in the time column ("2025-12-05") is
            // wide enough to start left of `text_right`.
            .filter(|l| l.x + l.width / 2.0 < text_right)
            .collect();
        lines.sort_by(|a, b| {
            a.y.total_cmp(&b.y).then_with(|| a.x.total_cmp(&b.x))
        });
        let by_position = |a: &&OcrLine, b: &&OcrLine| a.y.total_cmp(&b.y).then_with(|| a.x.total_cmp(&b.x));
        let by_x = |a: &&OcrLine, b: &&OcrLine| a.x.total_cmp(&b.x);
        let join = |ls: &[&OcrLine], sep: &str| -> String {
            ls.iter()
                .map(|l| l.text.trim())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(sep)
        };

        // The row's text lines from pixels, relative to the row top: the first is the name.
        let ink_lines: Vec<(f64, f64)> =
            text_lines(frame, top, bottom, line_x, bg_x, scale)
                .into_iter()
                .map(|(a, b)| ((a - top) as f64, (b - top) as f64))
                .collect();
        let name_center = match ink_lines.first() {
            Some(&(a, b)) => top + ((a + b) / 2.0) as usize,
            None => top + (24.0 * scale).round() as usize,
        };
        let row_hash = row_fingerprint(
            frame,
            midpoint,
            name_center,
            (anchor_left, anchor_right),
            (text_left, text_right_px),
            bg_x,
            scale,
        );

        let (mut name_lines, mut preview_lines): (Vec<&OcrLine>, Vec<&OcrLine>) =
            if ink_lines.is_empty() {
                // Nothing drawn left of the time column (or a capture we cannot read): the
                // fixed rule, a top line high enough to be the name.
                match lines.first() {
                    Some(first) if first.y <= name_limit => (
                        vec![first],
                        lines[1..].iter().filter(|l| l.y >= first.y + 10.0 * scale).collect(),
                    ),
                    _ => (Vec::new(), lines.iter().collect()),
                }
            } else {
                // Each OCR line belongs to the pixel line its middle is nearest to.
                let distance = |(a, b): (f64, f64), c: f64| {
                    if c < a {
                        a - c
                    } else if c > b {
                        c - b
                    } else {
                        0.0
                    }
                };
                let nearest = |l: &OcrLine| -> usize {
                    let c = l.y + l.height / 2.0;
                    ink_lines
                        .iter()
                        .enumerate()
                        .min_by(|x, y| distance(*x.1, c).total_cmp(&distance(*y.1, c)))
                        .map(|(i, _)| i)
                        .unwrap_or(0)
                };
                lines.iter().partition(|l| nearest(l) == 0)
            };
        // Two OCR lines on the name's pixel line, one well below the other: the pixel lines ran
        // together, and the lower one is the preview.
        if let Some(first_y) = name_lines.iter().map(|l| l.y).min_by(|a, b| a.total_cmp(b)) {
            let (keep, below): (Vec<&OcrLine>, Vec<&OcrLine>) = name_lines
                .into_iter()
                .partition(|l| l.y < first_y + 8.0 * scale);
            name_lines = keep;
            preview_lines.extend(below);
        }
        name_lines.sort_by(by_x);
        preview_lines.sort_by(by_position);
        let mut name = join(&name_lines, " ");

        if name.is_empty() {
            // No OCR text on the name line. Windows OCR sometimes drops it when the row's text
            // is short (a preview like "굿" or "ㅋㅋㅋ"), so read the name line alone, cropped
            // to its pixels and enlarged. Whatever it finds, the row stays listed. The band
            // stops left of the time column, or a time like "오후 3:12" could be read as the name.
            let name_rows = match ink_lines.first() {
                Some(&(a, b)) => (top + a as usize, top + b as usize),
                None => (top, bottom.min(top + (34.0 * scale).round() as usize)),
            };
            let band_w = match ink_right(frame, name_rows, (text_left, text_right_px), bg_x, text_gap) {
                Some(x) => (x + (16.0 * scale).round() as usize).saturating_sub(text_left),
                None => cropped.width,
            }
            .max((120.0 * scale).round() as usize)
            .min(cropped.width)
            .max(1);
            let pad = (6.0 * scale).round();
            let (band_top, band_bottom) = match ink_lines.first() {
                Some(&(a, b)) => (
                    (a - pad).max(0.0) as usize,
                    ((b + pad) as usize).min(cropped.height),
                ),
                None => (0, cropped.height.min((34.0 * scale).round() as usize)),
            };
            // The band as dark text on plain white with a margin: a hovered or selected row has
            // a gray background, and OCR found nothing in "조준우" on it. Windows OCR is also
            // sensitive to the text size, so try a few.
            let bx = bg_x.min(frame.width - 1);
            let band = text_on_white(
                &cropped,
                (0, band_w),
                (band_top, band_bottom.max(band_top + 1).min(cropped.height)),
                |y| frame.pixel(bx, (top + y).min(frame.height - 1)),
                (8.0 * scale).round() as usize,
            );
            for factor in [3usize, 4, 2] {
                let f = factor as f64;
                let band_lines: Vec<OcrLine> = recognize(&band.scale(factor))
                    .into_iter()
                    .filter(|l| {
                        !l.text.trim().is_empty()
                            && (!ink_lines.is_empty() || l.y / f <= name_limit)
                    })
                    .collect();
                let mut refs: Vec<&OcrLine> = band_lines.iter().collect();
                if let Some(first_y) = refs.iter().map(|l| l.y).min_by(|a, b| a.total_cmp(b)) {
                    refs.retain(|l| l.y < first_y + f * 8.0 * scale);
                }
                refs.sort_by(by_x);
                name = join(&refs, " ");
                if !name.is_empty() {
                    break;
                }
            }
        }
        let preview_lines: Vec<&str> = preview_lines.iter().map(|l| l.text.as_str()).collect();
        let name = strip_self_prefix(name, is_self);
        let preview = if preview_lines.is_empty() {
            None
        } else {
            Some(preview_lines.join("\n"))
        };
        items.push(RoomItem {
            row_index: index,
            name,
            preview,
            unread: badge_present(frame, top, bottom, dpi),
            is_self: if is_self { Some(true) } else { None },
            point: ((46.0 * scale).round() as i32, midpoint as i32),
            row_hash,
        });
    }
    items
}

pub fn blank_chat(frame: &Frame) -> bool {
    if frame.width < 40 || frame.height < 40 {
        return false;
    }
    let color = frame.pixel(4, 4);
    let left = 4;
    let right = frame.width - 18;
    for y in 4..(frame.height - 4) {
        for x in left..right {
            if frame.pixel(x, y) != color {
                return false;
            }
        }
    }
    true
}
