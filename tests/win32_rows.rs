use std::collections::HashSet;

use kakaotalk_ax::win32_attachment::{
    candidate_rows, photo_boxes, scrollbar_edge, selected_ranges, selection_overlay,
};
use kakaotalk_ax::win32_image::Frame;
use kakaotalk_ax::win32_rows::{
    badge_present, blank_chat, room_items, row_hash_is_valid, row_hash_matches,
    self_badge_present, transcript_rows, OcrLine,
};
use serde_json::Value;

fn make_frame(width: usize, height: usize, rects: &[(usize, usize, usize, usize, (u8, u8, u8))]) -> Frame {
    let mut data = Vec::with_capacity(width * height * 4);
    for _ in 0..(width * height) {
        data.extend_from_slice(&[220, 205, 185, 0]);
    }
    for &(left, top, right, bottom, (b, g, r)) in rects {
        for y in top..bottom {
            for x in left..right {
                let i = (y * width + x) * 4;
                data[i] = b;
                data[i + 1] = g;
                data[i + 2] = r;
                data[i + 3] = 0;
            }
        }
    }
    Frame::new(width, height, data)
}

#[test]
fn keeps_utf16_content_and_record_separators_distinct() {
    let body = "기록 🧪 \n[이름] [오후 1:02] 본문 내부\n  ";
    let raw = format!(
        "2026년 11월 22일 일요일\r\n[작성] [오전 9:01] {body}\r\n[작성] [오전 9:01] 반복\r\n[작성] [오전 9:01] 반복\r\n"
    );
    let rows = transcript_rows(&raw);
    let kinds: Vec<&str> = rows.iter().map(|r| r["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, vec!["date", "text", "text", "text"]);
    assert_eq!(rows[1]["sender"], "작성");
    assert_eq!(rows[1]["timeText"], "오전 9:01");
    assert_eq!(rows[1]["dateText"], "2026년 11월 22일 일요일");
    assert_eq!(rows[1]["text"], body);
    assert_eq!(rows[2]["text"], "반복");
    assert_eq!(rows[3]["text"], "반복");
    let indices: Vec<u64> = rows.iter().map(|r| r["rowIndex"].as_u64().unwrap()).collect();
    assert_eq!(indices, vec![0, 1, 2, 3]);
}

#[test]
fn attachments_and_system_rows_keep_their_original_text() {
    let rows = transcript_rows(
        "2026년 11월 22일 일요일\r\n누군가님이 들어왔습니다.\r\n\
         [A] [오후 1:20] 사진\r\n[A] [오후 1:20] 파일: 드래프트.pdf\r\n\
         [A] [오후 1:21] 이모티콘\r\n2026년 11월 23일 월요일\r\n[A] [오전 1:00] 원문\r\n",
    );
    assert_eq!(rows[1]["kind"], "unclassified");
    assert_eq!(rows[1]["text"], "누군가님이 들어왔습니다.");
    let att_types: Vec<&str> = rows[2..5]
        .iter()
        .map(|r| r["attachments"][0]["type"].as_str().unwrap())
        .collect();
    assert_eq!(att_types, vec!["image", "file", "emoticon"]);
    assert_eq!(rows[3]["text"], "파일: 드래프트.pdf");
    assert_eq!(rows.last().unwrap()["dateText"], "2026년 11월 23일 월요일");
    assert!(transcript_rows("").is_empty());
}

#[test]
fn photo_marker_with_matching_context_disambiguates_duplicate_photos() {
    let raw = "[A] [오후 1:00] First\r\n[A] [오후 1:01] 사진\r\n\
               [A] [오후 1:01] 사진\r\n[A] [오후 1:02] Last\r\n";
    let rows = transcript_rows(raw);
    assert_eq!(candidate_rows(&rows, "사진", false), HashSet::from([1, 2]));
    assert_eq!(
        candidate_rows(&rows, "[A] [오후 1:00] First\r\n[A] [오후 1:01] 사진\r\n", true),
        HashSet::from([1])
    );
    assert_eq!(
        candidate_rows(&rows, "[A] [오후 1:01] 사진\r\n[A] [오후 1:02] Last\r\n", false),
        HashSet::from([2])
    );
}

#[test]
fn room_ocr_runs_on_row_crops_and_unread_is_pixel_derived() {
    let picture = make_frame(
        325,
        140,
        &[
            (20, 9, 69, 61, (0, 0, 0)),
            (20, 79, 69, 131, (0, 0, 0)),
            (275, 42, 290, 57, (100, 120, 244)),
        ],
    );
    let mut recognized = Vec::new();
    let items = room_items(
        &picture,
        |row| {
            recognized.push((row.width, row.height));
            vec![
                OcrLine { text: "방 이름".into(), x: 4.0, y: 35.0, width: 94.0, height: 20.0 },
                OcrLine { text: "미리 보기".into(), x: 4.0, y: 77.0, width: 94.0, height: 20.0 },
            ]
        },
        96,
    );
    assert_eq!(recognized.len(), 2);
    assert!(recognized.iter().all(|&(w, h)| w > 400 && h >= 135));
    assert_eq!(items.iter().map(|i| i.row_index).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(items.iter().map(|i| i.unread).collect::<Vec<_>>(), vec![true, false]);
    assert_eq!(items[0].preview.as_deref(), Some("미리 보기"));
    assert_eq!(items[0].to_public_json()["textExact"], false);
    assert_eq!(items[0].to_public_json()["source"], "windows_ocr");
    assert!(!badge_present(&picture, 70, 140, 96));
}

#[test]
fn photo_box_excludes_timestamp_and_small_bubbles() {
    let picture = make_frame(
        380,
        419,
        &[
            (160, 100, 352, 232, (20, 110, 200)),
            (108, 222, 154, 229, (10, 10, 10)),
            (220, 44, 347, 78, (4, 222, 250)),
        ],
    );
    assert_eq!(photo_boxes(&picture, 96), vec![(160, 100, 352, 232)]);
    let png = picture.crop(160, 100, 352, 232).unwrap().png().unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(!blank_chat(&picture));
    assert!(blank_chat(&make_frame(380, 419, &[])));
}

#[test]
fn select_all_bands_bind_photo_to_chronological_row() {
    let clean = make_frame(380, 280, &[(160, 100, 352, 232, (20, 110, 200))]);
    let marked = make_frame(
        380,
        280,
        &[
            (10, 6, 360, 44, (152, 140, 127)),
            (151, 55, 360, 94, (152, 140, 127)),
            (105, 97, 359, 236, (152, 140, 127)),
            (160, 100, 352, 232, (13, 75, 136)),
        ],
    );
    assert_eq!(selected_ranges(&clean, &marked), vec![(6, 44), (55, 94), (97, 236)]);
    assert!(selection_overlay(&clean).is_empty());
    assert_eq!(selection_overlay(&marked), vec![(6, 44), (55, 94), (97, 236)]);
    assert_eq!(photo_boxes(&clean, 96), vec![(160, 100, 352, 232)]);
}

#[test]
fn scrollbar_anchor_requires_thumb_at_an_exclusive_edge() {
    let thumb = (179, 165, 149);
    for (start, end, expected) in [
        (2, 176, Some("top")),
        (67, 241, Some("bottom")),
        (25, 199, None),
        (2, 241, None),
    ] {
        let pic = make_frame(378, 243, &[(368, start, 374, end, thumb)]);
        assert_eq!(scrollbar_edge(&pic, 96), expected);
    }
}

#[test]
fn self_badge_detected_and_masked_before_ocr_without_false_positives() {
    let picture = make_frame(
        325,
        140,
        &[
            (20, 9, 60, 61, (0, 0, 0)),
            (80, 19, 95, 33, (92, 82, 74)),
            (84, 23, 86, 29, (255, 255, 255)),
            (89, 23, 91, 29, (255, 255, 255)),
            (20, 79, 60, 131, (0, 0, 0)),
            (82, 91, 93, 102, (15, 15, 15)),
        ],
    );
    assert!(self_badge_present(&picture, 0, 70, 96));
    assert!(!self_badge_present(&picture, 70, 140, 96));

    let mut crops = Vec::new();
    let items = room_items(
        &picture,
        |scaled| {
            crops.push(scaled.clone());
            if crops.len() == 1 {
                vec![
                    OcrLine { text: "0 내 프로필".into(), x: 42.0, y: 35.0, width: 90.0, height: 20.0 },
                    OcrLine { text: "테스트 미리보기".into(), x: 4.0, y: 78.0, width: 120.0, height: 20.0 },
                ]
            } else {
                vec![
                    OcrLine { text: "0 일반방".into(), x: 4.0, y: 35.0, width: 90.0, height: 20.0 },
                    OcrLine { text: "일반 미리보기".into(), x: 4.0, y: 78.0, width: 120.0, height: 20.0 },
                ]
            }
        },
        96,
    );
    assert_eq!(crops[0].pixel(16, 48), (220, 205, 185));
    assert_eq!(items[0].name, "내 프로필");
    assert_eq!(items[0].is_self, Some(true));
    assert_eq!(items[0].preview.as_deref(), Some("테스트 미리보기"));
    assert_eq!(items[1].name, "0 일반방");
    assert_eq!(items[1].is_self, None);
}

#[test]
fn a_row_without_a_name_line_reads_the_name_band_alone_and_is_never_dropped() {
    // 12/07 on a real PC: rows whose preview was "굿", "Wow" or "ㅋㅋㅋ" vanished from rooms,
    // leaving gaps in rowIndex, because OCR of the row crop returned no name line.
    let picture = make_frame(325, 140, &[(20, 9, 69, 61, (0, 0, 0)), (20, 79, 69, 131, (0, 0, 0))]);
    let mut calls = Vec::new();
    let items = room_items(
        &picture,
        |crop| {
            calls.push((crop.width, crop.height));
            match calls.len() {
                // Row 0: the row crop finds only the short preview, below the name area …
                1 => vec![OcrLine { text: "굿".into(), x: 4.0, y: 80.0, width: 20.0, height: 20.0 }],
                // … and the name band read alone (at 3x) finds the name.
                2 => vec![OcrLine { text: "원대한".into(), x: 6.0, y: 45.0, width: 90.0, height: 30.0 }],
                // Row 1: nothing either way.
                _ => vec![],
            }
        },
        96,
    );
    assert_eq!(calls.len(), 4);
    // The band stops left of the time column (325 - 14 - 55 = 256) and below the name line.
    assert_eq!(calls[1], ((256 - 78) * 3, 34 * 3));
    assert_eq!(items.iter().map(|i| i.row_index).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(items[0].name, "원대한");
    assert_eq!(items[0].preview.as_deref(), Some("굿"));
    // A row OCR cannot name is still listed, with a null name and its fingerprint.
    assert_eq!(items[1].name, "");
    let public = items[1].to_public_json();
    assert_eq!(public["name"], Value::Null);
    assert_eq!(public["rowIndex"], 1);
    assert!(row_hash_is_valid(public["rowHash"].as_str().unwrap()));
}

type Rect = (usize, usize, usize, usize, (u8, u8, u8));

/// One room row whose top is at `y`: optional hover tint, a patterned avatar, name strokes.
fn one_row(y: usize, tint: Option<(u8, u8, u8)>, avatar: &[Rect], strokes: &[(usize, usize)]) -> Vec<Rect> {
    let mut rects = Vec::new();
    if let Some(t) = tint {
        rects.push((0, y, 325, y + 70, t));
    }
    rects.push((20, y + 9, 69, y + 61, (40, 60, 90)));
    for &(l, t, r, b, c) in avatar {
        rects.push((l, y + t, r, y + b, c));
    }
    for &(l, r) in strokes {
        rects.push((l, y + 16, r, y + 29, (30, 30, 30)));
    }
    rects
}

#[test]
fn row_hash_survives_a_hover_tint_and_a_move_but_not_another_room() {
    let light = (230, 230, 230);
    let photo_a: Vec<Rect> = [24, 33, 42, 51].iter().map(|&x| (x, 9, x + 4, 61, light)).collect();
    let photo_b: Vec<Rect> = [14, 23, 32, 41, 50].iter().map(|&y| (20, y, 69, y + 4, light)).collect();
    let name_a = [(80, 86), (89, 91), (95, 104), (110, 113), (117, 128)];
    let name_b = [(80, 83), (87, 97), (101, 104), (108, 120), (124, 126)];
    let hash = |rows: Vec<Vec<Rect>>, index: usize| -> String {
        let frame = make_frame(325, 140, &rows.concat());
        let items = room_items(&frame, |_| Vec::new(), 96);
        assert_eq!(items.len(), 2);
        items[index].row_hash.clone()
    };
    let base = hash(vec![one_row(0, None, &photo_a, &name_a), one_row(70, None, &photo_b, &name_b)], 0);
    assert!(row_hash_is_valid(&base));
    // Hovered or selected: the whole row is tinted.
    let tinted = hash(
        vec![one_row(0, Some((236, 236, 236)), &photo_a, &name_a), one_row(70, None, &photo_b, &name_b)],
        0,
    );
    assert!(row_hash_matches(&base, &tinted));
    // The same room one slot lower (a new message moved another room above it).
    let moved = hash(vec![one_row(0, None, &photo_b, &name_b), one_row(70, None, &photo_a, &name_a)], 1);
    assert!(row_hash_matches(&base, &moved));
    // Another room in the slot: other avatar and name, other name, or other avatar.
    for (avatar, name) in [(&photo_b, &name_b), (&photo_a, &name_b), (&photo_b, &name_a)] {
        let other = hash(vec![one_row(0, None, avatar, name), one_row(70, None, &photo_b, &name_b)], 0);
        assert!(!row_hash_matches(&base, &other), "{base} vs {other}");
    }
    assert!(!row_hash_matches(&base, "zz"));
    assert!(!row_hash_is_valid(&base[..47]));
}
