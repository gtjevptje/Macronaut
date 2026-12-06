// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the match test over made-up screenshots and a fake reader.

use super::*;
use macronaut_core::script::{DetectImage, DetectText, If, Wait};
use macronaut_engine::traits::Desktop;
use macronaut_vision::{Line, OcrError, Rect};

/// A dark 1600 x 200 screen, starting left of the main monitor, with a
/// 20 x 20 checkered patch at frame pixel (1500, 100).
fn frame() -> Frame {
    let (w, h) = (1600u32, 200u32);
    let mut rgba = vec![20u8; (w * h * 4) as usize];
    for y in 0..20 {
        for x in 0..20 {
            let v = if (x / 5 + y / 5) % 2 == 0 { 250 } else { 90 };
            let i = (((100 + y) * w + 1500 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[v, 30, 255 - v, 255]);
        }
    }
    Frame {
        width: w,
        height: h,
        rgba,
        desktop: Desktop {
            x: -400,
            y: 0,
            w: w as i32,
            h: h as i32,
        },
    }
}

/// Saves the patch as a template in a temporary folder.
fn template(dir: &std::path::Path) -> String {
    let f = frame();
    let mut px = Vec::new();
    for y in 100..120u32 {
        let s = ((y * f.width + 1500) * 4) as usize;
        px.extend_from_slice(&f.rgba[s..s + 80]);
    }
    let path = dir.join("patch.png");
    let _ = super::super::capture::write_png(&path, 20, 20, px);
    path.to_string_lossy().into_owned()
}

fn temp(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("macronaut-mt-{tag}-{}", std::process::id()))
}

#[test]
fn image_and_text_nodes_and_their_conditions_are_testable() {
    let img = Node::new("a", Kind::DetectImage(DetectImage::default()), 0.0, 0.0);
    assert!(matches!(probe_of(&img), Some(Probe::Image(_))));
    let txt = Node::new("b", Kind::DetectText(DetectText::default()), 0.0, 0.0);
    assert!(matches!(probe_of(&txt), Some(Probe::Text(_))));
    let mut cond = If::default();
    cond.condition.test = Test::Text(TextTarget::default());
    let iff = Node::new("c", Kind::If(cond), 0.0, 0.0);
    assert!(matches!(probe_of(&iff), Some(Probe::Text(_))));
    let wait = Node::new("d", Kind::Wait(Wait::default()), 0.0, 0.0);
    assert_eq!(probe_of(&wait), None);
    assert_eq!(
        probe_of(&Node::new("e", Kind::If(If::default()), 0.0, 0.0)),
        None
    );
}

#[test]
fn an_empty_node_is_answered_without_a_screenshot() {
    let none = ImageTarget {
        image_path: String::new(),
        ..ImageTarget::default()
    };
    assert_eq!(precheck(&Probe::Image(none)), Some(MatchResult::NoImage));
    let gone = ImageTarget {
        image_path: "Z:\\no\\such.png".into(),
        ..ImageTarget::default()
    };
    assert_eq!(precheck(&Probe::Image(gone)), Some(MatchResult::NoImage));
    let blank = TextTarget {
        text: "  ".into(),
        ..TextTarget::default()
    };
    assert_eq!(precheck(&Probe::Text(blank)), Some(MatchResult::NoText));
    let ok = TextTarget {
        text: "Play".into(),
        ..TextTarget::default()
    };
    assert_eq!(precheck(&Probe::Text(ok)), None);
}

#[test]
fn an_image_is_found_and_boxed_in_a_shrunk_preview() {
    let dir = temp("img");
    let _ = std::fs::create_dir_all(&dir);
    let t = ImageTarget {
        image_path: template(&dir),
        confidence: 0.9,
        ..ImageTarget::default()
    };
    let (result, shown) = judge_image(&frame(), &t);
    // A region elsewhere on the screen does not find it.
    let away = ImageTarget {
        region: Some([-400, 0, 400, 200]),
        ..t.clone()
    };
    let (missed, _) = judge_image(&frame(), &away);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(result, MatchResult::Image { pct: 100, need: 90 });
    let p = shown.unwrap_or_else(|| Preview {
        width: 0,
        height: 0,
        rgba: vec![],
        found: [0.0; 4],
        pass: false,
        label: String::new(),
    });
    assert_eq!((p.width, p.height), (760, 95));
    assert_eq!(p.rgba.len(), 760 * 95 * 4);
    assert!(p.pass);
    assert!((p.found[0] - 1500.0 * 0.475).abs() < 0.01, "{:?}", p.found);
    assert_eq!(
        p.label,
        "Best match: 100%   (threshold 90%)   — box shows where it matched on screen"
    );
    match missed {
        MatchResult::Image { pct, need: 90 } => assert!(pct < 90, "{pct}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_broken_template_is_unreadable() {
    let dir = temp("bad");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("bad.png");
    let _ = std::fs::write(&path, b"not a png");
    let t = ImageTarget {
        image_path: path.to_string_lossy().into_owned(),
        ..ImageTarget::default()
    };
    let (r, p) = judge_image(&frame(), &t);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(r, MatchResult::Unreadable);
    assert!(p.is_none());
}

/// Reads one line, "Play now", at frame pixel (100, 50).
struct Reader;

impl OcrEngine for Reader {
    fn recognise(&self, _image: &Image) -> Result<Vec<Line>, OcrError> {
        Ok(vec![Line {
            text: "Play now".into(),
            rect: Rect {
                left: 100,
                top: 50,
                width: 80,
                height: 16,
            },
            score: 1.0,
            words: vec![],
        }])
    }
    fn max_dimension(&self) -> u32 {
        0
    }
}

#[test]
fn text_is_read_summarised_and_boxed() {
    let t = TextTarget {
        text: "play now".into(),
        min_score: 0.8,
        ..TextTarget::default()
    };
    let (r, p) = judge_text(&Reader, &frame(), &t);
    match r {
        MatchResult::Text {
            summary,
            matched,
            need,
            strong,
            ..
        } => {
            assert!(matched && strong);
            assert_eq!(need, 0.8);
            assert_eq!(summary, "Gold match — every word ≥90% (phrase 100%).");
        }
        other => panic!("{other:?}"),
    }
    assert!(p.is_some_and(|p| p.pass));
    let gone = TextTarget {
        text: "settings".into(),
        ..t
    };
    let (r, p) = judge_text(&Reader, &frame(), &gone);
    assert!(matches!(r, MatchResult::Text { matched: false, .. }));
    assert!(p.is_none());
}

#[test]
fn the_summary_reads_like_2_3_7() {
    let mut pr = PhraseResult {
        matched: true,
        tier: 2,
        score: 0.856,
        found: None,
        per_word: vec![("play".into(), 1.0), ("nwo".into(), 0.667)],
    };
    assert_eq!(
        summary(&pr),
        "Match 86% (weighted average).\nWords:  “play” 100%,  “nwo” 67%"
    );
    pr.matched = false;
    pr.tier = 3;
    assert_eq!(
        summary(&pr),
        "Best effort 86% — closest pieces:  “play” 100%,  “nwo” 67%"
    );
    pr.per_word.clear();
    assert_eq!(summary(&pr), "Not found.");
}
