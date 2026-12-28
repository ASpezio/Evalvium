//! Canvas REST API. Credentials live for one request; actions refer exclusively to Canvas IDs.
use super::{
    core::Core,
    crypto,
    http::{HttpClient, RawResponse},
    json::{self, Json},
    llm::http_origin,
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
const PAGE: usize = 4 * 1024 * 1024;
type PendingApprovals = HashMap<String, (Instant, String)>;
static APPROVALS: LazyLock<Mutex<PendingApprovals>> = LazyLock::new(|| Mutex::new(HashMap::new()));
fn id(j: &Json) -> Result<u64, String> {
    // Canvas can negotiate string IDs (including IDs above JS's safe integer range).
    let s = match j.as_str() {
        Some(s) => s.to_owned(),
        None => {
            let n = j
                .as_f64()
                .filter(|n| {
                    n.is_finite() && n.fract() == 0. && *n > 0. && *n <= 9_007_199_254_740_991.
                })
                .ok_or("Invalid Canvas ID")?;
            format!("{n:.0}")
        }
    };
    s.parse::<u64>()
        .ok()
        .filter(|v| *v > 0 && v.to_string() == s)
        .ok_or("Invalid Canvas ID".into())
}
fn only(j: &Json, keys: &[&str]) -> Json {
    let mut o = Json::obj();
    for k in keys {
        o.set(k, j.get(k).clone())
    }
    o
}
struct Site<'a> {
    url: &'a str,
    token: &'a str,
    http: &'a dyn HttpClient,
}
impl<'a> Site<'a> {
    fn new(p: &'a Json, http: &'a dyn HttpClient) -> Result<Self, String> {
        let url = p.get("site").as_str().unwrap_or("").trim_end_matches('/');
        let (scheme, host, port) =
            http_origin(url).ok_or("Введите HTTPS-адрес Canvas / Enter the Canvas HTTPS origin")?;
        if port == 0
            || url.split_once("://").unwrap().1.contains(['/', '?', '#'])
            || (scheme != "https"
                && !host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|x| x.is_loopback()))
        {
            return Err("Canvas requires an HTTPS origin (without a path).".into());
        }
        let token = p.get("token").as_str().unwrap_or("");
        if token.is_empty() || token.len() > 4096 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid Canvas access token".into());
        }
        Ok(Self { url, token, http })
    }
    fn headers(&self) -> Vec<(String, String)> {
        vec![
            ("Authorization".into(), format!("Bearer {}", self.token)),
            ("Accept".into(), "application/json+canvas-string-ids".into()),
        ]
    }
    fn get(&self, url: &str, max: usize) -> Result<RawResponse, String> {
        if http_origin(url) != http_origin(self.url) {
            return Err("Canvas: cross-site link not followed".into());
        }
        let r = self
            .http
            .get_raw(url, &self.headers(), max, 30)
            .map_err(|_| "Canvas: network request failed")?;
        if !(200..300).contains(&r.status) {
            return Err(format!("Canvas HTTP {} (no redirects followed)", r.status));
        }
        if r.body.len() > max {
            return Err("Canvas response exceeds size limit".into());
        }
        Ok(r)
    }
    fn parse(&self, r: &RawResponse) -> Result<Json, String> {
        json::parse(std::str::from_utf8(&r.body).map_err(|_| "Invalid Canvas response")?)
            .map_err(|_| "Invalid Canvas JSON".into())
    }
    fn one(&self, path: &str) -> Result<Json, String> {
        self.parse(&self.get(&format!("{}/api/v1/{path}", self.url), PAGE)?)
    }
    fn list(&self, path: &str) -> Result<Vec<Json>, String> {
        let sep = if path.contains('?') { '&' } else { '?' };
        let endpoint = format!(
            "{}/api/v1/{}",
            self.url,
            path.split('?').next().unwrap_or("")
        );
        let mut next = Some(format!("{}/api/v1/{path}{sep}per_page=100", self.url));
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        let mut size = 0;
        while let Some(url) = next.take() {
            if !seen.insert(url.clone())
                || seen.len() > 100
                || url.split('?').next() != Some(endpoint.as_str())
            {
                return Err("Unexpected Canvas pagination link".into());
            }
            let r = self.get(&url, PAGE)?;
            size += r.body.len();
            if size > 16 * 1024 * 1024 {
                return Err("Canvas page limit reached".into());
            }
            let Json::Arr(mut part) = self.parse(&r)? else {
                return Err("Canvas expected a list".into());
            };
            rows.append(&mut part);
            if rows.len() > 10_000 {
                return Err("Canvas record limit reached".into());
            }
            for (_, h) in r
                .headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("link"))
            {
                for link in h.split(',') {
                    let Some((u, rel)) = link.trim().split_once('>') else {
                        continue;
                    };
                    if !rel
                        .split(';')
                        .any(|p| p.trim() == "rel=\"next\"" || p.trim() == "rel=next")
                    {
                        continue;
                    }
                    let u = u
                        .strip_prefix('<')
                        .ok_or("Invalid Canvas pagination link")?;
                    if next.is_some() {
                        return Err("Ambiguous Canvas pagination".into());
                    }
                    next = Some(if u.starts_with('/') && !u.starts_with("//") {
                        format!("{}{u}", self.url)
                    } else {
                        u.into()
                    });
                }
            }
        }
        Ok(rows)
    }
}
fn submission(site: &Site<'_>, c: u64, a: u64, u: u64, comments: bool) -> Result<Json, String> {
    let extra = if comments {
        "&include[]=submission_comments"
    } else {
        ""
    };
    let s = site.one(&format!(
        "courses/{c}/assignments/{a}/submissions/{u}?include[]=user{extra}"
    ))?;
    if id(s.get("user_id"))? != u
        || id(s.get("assignment_id"))? != a
        || id(s.get("user").get("id"))? != u
    {
        return Err("Canvas: submission identity changed".into());
    }
    Ok(s)
}
fn release_plan(
    site: &Site<'_>,
    c: u64,
    a: u64,
    u: u64,
    p: &Json,
) -> Result<(Json, String), String> {
    let s = submission(site, c, a, u, !p.get("comment").str_or("").is_empty())?;
    let task = site.one(&format!("courses/{c}/assignments/{a}"))?;
    if id(task.get("id"))? != a
        || id(task.get("course_id"))? != c
        || task.get("grading_type").as_str() != Some("points")
        || !task.get("group_category_id").is_null()
    {
        return Err("Only individual point-graded Canvas assignments are supported".into());
    }
    let score = p
        .get("points")
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0. && *v <= task.get("points_possible").f64_or(-1.))
        .ok_or("Grade is outside the Canvas points scale")?;
    let comment = p.get("comment").as_str().unwrap_or("");
    if comment.chars().count() > 5000 {
        return Err("Comment exceeds 5000 characters".into());
    }
    let out = Json::obj()
        .with("course", c.to_string())
        .with("assignment", a.to_string())
        .with("user", u.to_string())
        .with("name", s.get("user").get("name").clone())
        .with("assignment_name", task.get("name").clone())
        .with("old", s.get("score").clone())
        .with("new", score)
        .with("max", task.get("points_possible").clone())
        .with("comment", comment)
        .with(
            "comment_cursor",
            s.get("submission_comments")
                .as_arr()
                .iter()
                .filter_map(|x| id(x.get("id")).ok())
                .max()
                .map(|n| n.to_string()),
        )
        .with(
            "comments_visible",
            matches!(s.get("submission_comments"), Json::Arr(_)),
        )
        .with(
            "revision",
            only(
                &s,
                &[
                    "id",
                    "attempt",
                    "submitted_at",
                    "graded_at",
                    "grade",
                    "score",
                    "workflow_state",
                ],
            ),
        );
    let body = Json::obj().with(
        "submission",
        Json::obj().with("posted_grade", score.to_string()),
    );
    Ok((
        out,
        if comment.is_empty() {
            body
        } else {
            body.with("comment", Json::obj().with("text_comment", comment))
        }
        .to_string(),
    ))
}
/// Shared preview fence for outbound LMS writes. No personal data or raw token is retained.
pub(super) fn moodle_ticket(fp: String, previous: Option<&str>) -> Result<String, String> {
    let mut tickets = APPROVALS.lock().unwrap_or_else(|e| e.into_inner());
    tickets.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(300));
    if let Some(key) = previous {
        if tickets.remove(key).is_none_or(|(_, f)| f != fp) {
            return Err("План Moodle истёк или изменился. Обновите предпросмотр.".into());
        }
        return Ok(String::new());
    }
    if tickets.len() >= 64 {
        return Err("Слишком много открытых предпросмотров. Подождите пять минут.".into());
    }
    let ticket = crypto::to_code(&crypto::random(24)?);
    tickets.insert(ticket.clone(), (Instant::now(), fp));
    Ok(ticket)
}
fn fingerprint(core: &Core, site: &Site<'_>, plan: &Json) -> String {
    let id = Json::Arr(vec![
        core.data_dir.to_string_lossy().as_ref().into(),
        site.url.into(),
        site.token.into(),
        plan.clone(),
    ]);
    crypto::to_code(&crypto::sha256(id.to_string().as_bytes()))
}
pub(super) fn handle(core: &Arc<Core>, method: &str, p: &Json) -> Result<Json, String> {
    core.ensure_loaded()?;
    if core.app_mode() != super::app_mode::Mode::Full {
        return Err("Canvas API requires full edition".into());
    }
    if core.settings().get("blind_review").bool_or(false) {
        return Err(
            "Выйдите из слепого режима / Leave blind review before matching Canvas recipients"
                .into(),
        );
    }
    if method == "canvas_local_rows" {
        let group = p.get("group").str_or("");
        if group.trim().is_empty() {
            return Err("Specify a local gradebook group".into());
        }
        let doc = core
            .journal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .checked_document()?;
        return Ok(Json::Arr(
            doc.get("entries")
                .as_arr()
                .iter()
                .filter(|r| {
                    r.get("group").as_str() == Some(&group) && r.get("grade").as_f64().is_some()
                })
                .map(|r| only(r, &["student", "code", "grade", "comment"]))
                .collect(),
        ));
    }
    let site = Site::new(p, &*core.http)?;
    if method == "canvas_courses" {
        let rows = site.list("courses?enrollment_type=teacher&enrollment_state=active")?;
        return Ok(Json::Arr(
            rows.iter()
                .map(|j| only(j, &["id", "name", "course_code"]))
                .collect(),
        ));
    }
    let c = id(p.get("course"))?;
    if method == "canvas_assignments" {
        let rows = site.list(&format!("courses/{c}/assignments"))?;
        return Ok(Json::Arr(
            rows.iter()
                .map(|j| only(j, &["id", "name", "points_possible", "grading_type"]))
                .collect(),
        ));
    }
    let a = id(p.get("assignment"))?;
    if method == "canvas_submissions" {
        let rows = site.list(&format!(
            "courses/{c}/assignments/{a}/submissions?include[]=user"
        ))?;
        let mut ids = HashSet::new();
        let mut out = Vec::new();
        for row in rows {
            let u = id(row.get("user_id"))?;
            if id(row.get("assignment_id"))? != a
                || id(row.get("user").get("id"))? != u
                || !ids.insert(u)
            {
                return Err("Ambiguous Canvas submission identity".into());
            }
            out.push(
                only(
                    &row,
                    &["user_id", "score", "submitted_at", "workflow_state"],
                )
                .with("name", row.get("user").get("name").clone()),
            );
        }
        return Ok(Json::Arr(out));
    }
    let u = id(p.get("user"))?;
    if method == "canvas_import" {
        return import(core, &site, c, a, u, p);
    }
    if !matches!(method, "canvas_preview" | "canvas_apply") {
        return Err("Unknown Canvas action".into());
    }
    if method == "canvas_apply" && !p.get("confirmed").bool_or(false) {
        return Err("Confirm the visible Canvas preview first".into());
    }
    let (plan, body) = release_plan(&site, c, a, u, p)?;
    let fp = fingerprint(core, &site, &plan);
    let mut tickets = APPROVALS.lock().unwrap_or_else(|e| e.into_inner());
    tickets.retain(|_, (t, _)| t.elapsed() < Duration::from_secs(300));
    if method == "canvas_preview" {
        if tickets.len() >= 64 {
            return Err("Too many pending Canvas previews; wait five minutes".into());
        }
        let ticket = crypto::to_code(&crypto::random(24)?);
        tickets.insert(ticket.clone(), (Instant::now(), fp));
        return Ok(plan.with("ticket", ticket));
    }
    if tickets
        .remove(&p.get("ticket").str_or(""))
        .is_none_or(|(_, f)| f != fp)
    {
        return Err("Canvas preview expired or changed. Review again.".into());
    }
    drop(tickets);
    let mut hdr = site.headers();
    hdr.push(("Content-Type".into(), "application/json".into()));
    let response = site
        .http
        .request(
            "PUT",
            &format!(
                "{}/api/v1/courses/{c}/assignments/{a}/submissions/{u}",
                site.url
            ),
            &hdr,
            Some(&body),
            30,
        )
        .map_err(|_| "Unconfirmed Canvas result: refresh before retrying")?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "Canvas HTTP {}: refresh before retrying",
            response.status
        ));
    }
    let reply = json::parse(&response.body).map_err(|_| "Canvas did not confirm the submission")?;
    if id(reply.get("user_id"))? != u
        || id(reply.get("assignment_id"))? != a
        || reply.get("score").as_f64() != plan.get("new").as_f64()
    {
        return Err("Canvas did not confirm this grade. Refresh before retrying.".into());
    }
    let comment = plan.get("comment").as_str().unwrap_or("");
    let comment_confirmed = if comment.is_empty() {
        None
    } else {
        let cursor = id(plan.get("comment_cursor")).unwrap_or(0);
        Some(
            plan.get("comments_visible").bool_or(false)
                && submission(&site, c, a, u, true).ok().is_some_and(|s| {
                    s.get("submission_comments").as_arr().iter().any(|r| {
                        id(r.get("id")).is_ok_and(|v| v > cursor)
                            && r.get("comment").as_str() == Some(comment)
                    })
                }),
        )
    };
    Ok(Json::obj()
        .with("confirmed", true)
        .with("comment_confirmed", comment_confirmed))
}
fn import(
    core: &Arc<Core>,
    site: &Site<'_>,
    c: u64,
    a: u64,
    u: u64,
    p: &Json,
) -> Result<Json, String> {
    if !p.get("confirmed").bool_or(false) {
        return Err("Confirm local import".into());
    }
    let group = p.get("group").str_or("");
    if group.trim().is_empty() {
        return Err("Выберите локальную группу / Choose a local group".into());
    }
    let s = submission(site, c, a, u, false)?;
    let name = s.get("user").get("name").str_or("");
    if name.trim().is_empty() {
        return Err("Canvas: no recipient name".into());
    }
    let root = core.data_dir.join("canvas");
    std::fs::create_dir_all(&root).map_err(|_| "Cannot create import folder")?;
    if !std::fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir())
        || root
            .canonicalize()
            .ok()
            .and_then(|r| r.parent().map(std::path::Path::to_path_buf))
            != core.data_dir.canonicalize().ok()
    {
        return Err("Canvas import requires a private profile directory".into());
    }
    let stage = tempfile::Builder::new()
        .prefix("submission-")
        .tempdir_in(&root)
        .map_err(|_| "Cannot create import folder")?;
    let dir = stage.path().join(format!(
        "{}_{}_assignsubmission_file_",
        super::moodle_ws::safe_name(&name)
            .chars()
            .take(80)
            .collect::<String>(),
        u
    ));
    std::fs::create_dir(&dir).map_err(|_| "Cannot create submission folder")?;
    let ns = crypto::to_code(&crypto::sha256(site.url.as_bytes()));
    let part = format!("canvas-{}-{c}-{a}-{u}", &ns[..12]);
    let mut count = 0;
    let mut total = 0;
    let fs = s.get("attachments").as_arr();
    if fs.len() > 32 {
        return Err("At most 32 attachments per submission".into());
    }
    for (i, f) in fs.iter().enumerate() {
        let url = f
            .get("url")
            .as_str()
            .ok_or("Canvas attachment unavailable")?;
        let label = super::moodle_ws::safe_name(&f.get("filename").str_or("attachment"));
        let ext = std::path::Path::new(&label)
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !super::core::SUPPORTED.contains(&ext.as_str()) {
            return Err("Canvas attachment format not supported. Nothing imported.".into());
        }
        let fid = id(f.get("id"))?;
        let expected = format!("{}/files/{fid}/download", site.url);
        if url.split('?').next() != Some(expected.as_str()) {
            return Err("Canvas file host/path unsupported; no token forwarded.".into());
        }
        let b = site.get(url, 32 * 1024 * 1024)?;
        total += b.body.len();
        if total > 64 * 1024 * 1024 {
            return Err("Canvas submission exceeds 64 MiB".into());
        }
        super::vault::write(
            dir.join(format!(
                "{part}-{i}-{}",
                label.chars().take(120).collect::<String>()
            )),
            &b.body,
        )
        .map_err(|_| "Could not store the submitted attachment")?;
        count += 1;
    }
    if let Some(text) = s.get("body").as_str().filter(|s| !s.trim().is_empty()) {
        // Treat remote HTML as inert source material (never load it in a webview).
        let plain = super::moodle::strip_tags(text);
        if !plain.trim().is_empty() {
            super::vault::write(dir.join(format!("{part}-answer.txt")), plain.as_bytes())
                .map_err(|_| "Could not store the submitted text")?;
            count += 1;
        }
    }
    if count == 0 {
        return Err("Canvas: no supported submitted text or attachments".into());
    }
    let mut q = Json::obj()
        .with("path", stage.path().to_string_lossy().as_ref())
        .with("group", group)
        .with("code", p.get("code").clone())
        .with("semester", p.get("semester").clone())
        .with("free_check", p.get("free_check").bool_or(false));
    q.set("roster", false);
    let result = super::api::handle_inner(core, "moodle_import", &q);
    let referenced = core
        .ws
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .works
        .iter()
        .any(|w| {
            std::iter::once(&w.path)
                .chain(w.sources.iter())
                .any(|p| std::path::Path::new(p).starts_with(stage.path()))
        });
    if referenced {
        let _path = stage.keep();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
        thread,
    };
    struct Local {
        url: String,
        stop: Arc<AtomicBool>,
        writes: Arc<AtomicUsize>,
        stale: Arc<AtomicBool>,
        fail: Arc<AtomicBool>,
        thread: Option<thread::JoinHandle<()>>,
    }
    impl Drop for Local {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.thread.take() {
                h.join().unwrap();
            }
        }
    }
    impl Local {
        fn start() -> Self {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            server.set_nonblocking(true).unwrap();
            let url = format!("http://{}", server.local_addr().unwrap());
            let stop = Arc::new(AtomicBool::new(false));
            let writes = Arc::new(AtomicUsize::new(0));
            let stale = Arc::new(AtomicBool::new(false));
            let fail = Arc::new(AtomicBool::new(false));
            let (done, n, changed, bad, host) = (
                stop.clone(),
                writes.clone(),
                stale.clone(),
                fail.clone(),
                url.clone(),
            );
            let handle = thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = server.accept() else {
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    };
                    stream
                        .set_read_timeout(Some(Duration::from_secs(3)))
                        .unwrap();
                    let mut rd = BufReader::new(&stream);
                    let mut line = String::new();
                    rd.read_line(&mut line).unwrap();
                    let method = line.split(' ').next().unwrap().to_string();
                    let path = line.split(' ').nth(1).unwrap().to_string();
                    let mut len = 0;
                    let mut token = false;
                    loop {
                        line.clear();
                        rd.read_line(&mut line).unwrap();
                        if line == "\r\n" || line.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            if k.eq_ignore_ascii_case("authorization") {
                                token = v.trim() == "Bearer synthetic-test-token"
                            }
                            if k.eq_ignore_ascii_case("content-length") {
                                len = v.trim().parse().unwrap()
                            }
                        }
                    }
                    let mut bytes = vec![0; len];
                    rd.read_exact(&mut bytes).unwrap();
                    drop(rd);
                    let mut link = String::new();
                    let mut status = "200 OK";
                    let body = if !token || bad.load(Ordering::SeqCst) {
                        status = "403 Forbidden";
                        "{}".into()
                    } else if path.contains("/api/v1/courses?") {
                        if path.contains("page=2&") {
                            r#"[{"id":"9007199254740993","name":"B"}]"#.into()
                        } else {
                            link=format!("Link: <{host}/api/v1/courses?page=2&per_page=100>; rel=\"next\"\r\n");
                            r#"[{"id":"12","name":"A"}]"#.into()
                        }
                    } else if path.starts_with("/api/v1/courses/12/assignments/24/submissions/37") {
                        if method == "PUT" {
                            let j = json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
                            assert_eq!(j.get("submission").get("posted_grade").as_str(), Some("8"));
                            assert_eq!(
                                j.get("comment").get("text_comment").as_str(),
                                Some("Synthetic feedback")
                            );
                            n.fetch_add(1, Ordering::SeqCst);
                            r#"{"user_id":"37","assignment_id":"24","score":8}"#.into()
                        } else {
                            let saved = n.load(Ordering::SeqCst) > 0;
                            let old = if saved {
                                8
                            } else if changed.load(Ordering::SeqCst) {
                                7
                            } else {
                                6
                            };
                            let comments = if saved {
                                r#"[{"id":"51","comment":"Synthetic feedback"}]"#
                            } else {
                                "[]"
                            };
                            format!(
                                r#"{{"id":"48","attempt":1,"user_id":"37","assignment_id":"24","user":{{"id":"37","name":"Synthetic Student"}},"score":{old},"submission_comments":{comments},"body":"<p>Synthetic student submission in a temporary profile.</p>","attachments":[{{"id":"49","filename":"example.txt","url":"{host}/files/49/download"}}]}}"#
                            )
                        }
                    } else if path == "/files/49/download" && method == "GET" {
                        "Synthetic second source about a laboratory exercise.".into()
                    } else if path.starts_with("/api/v1/courses/12/assignments/24?")
                        || path == "/api/v1/courses/12/assignments/24"
                    {
                        r#"{"id":"24","course_id":"12","name":"Exercise","grading_type":"points","points_possible":10}"#.into()
                    } else {
                        status = "404 Not Found";
                        "{}".into()
                    };
                    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{link}Connection: close\r\n\r\n{body}",body.len()).unwrap();
                }
            });
            Self {
                url,
                stop,
                writes,
                stale,
                fail,
                thread: Some(handle),
            }
        }
    }
    #[test]
    fn real_http_preview_import_publish_and_refuse_changed_revision() {
        let m = Local::start();
        let d = tempfile::tempdir().unwrap();
        let core = Core::new(
            d.path().to_owned(),
            Arc::new(super::super::http::StdHttp),
            Arc::new(|_, _| {}),
        );
        let p = Json::obj()
            .with("site", m.url.as_str())
            .with("token", "synthetic-test-token")
            .with("course", "12")
            .with("assignment", "24")
            .with("user", "37")
            .with("points", 8)
            .with("comment", "Synthetic feedback");
        let call = |k: &str, p: &Json| {
            super::super::api::dispatch(&core, k, &p.to_string()).and_then(|v| json::parse(&v))
        };
        let courses = call("canvas_courses", &p).unwrap();
        assert_eq!(courses.as_arr().len(), 2);
        assert_eq!(courses.idx(1).get("id").as_str(), Some("9007199254740993"));
        let work = call(
            "canvas_import",
            &p.clone()
                .with("confirmed", true)
                .with("group", "Test G")
                .with("free_check", true),
        )
        .unwrap();
        assert!(!work.get("added_ids").as_arr().is_empty());
        assert_eq!(m.writes.load(Ordering::SeqCst), 0);
        let preview = call("canvas_preview", &p).unwrap();
        assert_eq!(preview.get("old").as_f64(), Some(6.));
        assert_eq!(m.writes.load(Ordering::SeqCst), 0);
        let approved = p
            .clone()
            .with("ticket", preview.get("ticket").clone())
            .with("confirmed", true);
        assert!(call("canvas_apply", &p).is_err());
        m.stale.store(true, Ordering::SeqCst);
        assert!(call("canvas_apply", &approved).is_err());
        assert_eq!(m.writes.load(Ordering::SeqCst), 0);
        let next = call("canvas_preview", &p).unwrap();
        let approved = approved.with("ticket", next.get("ticket").clone());
        assert_eq!(
            call("canvas_apply", &approved)
                .unwrap()
                .get("comment_confirmed")
                .as_bool(),
            Some(true)
        );
        assert!(call("canvas_apply", &approved).is_err());
        assert_eq!(m.writes.load(Ordering::SeqCst), 1);
        m.fail.store(true, Ordering::SeqCst);
        let e = call("canvas_courses", &p).unwrap_err();
        assert!(e.contains("403") && !e.contains("synthetic-test-token"));
    }
}

#[cfg(test)]
mod moodle_tests {
    use super::super::http::HttpResponse;
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    struct Service {
        writes: AtomicUsize,
        ambiguous: AtomicBool,
    }
    impl HttpClient for Service {
        fn request(
            &self,
            method: &str,
            url: &str,
            _: &[(String, String)],
            body: Option<&str>,
            _: u64,
        ) -> Result<HttpResponse, String> {
            assert_eq!(method, "POST");
            assert!(url.starts_with("https://moodle.example.test/webservice/rest/server.php?"));
            let b = body.unwrap();
            assert!(b.contains("wstoken=mocks-only"));
            let saved = self.writes.load(Ordering::SeqCst) > 0;
            let reply = if b.contains("wsfunction=mod_assign_get_assignments") {
                r#"{"courses":[{"assignments":[{"id":11,"name":"Task","grade":5}]}]}"#.into()
            } else if b.contains("wsfunction=core_enrol_get_enrolled_users") {
                if self.ambiguous.load(Ordering::SeqCst) {
                    r#"[{"id":27,"fullname":"Synthetic Instructor Test"},{"id":28,"fullname":"Synthetic Instructor Test"}]"#.into()
                } else {
                    r#"[{"id":27,"fullname":"Synthetic Instructor Test"}]"#.into()
                }
            } else if b.contains("wsfunction=gradereport_user_get_grade_items") {
                format!(
                    r#"{{"usergrades":[{{"userid":27,"gradeitems":[{{"itemmodule":"assign","iteminstance":11,"grademax":5,"graderaw":{}}}]}}]}}"#,
                    if saved { 5 } else { 3 }
                )
            } else if b.contains("wsfunction=mod_assign_save_grade") {
                assert!(b.contains("userid=27") && b.contains("assignmentid=11"));
                self.writes.fetch_add(1, Ordering::SeqCst);
                "null".into()
            } else {
                panic!("Unexpected mock service function")
            };
            Ok(HttpResponse {
                status: 200,
                body: reply,
            })
        }
    }
    #[test]
    fn moodle_final_preview_is_bound_to_recipient_payload_and_snapshot() {
        let d = tempfile::tempdir().unwrap();
        let svc = Arc::new(Service {
            writes: AtomicUsize::new(0),
            ambiguous: AtomicBool::new(false),
        });
        let core = Core::new(d.path().to_owned(), svc.clone(), Arc::new(|_, _| {}));
        core.settings.lock().unwrap().set(
            "moodle_ws",
            Json::obj()
                .with("url", "https://moodle.example.test")
                .with("token", "mocks-only")
                .with("userid", 1),
        );
        let call = |name: &str, p: Json| {
            super::super::api::dispatch(&core, name, &p.to_string()).and_then(|v| json::parse(&v))
        };
        call(
            "journal_set",
            Json::obj()
                .with("group", "Test G")
                .with("code", "Task")
                .with("student", "Synthetic Instructor Test")
                .with("grade", 5),
        )
        .unwrap();
        let p = Json::obj()
            .with("course", 1)
            .with("group", "Test G")
            .with("codes", vec!["Task".to_string()])
            .with("map", Json::obj().with("Task", 11))
            .with(
                "only",
                Json::obj().with("Task", vec!["Synthetic Instructor Test".to_string()]),
            );
        let preview = |q: &Json| {
            call(
                "moodle_ws_push",
                q.clone().with("dry", true).with("final_preview", true),
            )
            .unwrap()
        };
        let apply = |q: &Json, t: &Json| {
            call(
                "moodle_ws_push",
                q.clone()
                    .with("dry", false)
                    .with("confirmed", true)
                    .with("ticket", t.get("ticket").clone()),
            )
        };
        assert!(call("moodle_ws_push", p.clone().with("dry", false)).is_err());
        let broad = call("moodle_ws_push", p.clone()).unwrap();
        assert_eq!(broad.get("ticket").as_str(), Some(""));
        let v = preview(&p);
        assert_eq!(
            v.get("plan")
                .idx(0)
                .get("rows")
                .idx(0)
                .get("remote_id")
                .as_f64(),
            Some(27.)
        );
        assert!(apply(&p.clone().with("feedback", true), &v).is_err());
        let v = preview(&p);
        svc.ambiguous.store(true, Ordering::SeqCst);
        assert!(apply(&p, &v).is_err());
        assert!(call(
            "moodle_ws_push",
            p.clone().with("dry", true).with("final_preview", true)
        )
        .is_err());
        let v = call("moodle_ws_push", p.clone().with("dry", true)).unwrap();
        assert_eq!(
            v.get("plan")
                .idx(0)
                .get("rows")
                .idx(0)
                .get("status")
                .as_str(),
            Some("no_user")
        );
        assert_eq!(svc.writes.load(Ordering::SeqCst), 0);
        svc.ambiguous.store(false, Ordering::SeqCst);
        let v = preview(&p);
        let result = apply(&p, &v).unwrap();
        assert_eq!(result.get("checked").as_f64(), Some(1.));
        assert!(apply(&p, &v).is_err());
        assert_eq!(svc.writes.load(Ordering::SeqCst), 1);
    }
}
