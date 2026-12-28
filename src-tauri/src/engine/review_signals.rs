//! Descriptive pair comparison only. No path to grades, flags, or sanctions.
use super::{json::Json, meta::FileMeta};
use std::collections::{BTreeSet, HashSet};
fn scramble(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn signature(a: &HashSet<u64>, b: &HashSet<u64>) -> Json {
    if a.len().min(b.len()) < 24 {
        return Json::Null;
    }
    let mut bottom = BTreeSet::new();
    for x in a.union(b) {
        let h = (scramble(*x), *x);
        if bottom.len() < 128 || bottom.last().is_some_and(|v| h < *v) {
            bottom.insert(h);
            if bottom.len() > 128 {
                bottom.pop_last();
            }
        }
    }
    let n = bottom.len();
    let shared = bottom
        .iter()
        .filter(|(_, v)| a.contains(v) && b.contains(v))
        .count();
    Json::obj()
        .with("n", n)
        .with("hits", shared)
        .with("pct", 100. * shared as f64 / n as f64)
}
fn style(text: &str) -> Json {
    let mut chars = 0;
    let mut words = 0;
    let mut long = 0;
    for w in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(10000)
    {
        let n = w.chars().count();
        chars += n;
        long += usize::from(n >= 8);
        words += 1;
    }
    if words < 80 {
        return Json::Null;
    }
    Json::obj()
        .with("words", words)
        .with("mean_word_length", chars as f64 / words as f64)
        .with("long_word_pct", 100. * long as f64 / words as f64)
}
pub(super) fn pair(
    a: &HashSet<u64>,
    b: &HashSet<u64>,
    prose: Option<(&str, &str)>,
    meta: Option<(&FileMeta, &FileMeta)>,
) -> Json {
    let mut j = Json::obj().with("bottom_k", signature(a, b));
    if let Some((x, y)) = prose {
        j.set("style", vec![style(x), style(y)]);
    }
    if let Some((x, y)) = meta {
        let same = |a: &str, b: &str| {
            (!a.trim().is_empty() && !b.trim().is_empty())
                .then(|| a.trim().to_lowercase() == b.trim().to_lowercase())
        };
        j.set(
            "office",
            Json::obj()
                .with("author", same(&x.creator, &y.creator))
                .with("last_editor", same(&x.last_by, &y.last_by))
                .with(
                    "edit_minutes",
                    vec![
                        Json::from(x.total_time.filter(|n| *n > 0)),
                        Json::from(y.total_time.filter(|n| *n > 0)),
                    ],
                )
                .with(
                    "shared_edit_sessions",
                    if x.revision_ids.is_empty() || y.revision_ids.is_empty() {
                        None
                    } else {
                        Some(x.revision_ids.intersection(&y.revision_ids).count())
                    },
                ),
        );
    }
    j
}
#[test]
fn explainable_shingles_missing_and_metadata() {
    let a = (0..40).collect();
    let b = (20..60).collect();
    let x = signature(&a, &b);
    assert_eq!(x.get("n").i64_or(0), 60);
    assert_eq!(x.get("hits").i64_or(0), 20);
    assert_eq!(signature(&a, &a).get("pct").as_f64(), Some(100.));
    assert!(signature(&a, &HashSet::new()).is_null());
    let x = pair(
        &a,
        &b,
        Some(("few words", "same")),
        Some((&FileMeta::default(), &FileMeta::default())),
    );
    assert!(x.get("office").get("author").is_null());
    assert!(x.get("style").idx(0).is_null());
}
