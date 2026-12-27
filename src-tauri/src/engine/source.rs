//! Passive source and Jupyter readers. Never start a kernel or interpret an output bundle.
use super::{
    docx::{Extracted, HID_END, HID_START},
    json::{self, Json},
    text,
};

#[path = "source_outline.rs"]
mod outline;

pub fn code_outline(ext: &str, text: &str) -> Option<Json> {
    outline::model(ext, text)
}

/// Files offered for static review rather than opening a system file association.
/// The explicit, isolated Python grading runner uses its own separate opt-in.
pub fn passive_review_source(ext: &str) -> bool {
    matches!(
        ext,
        "py" | "pyw"
            | "c"
            | "cc"
            | "cpp"
            | "cxx"
            | "h"
            | "hpp"
            | "hh"
            | "hxx"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "ipynb"
            | "tex"
            | "bib"
            | "cls"
            | "sty"
    )
}

pub fn supported(ext: &str) -> bool {
    matches!(
        ext,
        "py" | "pyw"
            | "js"
            | "mjs"
            | "cjs"
            | "ts"
            | "c"
            | "cpp"
            | "cc"
            | "cxx"
            | "h"
            | "hpp"
            | "hh"
            | "hxx"
            | "cs"
            | "java"
            | "pas"
            | "sql"
            | "css"
            | "xml"
            | "json"
            | "tex"
            | "bib"
            | "sty"
            | "cls"
            | "ipynb"
            | "html"
            | "htm"
    )
}
pub fn checked_text(b: &[u8]) -> Result<String, String> {
    if b.len() > 4 * 1024 * 1024 {
        return Err("Исходник превышает 4 МиБ".into());
    }
    let raw = text::decode_bytes(b);
    if raw
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t' | '\u{c}'))
    {
        return Err("Вместо текстового исходника обнаружены двоичные данные".into());
    }
    if raw.lines().count() > 80_000 {
        return Err("В исходнике более 80 000 строк".into());
    }
    Ok(raw)
}

fn literal(s: &str) -> String {
    // These private-use characters are internal hidden-text boundaries for Word documents.
    s.replace(HID_START, "\\uE000").replace(HID_END, "\\uE001")
}
fn multiline(v: &Json) -> Result<String, String> {
    match v {
        Json::Str(s) => Ok(s.clone()),
        Json::Arr(a) if a.iter().all(|v| matches!(v, Json::Str(_))) => {
            Ok(a.iter().filter_map(Json::as_str).collect())
        }
        _ => Err("В IPYNB поле текста должно быть строкой или массивом строк".into()),
    }
}
fn simplify_output(s: String) -> String {
    // Drop terminal control codes; preserve Unicode and line indentation.
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' && it.peek() == Some(&'[') {
            it.next();
            while let Some(&next) = it.peek() {
                if ('@'..='~').contains(&next) {
                    it.next();
                    break;
                }
                if !(' '..='?').contains(&next) {
                    break;
                }
                it.next();
            }
        } else if !c.is_control() || matches!(c, '\n' | '\r' | '\t') {
            out.push(c);
        }
    }
    out
}
// Limit total structures before the general JSON parser allocates lists of many tiny values.
fn notebook(b: &[u8]) -> Result<Json, String> {
    if b.len() > 12 * 1024 * 1024 {
        return Err("IPYNB превышает 12 МиБ".into());
    }
    let s = std::str::from_utf8(b)
        .map_err(|_| "IPYNB должен быть в UTF-8")?
        .trim_start_matches('\u{feff}');
    let (mut quote, mut esc, mut nodes, mut depth) = (false, false, 0usize, 0usize);
    let mut keys_per_level = [0usize; 65];
    for c in s.bytes() {
        if quote {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                quote = false;
            }
        } else {
            match c {
                b'"' => quote = true,
                b'[' | b'{' => {
                    nodes += 1;
                    depth += 1;
                    if depth < keys_per_level.len() {
                        keys_per_level[depth] = 0;
                    }
                }
                b']' | b'}' => depth = depth.saturating_sub(1),
                b',' => nodes += 1,
                b':' => {
                    keys_per_level[depth] += 1;
                    if keys_per_level[depth] > 512 {
                        return Err("В объекте IPYNB слишком много полей".into());
                    }
                }
                _ => (),
            }
        }
        if nodes > 110_000 || depth > 64 {
            return Err("Структура IPYNB слишком велика или глубока".into());
        }
    }
    let j = json::parse(s).map_err(|e| format!("Не удалось прочитать JSON ноутбука: {}", e))?;
    if j.get("nbformat").as_f64() != Some(4.0) {
        return Err("Поддерживаются ноутбуки Jupyter nbformat 4".into());
    }
    let cells = match j.get("cells") {
        Json::Arr(v) if v.len() <= 2048 => v,
        _ => return Err("В IPYNB нужен список не более 2048 ячеек".into()),
    };
    // Metadata is only an author-supplied label. It cannot select or launch a kernel.
    let metadata = j.get("metadata");
    let language = [
        metadata.get("language_info").get("name"),
        metadata.get("kernelspec").get("language"),
    ]
    .iter()
    .filter_map(|v| v.as_str())
    .find(|s| {
        !s.is_empty()
            && s.len() <= 40
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" .+#_-".contains(&c))
    })
    .unwrap_or("");
    let mut list = Vec::new();
    let mut total = 0usize;
    let mut omitted = 0usize;
    for (i, c) in cells.iter().enumerate() {
        let kind = c.get("cell_type").as_str().unwrap_or("");
        if !matches!(kind, "code" | "raw" | "markdown") {
            return Err(format!("Неизвестный тип ячейки {}", i + 1));
        }
        let src = multiline(c.get("source"))?;
        let mut results = Vec::new();
        let mut output_kinds = Vec::new();
        total += src.len();
        if kind == "code" {
            let outputs = match c.get("outputs") {
                Json::Arr(v) if v.len() <= 1024 => v.as_slice(),
                Json::Null => &[],
                _ => return Err("В ячейке должно быть не более 1024 результатов".into()),
            };
            for o in outputs {
                let output_type = o.get("output_type").as_str().unwrap_or("");
                let category = if output_type == "stream" {
                    match o.get("name").as_str() {
                        Some("stdout") => "stdout",
                        Some("stderr") => "stderr",
                        _ => "stream",
                    }
                } else {
                    output_type
                };
                let t = match output_type {
                    "stream" => Some(multiline(o.get("text"))?),
                    "display_data" | "execute_result" => {
                        let data = o.get("data");
                        if data.as_obj().iter().any(|(k, _)| k != "text/plain") {
                            omitted += 1;
                        }
                        if matches!(data.get("text/plain"), Json::Null) {
                            None
                        } else {
                            Some(multiline(data.get("text/plain"))?)
                        }
                    }
                    "error" => {
                        let mut error = format!(
                            "{}: {}",
                            o.get("ename").str_or("Error"),
                            o.get("evalue").str_or("")
                        );
                        for line in o.get("traceback").as_arr().iter().filter_map(Json::as_str) {
                            if error.len() + line.len() + 1 > 4 * 1024 * 1024 {
                                return Err("Текст ячеек и вывода IPYNB превышает 4 МиБ".into());
                            }
                            error.push('\n');
                            error.push_str(line);
                        }
                        Some(error)
                    }
                    _ => {
                        omitted += 1;
                        None
                    }
                };
                if let Some(t) = t {
                    let t = simplify_output(t);
                    total += t.len();
                    if !t.is_empty() {
                        results.push(t);
                        output_kinds.push(category.to_string());
                    }
                }
            }
        }
        if total > 4 * 1024 * 1024 {
            return Err("Текст ячеек и вывода IPYNB превышает 4 МиБ".into());
        }
        let mut view = Json::obj()
            .with("type", kind)
            .with("source", src)
            .with("outputs", results)
            .with("output_kinds", output_kinds);
        if kind == "code" {
            if let Some(n) = c
                .get("execution_count")
                .as_f64()
                .filter(|n| n.fract() == 0.0 && (0.0..=2_147_483_647.0).contains(n))
            {
                view.set("execution_count", n);
            }
        }
        list.push(view);
    }
    Ok(Json::obj()
        .with("kind", "notebook")
        .with("language", language)
        .with("cells", list)
        .with("omitted", omitted))
}
pub fn model(b: &[u8]) -> Result<Json, String> {
    notebook(b)
}
pub fn extract(ext: &str, b: &[u8]) -> Result<Extracted, String> {
    if ext != "ipynb" {
        return Ok(Extracted {
            marked: literal(&checked_text(b)?),
            ..Default::default()
        });
    }
    let v = notebook(b)?;
    let mut marked = String::from("Ноутбук Jupyter. Ячейки в порядке файла; код не запускался.\n");
    for (i, c) in v.get("cells").as_arr().iter().enumerate() {
        marked.push_str(&format!(
            "\nЯчейка {} [{}]:\n{}\n",
            i + 1,
            c.get("type").str_or(""),
            literal(c.get("source").as_str().unwrap_or(""))
        ));
        for (n, o) in c.get("outputs").as_arr().iter().enumerate() {
            let category = c
                .get("output_kinds")
                .as_arr()
                .get(n)
                .and_then(|v| v.as_str())
                .unwrap_or("output");
            marked.push_str(&format!(
                "Сохранённый текстовый вывод [{}] (не подтверждает запуск):\n",
                category
            ));
            marked.push_str(&literal(o.as_str().unwrap_or("")));
            marked.push('\n');
        }
    }
    if v.get("omitted").as_f64().unwrap_or(0.0) > 0.0 {
        marked.push_str("\nНетекстовое или активное представление пропущено.\n");
    }
    Ok(Extracted {
        marked,
        ..Default::default()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notebook_keeps_output_provenance_without_rich_data() {
        let bytes = include_bytes!("../../../tools/fixtures/source-coursework/report.ipynb");
        let view = model(bytes).unwrap();
        let code = &view.get("cells").as_arr()[1];
        assert_eq!(
            code.get("output_kinds").str_list(),
            [
                "stdout",
                "stderr",
                "execute_result",
                "display_data",
                "error"
            ]
        );
        assert_eq!(code.get("execution_count").as_f64(), Some(7.0));
        assert_eq!(view.get("language").as_str(), Some("python"));
        let s = extract("ipynb", bytes).unwrap().marked;
        for tag in [
            "[stdout]",
            "[stderr]",
            "[execute_result]",
            "[display_data]",
            "[error]",
            "ValueError: NB_ERROR",
            "NB_TRACE",
        ] {
            assert!(s.contains(tag), "{tag}");
        }
        assert!(!s.contains("PRIVATE_") && !s.contains('\u{1b}'));
    }
    #[test]
    fn notebook_structure_and_media() {
        let b=br#"{"nbformat":4,"cells":[{"cell_type":"markdown","source":"Intro"},{"cell_type":"code","source":["if ok:\n", "    print(ok)"],"outputs":[{"output_type":"display_data","data":{"text/plain":["actual"],"text/html":"IGNORED"}}]}]}"#;
        let e = extract("ipynb", b).unwrap();
        assert!(
            e.marked.contains("if ok:\n    print(ok)")
                && e.marked.contains("actual")
                && !e.marked.contains("IGNORED")
        );
        for bad in [
            br#"{"nbformat":3,"cells":[]}"#.as_slice(),
            b"{}",
            br#"{"nbformat":4,"cells":[{"cell_type":"code","source":[42]}]}"#,
        ] {
            assert!(model(bad).is_err());
        }
        assert!(model(&vec![b'['; 90]).is_err());
        assert!(checked_text(b"bad\0bytes").is_err());
    }
}
