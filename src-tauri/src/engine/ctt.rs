//! Классическая теория тестов. Разные варианты шкалы считаем раздельно.
use super::{core::Core, evidence, json::Json};
use std::collections::BTreeMap;

fn indices(mut pairs: Vec<(f64, f64)>) -> Json {
    let n = pairs.len();
    if n == 0 {
        return Json::Null;
    }
    let p = pairs.iter().map(|x| x.0).sum::<f64>() / n as f64;
    let mean = pairs.iter().map(|x| x.1).sum::<f64>() / n as f64;
    let mut xx = 0.;
    let mut xy = 0.;
    let mut yy = 0.;
    for (x, y) in &pairs {
        xx += (x - p).powi(2);
        xy += (x - p) * (y - mean);
        yy += (y - mean).powi(2)
    }
    let r = if n >= 3 && xx > 1e-12 && yy > 1e-12 {
        Some((xy / (xx * yy).sqrt()).clamp(-1., 1.))
    } else {
        None
    };
    pairs.sort_by(|a, b| a.1.total_cmp(&b.1));
    let k = (n as f64 * 0.27).round() as usize;
    // Одинаковый балл на границе группы получает одинаковый вес.
    let tail = |cut: usize, low: bool| {
        let mut sum = 0.;
        let mut tied = 0.;
        let mut nt = 0;
        let mut count = 0;
        for &(x, y) in &pairs {
            let d = y - pairs[cut].1;
            if d == 0. {
                tied += x;
                nt += 1
            } else if (d < 0.) == low {
                sum += x;
                count += 1
            }
        }
        (sum + tied * (k - count) as f64 / nt as f64) / k as f64
    };
    let d = if n >= 4 && yy > 1e-12 {
        Some(tail(n - k, false) - tail(k - 1, true))
    } else {
        None
    };
    Json::obj()
        .with("n", n)
        .with("p", p)
        .with("d", d)
        .with("r", r)
        .with("extreme", p > 0.95 || p < 0.05)
        .with("weak", r.is_some_and(|x| x < 0.1))
}

/// Raw-score alpha, not item reliability and not proof of validity. Sample
/// variance denominators cancel. Negative estimates are data, not zero.
fn reliability(rows: &[Vec<f64>]) -> Json {
    let n = rows.len();
    let k = rows.first().map_or(0, Vec::len);
    let result = Json::obj().with("n", n).with("k", k);
    let unavailable = |reason: &str| {
        result
            .clone()
            .with("alpha", Json::Null)
            .with("reason", reason)
    };
    if n < 5 {
        return unavailable("small_sample");
    }
    if k < 2 {
        return unavailable("one_item");
    }
    if rows
        .iter()
        .any(|r| r.len() != k || r.iter().any(|v| !v.is_finite()))
    {
        return unavailable("incomplete");
    }
    let mut means = vec![0.; k];
    let mut total_mean = 0.;
    let mut total_ss = 0.;
    let mut items_ss = 0.;
    for (i, row) in rows.iter().enumerate() {
        let count = (i + 1) as f64;
        for (m, x) in means.iter_mut().zip(row) {
            let d = x - *m;
            *m += d / count;
            items_ss += d * (x - *m);
        }
        let t = row.iter().sum::<f64>();
        let d = t - total_mean;
        total_mean += d / count;
        total_ss += d * (t - total_mean);
    }
    if total_ss <= 0. {
        return unavailable("constant_total");
    }
    let alpha = k as f64 / (k - 1) as f64 * (1. - items_ss / total_ss);
    if !alpha.is_finite() {
        return unavailable("non_finite");
    }
    result.with("alpha", alpha).with("reason", "")
}

pub fn analyze(core: &Core, p: &Json) -> Json {
    let group = p.get("group").str_or("");
    let subject = p.get("subject").str_or("");
    let st = core.settings();
    let ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let mut sets = BTreeMap::<(String, String, String), Vec<Vec<f64>>>::new();
    let mut last = BTreeMap::<(String, String, String), (u64, String, String, Vec<f64>)>::new();
    // Для межзаданных показателей нужен один и тот же комплект работ.
    // Повторные попытки учитываем по последней завершённой проверке.
    let mut participants =
        BTreeMap::<(String, String), BTreeMap<String, (u64, String, f64)>>::new();
    let mut tasks = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut excluded = 0;
    for w in &ws.works {
        if w.group != group {
            continue;
        }
        let Some(set) = core.set_for_work(&ws, w) else {
            continue;
        };
        if !subject.is_empty() && st.get("set_subjects").get(&set.id).str_or("") != subject {
            continue;
        }
        let Some(o) = ws
            .outcomes
            .get(&w.id)
            .filter(|o| o.status == "done" && o.final_grade().is_some())
        else {
            continue;
        };
        let criteria = o.llm.get("rubric").as_arr();
        if criteria.is_empty()
            || o.llm.get("rubric_incomplete").bool_or(false)
            || criteria.iter().any(|c| {
                evidence::rejected(c)
                    || c.get("max").f64_or(0.) <= 0.
                    || !c
                        .get("points")
                        .as_f64()
                        .is_some_and(|x| (0.0..=c.get("max").f64_or(0.)).contains(&x))
            })
        {
            excluded += 1;
            continue;
        }
        let schema = Json::from(
            criteria
                .iter()
                .map(|c| {
                    Json::obj()
                        .with("name", c.get("name").clone())
                        .with("max", c.get("max").clone())
                })
                .collect::<Vec<_>>(),
        )
        .to_string();
        let points = criteria
            .iter()
            .map(|c| c.get("points").f64_or(0.))
            .sum::<f64>();
        tasks
            .entry(w.semester.clone())
            .or_default()
            .insert(set.id.clone());
        let authors = core.authors(&ws, w).0;
        if authors.len() == 1 && !authors[0].trim().is_empty() {
            let key = (w.semester.clone(), set.id.clone(), authors[0].clone());
            let stamp = (o.checked_at, w.id.as_str());
            if last
                .get(&key)
                .is_none_or(|old| (old.0, old.1.as_str()) < stamp)
            {
                last.insert(
                    key,
                    (
                        o.checked_at,
                        w.id.clone(),
                        schema.clone(),
                        criteria
                            .iter()
                            .map(|c| c.get("points").f64_or(0.))
                            .collect(),
                    ),
                );
            }
        }
        for student in core
            .authors(&ws, w)
            .0
            .into_iter()
            .filter(|s| !s.trim().is_empty())
        {
            let results = participants
                .entry((w.semester.clone(), student))
                .or_default();
            if results.get(&set.id).is_none_or(|old| old.0 <= o.checked_at) {
                results.insert(set.id.clone(), (o.checked_at, schema.clone(), points));
            }
        }
        sets.entry((w.semester.clone(), set.id.clone(), schema))
            .or_default()
            .push(
                criteria
                    .iter()
                    .map(|c| c.get("points").f64_or(0.))
                    .collect(),
            );
    }
    let mut schema_counts = BTreeMap::<(String, String), usize>::new();
    for (term, set, _) in sets.keys() {
        *schema_counts
            .entry((term.clone(), set.clone()))
            .or_default() += 1;
    }
    let mut rows = Json::arr();
    for ((semester, id, schema), cases) in sets {
        let individuals = last
            .iter()
            .filter(|((term, set, _), (_, _, sig, _))| {
                *term == semester && *set == id && *sig == schema
            })
            .map(|(_, (_, _, _, row))| row.clone())
            .collect::<Vec<_>>();
        let signature = schema;
        let schema = super::json::parse(&signature).unwrap_or_default();
        let max = schema
            .as_arr()
            .iter()
            .map(|c| c.get("max").f64_or(0.))
            .sum::<f64>();
        let total = cases
            .iter()
            .map(|r| r.iter().sum::<f64>())
            .collect::<Vec<_>>();
        let mut items = Json::arr();
        for (i, c) in schema.as_arr().iter().enumerate() {
            let m = c.get("max").f64_or(0.);
            let pairs = cases
                .iter()
                .zip(&total)
                .map(|(r, t)| (r[i] / m, t - r[i]))
                .collect();
            items.push(
                indices(pairs)
                    .with("name", c.get("name").clone())
                    .with("max", m),
            )
        }
        let task_count = tasks[&semester].len();
        let pairs = participants
            .iter()
            .filter(|((term, _), _)| *term == semester)
            .map(|(_, r)| r)
            .filter(|r| task_count > 1 && r.len() == task_count)
            .filter_map(|r| {
                let (_, shape, score) = r.get(&id)?;
                if *shape != signature
                    || r.keys().any(|other| {
                        *other != id
                            && schema_counts
                                .get(&(semester.clone(), other.clone()))
                                .copied()
                                .unwrap_or(0)
                                != 1
                    })
                {
                    return None;
                }
                let rest = r.values().map(|v| v.2).sum::<f64>() - score;
                Some((*score / max, rest))
            })
            .collect();
        let other = indices(pairs);
        let p = total.iter().sum::<f64>() / (max * cases.len() as f64);
        rows.push(
            Json::obj()
                .with("other", other)
                .with("extreme", p > 0.95 || p < 0.05)
                .with("semester", semester)
                .with("reliability", reliability(&individuals))
                .with("set", id)
                .with("max", max)
                .with("n", cases.len())
                .with("p", p)
                .with("items", items),
        );
    }
    Json::obj().with("rows", rows).with("excluded", excluded)
}
#[test]
fn discrimination_and_ties() {
    let v = indices(vec![(0., 4.), (0., 3.), (1., 1.), (1., 2.)]);
    assert_eq!(v.get("d").as_f64(), Some(-1.));
    assert!(v.get("weak").bool_or(false));
    assert_eq!(v.get("p").as_f64(), Some(0.5));
    let v = indices(vec![(1., 1.); 4]);
    assert!(v.get("r").is_null() && v.get("d").is_null() && v.get("extreme").bool_or(false));
    let v = indices(vec![(0., 1.), (1., 1.), (1., 3.), (1., 4.)]);
    assert_eq!(v.get("d").as_f64(), Some(0.5));
}

#[test]
fn raw_alpha_excludes_incomparable_and_undefined() {
    let alpha = |rows: &[Vec<f64>]| reliability(rows).get("alpha").as_f64();
    let rows = (1..=5)
        .map(|i| vec![i as f64, i as f64])
        .collect::<Vec<_>>();
    assert_eq!(alpha(&rows), Some(1.));
    assert_eq!(alpha(&rows[..4]), None);
    assert_eq!(alpha(&vec![vec![2.]; 5]), None);
    assert_eq!(alpha(&vec![vec![2., 1.]; 5]), None);
    let inverse = (1..=5)
        .map(|i| vec![i as f64, 10. - i as f64 * 0.5])
        .collect::<Vec<_>>();
    assert!((alpha(&inverse).unwrap() + 8.).abs() < 1e-10);
    let mut broken = rows;
    broken[2].clear();
    assert_eq!(alpha(&broken), None);
}
