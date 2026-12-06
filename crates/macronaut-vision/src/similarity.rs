// SPDX-License-Identifier: GPL-3.0-or-later
//! How alike two strings are, tolerant of OCR misreads.
//!
//! The thresholds the text matcher uses (0.6, 0.8, 0.99) were tuned against
//! Python's `difflib.SequenceMatcher.ratio`, so this is the same
//! Ratcliff-Obershelp measure: twice the matched characters over the total,
//! matched by taking the longest common block and recursing either side of
//! it. A different measure would move every threshold.

use std::collections::HashMap;

/// `difflib.SequenceMatcher(None, a, b, autojunk=False).ratio()`.
pub fn sequence_ratio(a: &[char], b: &[char]) -> f64 {
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    let mut b2j: HashMap<char, Vec<usize>> = HashMap::new();
    for (j, &c) in b.iter().enumerate() {
        b2j.entry(c).or_default().push(j);
    }
    let mut matched = 0usize;
    let mut queue = vec![(0usize, a.len(), 0usize, b.len())];
    let mut j2len = vec![0usize; b.len() + 1];
    let mut new_j2len = vec![0usize; b.len() + 1];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest_match(a, &b2j, alo, ahi, blo, bhi, &mut j2len, &mut new_j2len);
        if k == 0 {
            continue;
        }
        matched += k;
        if alo < i && blo < j {
            queue.push((alo, i, blo, j));
        }
        if i + k < ahi && j + k < bhi {
            queue.push((i + k, ahi, j + k, bhi));
        }
    }
    2.0 * matched as f64 / total as f64
}

/// The longest block common to `a[alo..ahi]` and `b[blo..bhi]`; of equal
/// ones, the earliest in `a`, then in `b` (difflib's tie rule, which decides
/// how the rest splits and so the total).
#[allow(clippy::too_many_arguments)]
fn longest_match(
    a: &[char],
    b2j: &HashMap<char, Vec<usize>>,
    alo: usize,
    ahi: usize,
    blo: usize,
    bhi: usize,
    j2len: &mut [usize],
    new_j2len: &mut [usize],
) -> (usize, usize, usize) {
    let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
    // Lengths are kept at index j + 1 so that "j - 1" never underflows.
    j2len.iter_mut().for_each(|v| *v = 0);
    for (i, c) in a.iter().enumerate().take(ahi).skip(alo) {
        new_j2len.iter_mut().for_each(|v| *v = 0);
        if let Some(js) = b2j.get(c) {
            for &j in js {
                if j < blo {
                    continue;
                }
                if j >= bhi {
                    break;
                }
                let k = j2len.get(j).copied().unwrap_or(0) + 1;
                if let Some(slot) = new_j2len.get_mut(j + 1) {
                    *slot = k;
                }
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
        }
        j2len.swap_with_slice(new_j2len);
    }
    (besti, bestj, bestsize)
}

/// Best similarity of `needle` against any window of `hay` (0..=1); 1.0
/// when it is a substring. Windows are the needle's length and up to two
/// characters either side, so one dropped or extra letter still scores
/// high. Only the first 400 characters of `hay` are searched, which caps
/// the work on a long line.
pub fn text_similarity(needle: &str, hay: &str) -> f64 {
    if needle.is_empty() {
        return 0.0;
    }
    if hay.contains(needle) {
        return 1.0;
    }
    let hay: Vec<char> = hay.chars().take(400).collect();
    let needle: Vec<char> = needle.chars().collect();
    let n = needle.len();
    let h = hay.len();
    if h == 0 {
        return 0.0;
    }
    let mut lengths: Vec<usize> = [n.saturating_sub(2), n.saturating_sub(1), n, n + 1, n + 2]
        .into_iter()
        .map(|l| l.max(1))
        .collect();
    lengths.dedup();
    let mut best = 0.0f64;
    for wlen in lengths {
        if wlen >= h {
            best = best.max(sequence_ratio(&needle, &hay));
            continue;
        }
        for win in hay.windows(wlen) {
            let r = sequence_ratio(&needle, win);
            if r > best {
                best = r;
                if best >= 0.999 {
                    return best;
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratio(a: &str, b: &str) -> f64 {
        let a: Vec<char> = a.chars().collect();
        let b: Vec<char> = b.chars().collect();
        sequence_ratio(&a, &b)
    }

    #[test]
    fn ratio_matches_difflib() {
        // Values from Python 3.12 difflib.SequenceMatcher(autojunk=False).
        assert!((ratio("abcd", "bcde") - 0.75).abs() < 1e-12);
        assert!((ratio("macronaut", "macconaut") - 16.0 / 18.0).abs() < 1e-12);
        assert!((ratio("", "") - 1.0).abs() < 1e-12);
        assert!((ratio("abc", "") - 0.0).abs() < 1e-12);
        // The tie rule matters here: "ab" in "ba..ab" is taken earliest in a.
        assert!((ratio("abxab", "abyba") - 0.6).abs() < 1e-12);
    }

    #[test]
    fn substrings_score_one_and_misreads_score_high() {
        assert_eq!(text_similarity("save", "save changes"), 1.0);
        assert_eq!(text_similarity("", "anything"), 0.0);
        assert_eq!(text_similarity("x", ""), 0.0);
        let s = text_similarity("macronaut", "open macconaut now");
        assert!((s - 16.0 / 18.0).abs() < 1e-12, "{s}");
        assert!(text_similarity("cancel", "settings") < 0.6);
    }

    #[test]
    fn random_pairs_agree_with_python() {
        // Generated by Python 3.12: difflib ratio, then ocr.text_similarity.
        let rows: [(&str, &str, f64, f64); 24] = [
            ("cltabr", " sa", 0.2222222222222222, 0.2222222222222222),
            (
                "aabllbabr",
                "asbattsasslaa",
                0.18181818181818182,
                0.4444444444444444,
            ),
            ("r", "celcrbsertcbssta brbsasantr", 0.07142857142857142, 1.0),
            (" nsn ea", "cabsern nesbbrlc cnlatbrs", 0.3125, 0.5),
            ("  snsn", "be", 0.0, 0.0),
            (
                "tbaetstn",
                "lt an csb",
                0.23529411764705882,
                0.42857142857142855,
            ),
            ("aaecalln", "cn", 0.4, 0.4),
            (
                "reclrel",
                "tlacbccataa",
                0.1111111111111111,
                0.16666666666666666,
            ),
            (
                "sceeaclr",
                "ss crsttant",
                0.3157894736842105,
                0.42857142857142855,
            ),
            (
                "llllbntla",
                "bancb ",
                0.26666666666666666,
                0.26666666666666666,
            ),
            ("b", "", 0.0, 0.0),
            ("rb ", "abaslcte s nbbnnnne", 0.18181818181818182, 0.5),
            ("cb", " encraar craretber c ar", 0.16, 0.6666666666666666),
            (
                "r tasaala",
                "rn aae",
                0.5333333333333333,
                0.5333333333333333,
            ),
            ("eas n  b", "bana an", 0.4, 0.42857142857142855),
            (
                "n",
                "t tbtblanclt blnlbcccacsntcss",
                0.06666666666666667,
                1.0,
            ),
            (
                "t crrcaa",
                "tbrclaaaeaeras erlca ntsr",
                0.30303030303030304,
                0.6666666666666666,
            ),
            (
                "rcrcrra",
                "ncsacccnsbra trrrnbraaaeabr",
                0.23529411764705882,
                0.5714285714285714,
            ),
            ("rabn srs", "aenrrnrareranclb", 0.25, 0.42857142857142855),
            ("n btalb", "tebctt", 0.3076923076923077, 0.3333333333333333),
            ("cecnab", "nctaclrl la ", 0.3333333333333333, 0.4),
            ("b a rn", "al rserbbabbee", 0.3, 0.6),
            ("c", "cltelcrr", 0.2222222222222222, 1.0),
            (
                " beaclbe",
                "atbebsabebna rlescarabceacaete",
                0.3157894736842105,
                0.6666666666666666,
            ),
        ];
        for (a, b, want_ratio, want_sim) in rows {
            assert!(
                (ratio(a, b) - want_ratio).abs() < 1e-12,
                "ratio {a:?} {b:?}"
            );
            assert!(
                (text_similarity(a, b) - want_sim).abs() < 1e-12,
                "sim {a:?} {b:?}"
            );
        }
    }
}
