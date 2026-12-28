//! Evaluation records and optional local attempt-budget envelope. Nothing here
//! changes a verdict or opens a new connection. Transport headers are never logged.
use super::{
    core::{now_s, Core},
    http::{HttpClient, HttpResponse},
    json::{self, Json},
    llm::Provider,
    operations::digest,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
pub const BUDGET: &str = "EVALVIUM_REVIEW_BUDGET";
const RECORDS: usize = 5;
const RECEIPTS: usize = 12;
const MESSAGE_CHARS: usize = 32_768;
pub(crate) fn contract(input: &Json, old: &Json) -> Result<Json, String> {
    if old.is_null() && input.is_null() {
        return Ok(Json::Null);
    }
    let input = if input.is_null() { old } else { input };
    if !matches!(input, Json::Obj(_)) {
        return Err("Некорректная смета очереди.".into());
    }
    let integer = |k: &str, max: i64| -> Result<i64, String> {
        let v = input.get(k);
        if v.is_null() {
            return Ok(0);
        }
        let n = v
            .as_f64()
            .filter(|n| n.is_finite() && n.fract() == 0. && *n >= 0. && *n <= max as f64)
            .ok_or("Некорректный лимит очереди")?;
        Ok(n as i64)
    };
    let calls = integer("limit_calls", 1_000_000)?;
    let cap = integer("cap_micros", 1_000_000_000_000)?;
    let price = integer("reserve_micros", 1_000_000_000_000)?;
    let used = if old.is_null() {
        0
    } else {
        old.get("attempts")
            .as_f64()
            .filter(|x| x.fract() == 0. && *x >= 0. && *x <= 1_000_000_000_000.)
            .ok_or("Некорректный счётчик бюджета.")? as i64
    };
    let rate_in = integer("input_rate_micros", 1_000_000_000_000)?;
    let rate_out = integer("output_rate_micros", 1_000_000_000_000)?;
    if (cap > 0) != (price > 0) || (cap > 0 && price > cap) {
        return Err(
            "Укажите общий бюджет и максимальную цену одного запроса в одной валюте.".into(),
        );
    }
    if used > 0
        && (old.get("reserve_micros").i64_or(0) != price
            || (old.get("cap_micros").i64_or(0) > 0 && cap == 0)
            || (old.get("limit_calls").i64_or(0) > 0 && calls == 0))
    {
        return Err(
            "Для продолжения нельзя сбросить потраченный бюджет или изменить цену запроса.".into(),
        );
    }
    Ok(Json::obj()
        .with("attempts", used)
        .with("limit_calls", calls)
        .with("cap_micros", cap)
        .with("reserve_micros", price)
        .with("input_rate_micros", rate_in)
        .with("output_rate_micros", rate_out)
        .with("fragments", input.get("fragments").bool_or(false)))
}
fn reserve(meter: &mut Json) -> Result<bool, String> {
    let calls = meter.get("limit_calls").i64_or(0);
    let cap = meter.get("cap_micros").i64_or(0);
    if calls == 0 && cap == 0 {
        return Ok(false);
    }
    let n = meter
        .get("attempts")
        .i64_or(0)
        .checked_add(1)
        .ok_or(BUDGET)?;
    let piece = meter.get("reserve_micros").i64_or(0);
    if (calls > 0 && n > calls) || (cap > 0 && (piece <= 0 || n > cap / piece)) {
        return Err(BUDGET.into());
    }
    meter.set("attempts", n);
    Ok(true)
}
// Scrub known credential and entire lines with credential assignments before
// truncation. No binary blocks, headers, tool-call arguments or URLs are stored.
fn excerpt(s: &str, key: &str, limit: usize) -> String {
    let clean = if key.trim().is_empty() {
        s.to_owned()
    } else {
        s.replace(key.trim(), "[redacted]")
    };
    let mut out = String::new();
    let mut used = 0;
    let mut pem = false;
    for line in clean.lines() {
        let low = line.to_ascii_lowercase();
        if low.contains("-----begin") {
            pem = true;
        }
        let hidden = pem
            || [
                "authorization",
                "bearer ",
                "api_key",
                "api-key",
                "apikey",
                "access_token",
                "password",
                "secret",
                "пароль",
                "sk-",
                "ghp_",
                "github_pat_",
                "data:image/",
                "https://",
                "http://",
            ]
            .iter()
            .any(|needle| low.contains(needle));
        if low.contains("-----end") {
            pem = false;
        }
        if used > 0 {
            if used >= limit {
                break;
            }
            out.push('\n');
            used += 1;
        }
        for c in (if hidden { "[redacted]" } else { line })
            .chars()
            .take(limit - used)
        {
            out.push(c);
            used += 1;
        }
        if used >= limit {
            break;
        }
    }
    out
}
fn wire(body: &str, p: &Provider, fragments: bool) -> Json {
    let origin = super::llm::http_origin(&p.base_url)
        .map(|(scheme, host, port)| format!("{scheme}://{host}:{port}"))
        .unwrap_or_default();
    let route = digest(
        Json::from(vec![p.id.clone(), p.kind.clone(), origin])
            .to_string()
            .as_bytes(),
    );
    if body.len() > 1_048_576 {
        return Json::obj()
            .with("model", excerpt(&p.model, &p.api_key, 150))
            .with("bytes", body.len())
            .with("sha256", digest(body.as_bytes()))
            .with("at", now_s())
            .with("off_device", !p.is_private())
            .with("route_sha256", route)
            .with("bounded", true)
            .with("parts", Json::arr())
            .with("params", Json::Null);
    }
    let b = json::parse(body).unwrap_or_default();
    let mut parts = Vec::new();
    let mut remaining = MESSAGE_CHARS;
    let mut add = |role: &str, s: &str| {
        if parts.len() >= 24 {
            return;
        }
        let mut j = Json::obj()
            .with("role", role)
            .with("chars", s.chars().count())
            .with("sha256", digest(s.as_bytes()));
        if fragments && remaining > 0 {
            let part = excerpt(s, &p.api_key, remaining);
            remaining = remaining.saturating_sub(part.chars().count());
            j.set("excerpt_complete", part == s);
            j.set("excerpt", part);
        }
        parts.push(j);
    };
    if let Some(s) = b.get("system").as_str() {
        add("system", s);
    }
    for part in b.get("system").as_arr().iter().take(24) {
        if let Some(s) = part.get("text").as_str() {
            add("system", s);
        }
    }
    for m in b.get("messages").as_arr().iter().take(32) {
        let role = match m.get("role").as_str() {
            Some("system") => "system",
            Some("user") => "user",
            Some("tool") => "tool",
            Some("assistant") => "assistant",
            _ => "other",
        };
        let c = m.get("content");
        if let Some(s) = c.as_str() {
            add(role, s);
        }
        for part in c.as_arr().iter().take(32) {
            if let Some(s) = part.get("text").as_str() {
                add(role, s);
            }
        }
    }
    let mut params = Json::obj();
    for k in [
        "temperature",
        "top_p",
        "top_k",
        "min_p",
        "seed",
        "max_tokens",
        "max_completion_tokens",
        "frequency_penalty",
        "presence_penalty",
        "reasoning_effort",
    ] {
        if !b.get(k).is_null() {
            params.set(k, b.get(k).clone());
        }
    }
    for k in [
        "temperature",
        "top_p",
        "top_k",
        "min_p",
        "seed",
        "num_ctx",
        "num_predict",
        "repeat_penalty",
        "num_gpu",
        "num_thread",
    ] {
        if !b.get("options").get(k).is_null() {
            params.set(k, b.get("options").get(k).clone());
        }
    }
    let model = excerpt(b.get("model").as_str().unwrap_or(&p.model), &p.api_key, 150);
    Json::obj()
        .with("model", model)
        .with("params", params)
        .with("sha256", digest(body.as_bytes()))
        .with("bytes", body.len())
        .with("parts", parts)
        .with("at", now_s())
        .with("off_device", !p.is_private())
        .with("route_sha256", route)
}
pub struct Transport {
    pub core: Arc<Core>,
    pub provider: Provider,
    pub wid: String,
    pub run: u64,
}
impl HttpClient for Transport {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
        timeout: u64,
    ) -> Result<HttpResponse, String> {
        self.request_cancellable(method, url, headers, body, timeout, &AtomicBool::new(false))
    }
    fn request_cancellable(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
        timeout: u64,
        cancel: &AtomicBool,
    ) -> Result<HttpResponse, String> {
        if self.wid.is_empty() || method != "POST" || !self.core.running.load(Ordering::Acquire) {
            if self.run != 0 {
                return Err(super::http::CANCELLED.into());
            }
            return self
                .core
                .http
                .request_cancellable(method, url, headers, body, timeout, cancel);
        }
        let (fragments, rate_in, rate_out) = {
            let mut ws = self.core.ws.lock().unwrap_or_else(|e| e.into_inner());
            if cancel.load(Ordering::Acquire)
                || self.core.run_id.load(Ordering::Acquire) != self.run
            {
                return Err(super::http::CANCELLED.into());
            }
            if !self.provider.is_private() && reserve(&mut ws.checkpoint.meter)? {
                // Refuse the send if the durable reservation failed. Never refund
                // an ambiguous network error or implicitly reset a paused budget.
                self.core
                    .write_session_locked(&ws)
                    .map_err(|_| format!("{BUDGET}: не удалось сохранить резерв"))?;
            }
            (
                ws.checkpoint.meter.get("fragments").bool_or(false),
                ws.checkpoint.meter.get("input_rate_micros").i64_or(0),
                ws.checkpoint.meter.get("output_rate_micros").i64_or(0),
            )
        };
        let mut j = wire(body.unwrap_or(""), &self.provider, fragments);
        let reply = self
            .core
            .http
            .request_cancellable(method, url, headers, body, timeout, cancel);
        if let Ok(resp) = &reply {
            j.set("http_status", resp.status as i64);
            let r = if resp.body.len() <= 1_048_576 {
                json::parse(&resp.body).unwrap_or_default()
            } else {
                Json::Null
            };
            let usage = r.get("usage");
            if let Some(value) = usage
                .get("cost")
                .as_f64()
                .filter(|v| v.is_finite() && *v >= 0.)
            {
                j.set("reported_cost", value);
                if let Some(currency) = usage
                    .get("currency")
                    .as_str()
                    .filter(|c| c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()))
                {
                    j.set("currency", currency.to_uppercase());
                }
            }
            for (to, keys) in [
                (
                    "tokens_in",
                    ["prompt_tokens", "input_tokens", "prompt_eval_count"],
                ),
                (
                    "tokens_out",
                    ["completion_tokens", "output_tokens", "eval_count"],
                ),
            ] {
                if let Some(x) = keys
                    .iter()
                    .find_map(|k| usage.get(k).as_f64().or_else(|| r.get(k).as_f64()))
                    .filter(|x| *x >= 0. && x.fract() == 0.)
                {
                    j.set(to, x);
                }
            }
        }
        if !self.provider.is_private() && (rate_in > 0 || rate_out > 0) {
            if let (Some(a), Some(b)) = (j.get("tokens_in").as_f64(), j.get("tokens_out").as_f64())
            {
                let estimated = (a * rate_in as f64 + b * rate_out as f64) / 1_000_000_000_000.;
                if estimated.is_finite() {
                    j.set("tariff_estimate", estimated);
                }
            }
        }
        let mut q = self.core.queue.lock().unwrap_or_else(|e| e.into_inner());
        if self.run == self.core.run_id.load(Ordering::Acquire) {
            let r = q.receipts.entry(self.wid.clone()).or_default();
            r.0 = r.0.saturating_add(1);
            if r.1.len() == RECEIPTS {
                r.1.remove(0);
            }
            r.1.push(j);
            // Bound retained prompt text across a whole review. Digests survive
            // truncation; older attempts are marked explicitly, never reconstructed.
            let mut retained = 0usize;
            for receipt in r.1.iter_mut().rev() {
                if let Some(Json::Arr(parts)) = receipt.get_mut("parts") {
                    for part in parts {
                        let bytes = part.get("excerpt").as_str().map_or(0, str::len);
                        if retained.saturating_add(bytes) > 96 * 1024 {
                            part.remove("excerpt");
                            part.set("excerpt_complete", false);
                        } else {
                            retained += bytes;
                        }
                    }
                }
            }
        }
        reply
    }
}
pub(super) fn commit(core: &Core, wid: &str, mode: &str, receipts: Option<(usize, Vec<Json>)>) {
    let mut ws = core.ws.lock().unwrap_or_else(|e| e.into_inner());
    let Some(w) = ws.works.iter().find(|w| w.id == wid) else {
        return;
    };
    let Some(o) = ws.outcomes.get(wid) else {
        return;
    };
    let (n, calls) = receipts.unwrap_or_default();
    let r = core.rubric_for(&ws, w);
    let rubric = Json::obj()
        .with(
            "thresholds",
            vec![Json::from(r.p3), Json::from(r.p4), Json::from(r.p5)],
        )
        .with(
            "items",
            r.items
                .into_iter()
                .map(|c| {
                    Json::obj()
                        .with("name", c.name)
                        .with("desc", c.desc)
                        .with("max", c.max)
                        .with("competencies", c.competencies)
                })
                .collect::<Vec<_>>(),
        );
    let (checked, missing) = super::evidence::counts(&o.llm);
    let evidence = ["rubric", "error_details", "ai_details", "tasks"]
        .iter()
        .flat_map(|k| o.llm.get(k).as_arr())
        .flat_map(|e| e.get("quotes").as_arr())
        .map(|e| digest(e.to_string().as_bytes()))
        .collect::<Vec<_>>();
    let anchors = ["rubric", "error_details", "ai_details", "tasks"]
        .iter()
        .flat_map(|k| {
            o.llm
                .get(k)
                .as_arr()
                .iter()
                .enumerate()
                .map(move |(i, row)| (k, i, row))
        })
        .flat_map(|(k, i, row)| {
            row.get("quotes").as_arr().iter().map(move |q| {
                Json::obj()
                    .with("section", *k)
                    .with("index", i)
                    .with(
                        "match",
                        q.get("match")
                            .as_str()
                            .filter(|s| matches!(*s, "exact" | "similar" | "multiple" | "missing"))
                            .unwrap_or("unknown"),
                    )
                    .with(
                        "locations",
                        q.get("locations")
                            .as_arr()
                            .iter()
                            .take(4)
                            .map(|pos| {
                                Json::obj()
                                    .with("start", pos.get("start").clone())
                                    .with("end", pos.get("end").clone())
                            })
                            .collect::<Vec<_>>(),
                    )
                    .with("quote_sha256", digest(q.get("text").str_or("").as_bytes()))
            })
        })
        .take(80)
        .collect::<Vec<_>>();
    let models: std::collections::BTreeSet<_> = calls
        .iter()
        .map(|c| {
            Json::obj()
                .with("model", c.get("model").clone())
                .with("params", c.get("params").clone())
                .with("route", c.get("route_sha256").clone())
                .to_string()
        })
        .collect();
    let serialized_rubric = rubric.to_string();
    let mut card = Json::obj()
        .with("schema", 1)
        .with("at", now_s())
        .with("source", mode)
        .with("work_sha256", w.revision.clone())
        .with("files_sha256", w.file_digests.clone())
        .with("rubric_sha256", digest(serialized_rubric.as_bytes()))
        .with(
            "rubric",
            if serialized_rubric.len() <= 65_536 {
                rubric
            } else {
                Json::Null
            },
        )
        .with("anchors", anchors)
        .with(
            "model_config_sha256",
            if n > 0 {
                Some(digest(
                    Json::from(models.into_iter().collect::<Vec<_>>())
                        .to_string()
                        .as_bytes(),
                ))
            } else {
                None
            },
        )
        .with("model", o.model.clone())
        .with("grade", o.final_grade())
        .with("checked_quotes", checked)
        .with("missing_quotes", missing)
        .with(
            "evidence_sha256",
            digest(Json::from(evidence).to_string().as_bytes()),
        )
        .with("total_calls", n)
        .with("calls", calls);
    if let Some(prev) = w.passports.last() {
        let changes = [
            "work_sha256",
            "rubric_sha256",
            "model_config_sha256",
            "evidence_sha256",
            "grade",
            "source",
        ]
        .into_iter()
        .filter(|k| !prev.get(k).is_null() && !card.get(k).is_null() && prev.get(k) != card.get(k))
        .map(String::from)
        .collect::<Vec<_>>();
        card.set("changes", changes);
    }
    let w = ws.works.iter_mut().find(|w| w.id == wid).unwrap();
    if w.passports.len() >= RECORDS {
        w.passports.remove(0);
    }
    w.passports.push(card);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_secret_or_image_in_receipt() {
        let p = Provider::from_json(&Json::obj().with("api_key", "test-secret-key"));
        let doc = r#"{"model":"demo","temperature":0.2,"messages":[{"role":"system","content":"Hello\nAuthorization: Bearer MYTOKEN"},{"role":"user","content":[{"type":"text","text":"a test-secret-key"},{"type":"image_url","image_url":{"url":"data:image/png;base64,IMAGEBYTES"}}]}]}"#;
        let result = wire(doc, &p, true).to_string();
        assert!(!["MYTOKEN", "test-secret-key", "IMAGEBYTES"]
            .iter()
            .any(|s| result.contains(s)));
        assert!(result.contains("Hello"));
        assert!(!wire(doc, &p, false).to_string().contains("Hello"));
    }
    #[test]
    fn reserves_before_send_and_never_resets_on_resume() {
        let make = |cap: i64| {
            Json::obj()
                .with("cap_micros", cap)
                .with("reserve_micros", 250)
        };
        let mut a = contract(&make(500), &Json::Null).unwrap();
        assert_eq!(reserve(&mut a), Ok(true));
        assert_eq!(reserve(&mut a), Ok(true));
        assert!(reserve(&mut a).is_err());
        let mut restored = contract(&Json::Null, &a).unwrap();
        assert!(reserve(&mut restored).is_err());
        assert!(contract(&Json::obj(), &a).is_err());
        let mut raised = contract(&make(750), &a).unwrap();
        assert_eq!(reserve(&mut raised), Ok(true));
        assert!(reserve(&mut raised).is_err());
    }
}
