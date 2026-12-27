//! A bounded, lexical navigation aid, not a compiler or a correctness check.
//! Never resolve includes/imports, run a preprocessor, load a library or execute a cell.
use super::Json;

fn language(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "py" | "pyw" => "Python",
        "js" | "mjs" | "cjs" => "JavaScript",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "C++",
        "h" => "C/C++",
        "tex" | "sty" | "cls" => "LaTeX",
        "bib" => "BibTeX",
        _ => return None,
    })
}

fn blank(bytes: &mut [u8]) {
    for b in bytes {
        if *b != b'\n' {
            *b = b' ';
        }
    }
}

// Keep line positions, including newlines inside multiline comments and strings.
// Input length is bounded upstream by checked_text.
fn code_only(text: &str, lang: &str) -> String {
    let source = text.as_bytes();
    let mut out = source.to_vec();
    let mut i = 0;
    while i < source.len() {
        let start = i;
        let tail = &source[i..];
        let c = source[i];
        if (lang == "Python" && c == b'#') || (lang != "Python" && tail.starts_with(b"//")) {
            i += tail.iter().position(|&b| b == b'\n').unwrap_or(tail.len());
        } else if lang != "Python" && tail.starts_with(b"/*") {
            i = tail[2..]
                .windows(2)
                .position(|s| s == b"*/")
                .map_or(source.len(), |j| i + j + 4);
        } else if lang.starts_with('C') && tail.starts_with(b"R\"") {
            // The C++ raw-string delimiter is at most 16 characters, excluding whitespace, parens and backslash.
            let prefix = &tail[2..tail.len().min(19)];
            if let Some(n) = prefix.iter().position(|&b| b == b'(').filter(|&n| {
                prefix[..n]
                    .iter()
                    .all(|b| b.is_ascii_graphic() && !b"()\\".contains(b))
            }) {
                let end = [b")".as_slice(), &prefix[..n], b"\""].concat();
                let content = i + 3 + n;
                i = source[content..]
                    .windows(end.len())
                    .position(|v| v == end)
                    .map_or(source.len(), |j| content + j + end.len());
            } else {
                i += 1;
                continue;
            }
        } else if matches!(c, b'\'' | b'"') || (lang == "JavaScript" && c == b'`') {
            let triple = lang == "Python" && tail.starts_with(&[c, c, c]);
            let len = if triple { 3 } else { 1 };
            i += len;
            while i < source.len() {
                if source[i] == b'\\' {
                    i = (i + 2).min(source.len());
                    continue;
                }
                if source[i] == b'\n' && !triple && c != b'`' {
                    break;
                }
                if source[i..].starts_with(&[c, c, c][..len]) {
                    i += len;
                    break;
                }
                i += 1;
            }
        } else {
            i += 1;
            continue;
        }
        blank(&mut out[start..i]);
    }
    // Only whole UTF-8 bytes within a masked span were replaced.
    String::from_utf8(out).unwrap_or_default()
}
fn id(s: &str) -> Option<&str> {
    let s = s.trim_start();
    if !s.starts_with(|c: char| c == '_' || c == '$' || c.is_alphabetic()) {
        return None;
    }
    let n = s
        .find(|c: char| c != '_' && c != '$' && !c.is_alphanumeric())
        .unwrap_or(s.len());
    (n <= 192).then(|| &s[..n])
}
fn word<'a>(s: &'a str, token: &str) -> Option<&'a str> {
    let r = s.strip_prefix(token)?;
    (!r.starts_with(|c: char| c == '_' || c == '$' || c.is_alphanumeric())).then(|| r.trim_start())
}
fn declaration<'a>(line: &'a str, lang: &str, next_brace: bool) -> Option<(&'static str, &'a str)> {
    let mut s = line.trim();
    if s.is_empty() {
        return None;
    }
    if lang == "Python" {
        s = word(s, "async").unwrap_or(s);
        for (kw, kind) in [("def", "function"), ("class", "class")] {
            if let Some(rest) = word(s, kw) {
                let name = id(rest)?;
                let after = rest[name.len()..].trim_start();
                return after.starts_with(['(', ':', '[']).then_some((kind, name));
            }
        }
        return None;
    }
    if lang == "JavaScript" {
        for token in ["export", "default", "async"] {
            s = word(s, token).unwrap_or(s);
        }
        if let Some(rest) = word(s, "function") {
            return Some(("function", id(rest.trim_start_matches('*'))?));
        }
        if let Some(rest) = word(s, "class") {
            return Some(("class", id(rest)?));
        }
        for token in ["const", "let", "var"] {
            if let Some(rest) = word(s, token) {
                let name = id(rest)?;
                let rhs = rest[name.len()..]
                    .trim_start()
                    .strip_prefix('=')?
                    .trim_start();
                let rhs = word(rhs, "async").unwrap_or(rhs);
                if word(rhs, "function").is_some()
                    || rhs.split_once("=>").is_some_and(|(params, _)| {
                        let p = params.trim();
                        (p.starts_with('(') && p.ends_with(')')) || id(p) == Some(p)
                    })
                {
                    return Some(("function", name));
                }
                return None;
            }
        }
        return None;
    }
    for (kw, kind) in [
        ("class", "class"),
        ("struct", "struct"),
        ("namespace", "namespace"),
        ("enum", "enum"),
    ] {
        if let Some(rest) = word(s, kw) {
            let rest = if kw == "enum" {
                word(rest, "class").unwrap_or(rest)
            } else {
                rest
            };
            return Some((kind, id(rest)?));
        }
    }
    // Only likely C++ definition headers, not calls, pointer assignments or control statements.
    let (left, right) = s.split_once('(')?;
    let left = left.trim_end();
    let first = left.split_whitespace().next()?;
    if [
        "if",
        "for",
        "switch",
        "while",
        "catch",
        "return",
        "else",
        "do",
        "new",
        "delete",
        "throw",
        "static_assert",
    ]
    .contains(&first)
        || left.contains(['=', ';', '{', '}', '.', '#'])
        || left.contains("->")
        || !right.contains(')')
    {
        return None;
    }
    let name = left
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    if id(name) != Some(name)
        || left == name
        || right
            .split_once(')')
            .is_none_or(|(_, t)| !t.contains('{') && (!next_brace || t.contains(';')))
    {
        return None;
    }
    Some(("function", name))
}

// Index literal LaTeX/BibTeX declarations only. Do not follow input/include,
// expand commands, invoke TeX, load a class/package, or read a bibliography URL.
fn tex_decl<'a>(
    line: &'a str,
    lang: &str,
    literal: &mut Option<&'static str>,
) -> Option<(&'static str, &'a str)> {
    let s = line.trim();
    if let Some(end) = *literal {
        if s.starts_with(end) {
            *literal = None;
        }
        return None;
    }
    if lang == "BibTeX" {
        let after = s.strip_prefix('@')?;
        let k = after.find(['{', '('])?;
        let ty = after[..k].trim();
        if !ty.bytes().all(|c| c.is_ascii_alphabetic())
            || ty.is_empty()
            || ["comment", "preamble", "string"]
                .iter()
                .any(|t| ty.eq_ignore_ascii_case(t))
        {
            return None;
        }
        let key = after[k + 1..].split_once(',')?.0.trim();
        return (!key.is_empty() && key.len() <= 192 && !key.contains(char::is_whitespace))
            .then_some(("entry", key));
    }
    for (open, close) in [
        (r"\begin{verbatim}", r"\end{verbatim}"),
        (r"\begin{verbatim*}", r"\end{verbatim*}"),
        (r"\begin{lstlisting}", r"\end{lstlisting}"),
        (r"\begin{minted}", r"\end{minted}"),
    ] {
        if s.starts_with(open) {
            *literal = Some(close);
            return None;
        }
    }
    let tail = s.strip_prefix('\\')?;
    for (cmd, kind) in [
        ("part", "section"),
        ("chapter", "section"),
        ("section", "section"),
        ("subsection", "section"),
        ("subsubsection", "section"),
        ("label", "label"),
        ("newcommand", "macro"),
        ("renewcommand", "macro"),
        ("ProvidesPackage", "package"),
        ("ProvidesClass", "class"),
    ] {
        let Some(rest) = word(tail, cmd) else {
            continue;
        };
        let rest = rest.trim_start_matches('*').trim_start();
        let rest = if let Some(t) = rest.strip_prefix('[') {
            t.split_once(']')?.1.trim_start()
        } else {
            rest
        };
        let rest = rest.strip_prefix('{')?;
        let mut level = 0usize;
        let mut escape = false;
        for (i, c) in rest.char_indices() {
            if i > 240 {
                return None;
            }
            if escape {
                escape = false;
                continue;
            }
            match c {
                '\\' => escape = true,
                '%' => return None,
                '{' => level += 1,
                '}' if level == 0 => {
                    let label = rest[..i].trim();
                    return (!label.is_empty()).then_some((kind, label));
                }
                '}' => level -= 1,
                _ => {}
            }
        }
        break;
    }
    None
}

pub(super) fn model(ext: &str, text: &str) -> Option<Json> {
    let lang = language(ext)?;
    let tex = matches!(lang, "LaTeX" | "BibTeX");
    let mut literal = None;
    let stripped = if tex {
        std::borrow::Cow::Borrowed(text)
    } else {
        std::borrow::Cow::Owned(code_only(text, lang))
    };
    let mut items = Vec::new();
    let mut count = 0;
    let mut lines = stripped.lines().enumerate().peekable();
    while let Some((i, line)) = lines.next() {
        let d = if tex {
            tex_decl(line, lang, &mut literal)
        } else {
            declaration(
                line,
                lang,
                lines
                    .peek()
                    .is_some_and(|(_, next)| next.trim_start().starts_with('{')),
            )
        };
        if let Some((kind, name)) = d {
            count += 1;
            if items.len() < 200 {
                items.push(
                    Json::obj()
                        .with("line", i + 1)
                        .with("kind", kind)
                        .with("name", name),
                );
            }
        }
    }
    Some(
        Json::obj()
            .with("language", lang)
            .with("declarations", items)
            .with("total", count as usize),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tex_and_bib_navigation_is_literal_and_never_resolves_paths() {
        let src = include_str!("../../../tools/fixtures/source-coursework/report.tex");
        let model_tex = model("tex", src).unwrap();
        let rows = model_tex.get("declarations").as_arr();
        assert_eq!(
            rows.iter()
                .map(|r| r.get("name").as_str().unwrap())
                .collect::<Vec<_>>(),
            ["Методы", "sec:methods"]
        );
        assert_eq!(rows[0].get("line").as_f64(), Some(3.0));
        assert_eq!(
            model(
                "bib",
                include_str!("../../../tools/fixtures/source-coursework/references.bib")
            )
            .unwrap()
            .get("declarations")
            .as_arr()[0]
                .get("name")
                .as_str(),
            Some("coursework-example")
        );
    }
    #[test]
    fn outline_skips_literals_and_comments_and_bounds_results() {
        let py="'''\ndef fake():\n'''\n# class Nope:\nclass Отчёт:\n    async def read(self):\n        return 3";
        let cpp="/*\nvoid fake() {\n*/\nconst char *s = R\"X(\nvoid raw() {\n)X\";\nstruct Good {};\nint main() { return 0; }";
        let js="const s=`\nfunction fake(){}\n`;\nexport async function* read() {}\nconst add=(a,b)=>a+b;\nif (ready) {}";
        for (ext, src, names) in [
            ("py", py, ["Отчёт", "read"]),
            ("cpp", cpp, ["Good", "main"]),
            ("mjs", js, ["read", "add"]),
        ] {
            let j = model(ext, src).unwrap();
            let rows = j.get("declarations").as_arr();
            assert_eq!(
                rows.iter()
                    .map(|r| r.get("name").str_or(""))
                    .collect::<Vec<_>>(),
                names
            );
        }
        let j = model("py", &"def a(): pass\n".repeat(220)).unwrap();
        assert_eq!(j.get("total").as_f64(), Some(220.));
        assert_eq!(j.get("declarations").as_arr().len(), 200);
    }
}
