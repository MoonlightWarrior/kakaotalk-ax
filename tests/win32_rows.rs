use std::collections::HashSet;

use kakaotalk_ax::win32_attachment::{
    candidate_rows, photo_boxes, scrollbar_edge, selected_ranges, selection_overlay,
};
use kakaotalk_ax::win32_image::Frame;
use kakaotalk_ax::win32_rows::{
    badge_present, blank_chat, room_items, row_hash_is_valid, row_hash_matches,
    self_badge_present, text_lines, transcript_rows, OcrLine,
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
    assert!(recognized.iter().all(|&(w, h)| w == (256 - 78) * 2 && h >= 135));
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
                2 => vec![OcrLine { text: "원대한".into(), x: 30.0, y: 69.0, width: 90.0, height: 30.0 }],
                // Row 1: nothing either way.
                _ => vec![],
            }
        },
        96,
    );
    // Row 0: the row, then the band once. Row 1: the row, then the band at three sizes.
    assert_eq!(calls.len(), 6);
    // The band stops left of the time column (325 - 14 - 55 = 256) and below the name line,
    // inside an 8 px white margin.
    assert_eq!(calls[1], ((256 - 78 + 16) * 3, (34 + 16) * 3));
    assert_eq!(calls[4], ((256 - 78 + 16) * 4, (34 + 16) * 4));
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
    assert!(!row_hash_is_valid(&base[..63]));
}

/// Three 12x13 "syllables" at x 80.., drawn from stroke patterns, for name lines at row `y`.
fn syllables(y: usize, picks: &[usize]) -> Vec<Rect> {
    let glyphs: [&[(usize, usize, usize, usize)]; 5] = [
        &[(0, 0, 12, 2), (5, 2, 7, 13)],
        &[(0, 0, 12, 2), (0, 0, 2, 13), (10, 0, 12, 13), (0, 11, 12, 13)],
        &[(2, 0, 4, 13), (8, 0, 10, 13)],
        &[(0, 0, 12, 2), (0, 5, 12, 7), (0, 11, 12, 13)],
        &[(0, 0, 4, 4), (4, 4, 8, 8), (8, 8, 12, 13)],
    ];
    let mut rects = Vec::new();
    for (i, &g) in picks.iter().enumerate() {
        let left = 80 + i * 14;
        for &(l, t, r, b) in glyphs[g] {
            rects.push((left + l, y + t, left + r, y + b, (30, 30, 30)));
        }
    }
    rects
}

#[test]
fn the_name_is_the_first_pixel_line_wherever_it_sits() {
    // 12/07 on a real PC: a row without a preview line draws its name lower; OCR put "이강훈"
    // below the fixed name cutoff, so it came back as the preview with no name.
    let mut rects = vec![(20, 9, 69, 61, (0, 0, 0)), (20, 79, 69, 131, (0, 0, 0))];
    rects.extend(syllables(28, &[0, 1, 2]));      // row 0: name only, low
    rects.extend(syllables(70 + 28, &[3, 2, 4])); // row 1: name only, low; OCR finds nothing
    let picture = make_frame(325, 140, &rects);
    assert_eq!(text_lines(&picture, 0, 70, (78, 256), 5, 1.0), vec![(28, 41)]);
    let mut calls = Vec::new();
    let items = room_items(
        &picture,
        |crop| {
            calls.push((crop.width, crop.height));
            match calls.len() {
                1 => vec![OcrLine { text: "이강훈".into(), x: 4.0, y: 62.0, width: 80.0, height: 24.0 }],
                2 => vec![],
                // Row 1's name line alone: rows 22..47 of the row, 120 px wide, at 3x.
                3 => vec![OcrLine { text: "원대한".into(), x: 6.0, y: 9.0, width: 120.0, height: 39.0 }],
                _ => vec![],
            }
        },
        96,
    );
    assert_eq!(items[0].name, "이강훈");
    assert_eq!(items[0].preview, None);
    assert_eq!(calls.len(), 3, "row 0 needed no second look");
    assert_eq!(calls[2], ((120 + 16) * 3, (47 - 22 + 16) * 3));
    assert_eq!(items[1].name, "원대한");
}

#[test]
fn name_and_preview_split_on_the_pixel_lines() {
    let mut rects = vec![(20, 9, 69, 61, (0, 0, 0))];
    rects.extend(syllables(16, &[0, 1, 2]));
    rects.push((80, 38, 120, 49, (120, 120, 120))); // a gray preview line
    let picture = make_frame(325, 70, &rects);
    assert_eq!(text_lines(&picture, 0, 70, (78, 256), 5, 1.0), vec![(16, 29), (38, 49)]);
    let items = room_items(
        &picture,
        |_| {
            vec![
                OcrLine { text: "방".into(), x: 4.0, y: 32.0, width: 30.0, height: 26.0 },
                OcrLine { text: "이름 3".into(), x: 40.0, y: 33.0, width: 40.0, height: 26.0 },
                OcrLine { text: "굿".into(), x: 4.0, y: 76.0, width: 20.0, height: 22.0 },
            ]
        },
        96,
    );
    assert_eq!(items[0].name, "방 이름 3");
    assert_eq!(items[0].preview.as_deref(), Some("굿"));
}

#[test]
fn row_hash_tells_apart_default_avatar_rooms_with_same_length_names() {
    // Rows 13 and 14 on the real PC: the default avatar and a three-syllable name each.
    let hash = |picks: &[usize], tint: Option<(u8, u8, u8)>| -> String {
        let mut rects = Vec::new();
        if let Some(t) = tint {
            rects.push((0, 0, 325, 70, t));
        }
        rects.push((20, 9, 69, 61, (160, 170, 180)));
        rects.push((36, 18, 54, 36, (200, 210, 220)));
        rects.push((28, 40, 62, 61, (200, 210, 220)));
        rects.extend(syllables(28, picks));
        let frame = make_frame(325, 70, &rects);
        room_items(&frame, |_| Vec::new(), 96)[0].row_hash.clone()
    };
    let a = hash(&[0, 1, 2], None);
    assert!(row_hash_matches(&a, &hash(&[0, 1, 2], Some((236, 236, 236)))));
    for other in [[3, 2, 4], [0, 1, 4], [1, 0, 2]] {
        let b = hash(&other, None);
        assert!(!row_hash_matches(&a, &b), "{a} vs {b} ({other:?})");
    }
}

#[test]
fn rows_follow_the_row_pitch_when_a_profile_picture_is_pale() {
    // 12/07 on a real PC: 조준우's mostly white picture was never found as an avatar, so the
    // row was missing; 이강훈's pale default picture was found in part, so its row was cut
    // off-centre and the name read as the preview.
    let dark = (40, 60, 90);
    let mut rects = vec![
        (20, 9, 69, 61, dark),     // row 0
        (20, 79, 69, 103, dark),   // row 1: only the top of a pale picture differs from white
        // row 2: no avatar found at all
        (20, 219, 69, 271, dark),  // row 3
    ];
    for (row, picks) in [[0usize, 1, 2], [3, 2, 4], [1, 0, 4], [2, 3, 0]].iter().enumerate() {
        rects.extend(syllables(row * 70 + 16, picks));
    }
    let picture = make_frame(325, 350, &rects); // row 4 (280..350) is empty list space
    let mut crops = Vec::new();
    let items = room_items(
        &picture,
        |crop| {
            crops.push(crop.height);
            vec![OcrLine { text: format!("방{}", crops.len()), x: 4.0, y: 32.0, width: 60.0, height: 26.0 }]
        },
        96,
    );
    assert_eq!(items.iter().map(|i| i.point.1).collect::<Vec<_>>(), vec![35, 105, 175, 245]);
    assert_eq!(items.iter().map(|i| i.row_index).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
    assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["방1", "방2", "방3", "방4"]);
    assert!(crops.iter().all(|&h| h == 140), "every row crop is one row high (2x)");
}

#[test]
fn a_date_in_the_time_column_stays_out_of_the_name() {
    // "이준혁 2025-12-05": a date is wider than a time and starts left of the old cutoff.
    let mut rects = vec![(20, 9, 69, 61, (0, 0, 0))];
    rects.extend(syllables(16, &[0, 1, 2]));
    let picture = make_frame(325, 70, &rects);
    let items = room_items(
        &picture,
        |_| {
            vec![
                OcrLine { text: "이준혁".into(), x: 4.0, y: 32.0, width: 80.0, height: 26.0 },
                // In 2x crop pixels: x 2*(250-78) = 344, 2*60 wide, ending at 311 (the crop's right).
                OcrLine { text: "2025-12-05".into(), x: 344.0, y: 30.0, width: 120.0, height: 20.0 },
            ]
        },
        96,
    );
    assert_eq!(items[0].name, "이준혁");
    assert_eq!(items[0].preview, None);
}

#[test]
fn ocr_sees_only_the_text_part_of_a_wide_row() {
    // 12/07 on a real PC: the list was 2493 px wide, so each row went to OCR as a 4802x140
    // image that was almost all blank, and rows with a short name and preview came back empty.
    let mut rects = vec![(20, 9, 69, 61, (0, 0, 0))];
    rects.extend(syllables(16, &[0, 1, 2]));           // name ends at x 120
    rects.push((80, 40, 92, 50, (120, 120, 120)));     // a one-syllable preview
    rects.push((2420, 20, 2470, 30, (150, 150, 150))); // the time, far right
    let picture = make_frame(2493, 70, &rects);
    let mut crops = Vec::new();
    room_items(&picture, |crop| { crops.push((crop.width, crop.height)); Vec::new() }, 96);
    // The row: 240 px of text column at 2x. Then the name line alone (120 px, in an 8 px
    // margin) at 3x, 4x and 2x.
    assert_eq!(
        crops,
        vec![(240 * 2, 140), (136 * 3, 41 * 3), (136 * 4, 41 * 4), (136 * 2, 41 * 2)]
    );
}

#[test]
fn the_name_reread_is_drawn_dark_on_white_even_for_a_hovered_row() {
    // 12/07 on a real PC: the hovered (gray) row was the one name OCR still could not read.
    let mut rects = vec![(0, 0, 325, 70, (237, 237, 237)), (20, 9, 69, 61, (0, 0, 0))];
    rects.extend(syllables(16, &[0, 1, 2]));
    let picture = make_frame(325, 70, &rects);
    let mut bands = Vec::new();
    let items = room_items(
        &picture,
        |crop| {
            bands.push(crop.clone());
            if bands.len() == 3 {
                vec![OcrLine { text: "조준우".into(), x: 40.0, y: 40.0, width: 150.0, height: 52.0 }]
            } else {
                Vec::new()
            }
        },
        96,
    );
    assert_eq!(items[0].name, "조준우");
    assert_eq!(bands.len(), 3, "the row, the band at 3x, the band at 4x");
    let band = &bands[1];
    assert_eq!(band.pixel(0, 0), (255, 255, 255));                 // margin
    assert_eq!(band.pixel(8 * 3 + 40 * 3, 8 * 3 + 3), (255, 255, 255)); // hover gray became white
    let (b, g, r) = band.pixel(8 * 3 + 2 * 3 + 1, 8 * 3 + 6 * 3 + 1);  // on the first stroke
    assert!(b < 40 && b == g && g == r);
}
