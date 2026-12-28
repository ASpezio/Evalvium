//! Снимок состояния без имён, текста ошибок, идентификаторов и путей.
//! Проверка сети только по отдельному подтверждению, без генерации.
#[cfg(windows)]
use super::hardware_probe::read_command;
use super::{
    core::Core,
    hardware_probe::{self, Hardware},
    json::Json,
};
#[cfg(windows)]
use std::process::Command;

#[cfg(any(windows, test))]
fn version(text: &str) -> Option<String> {
    let v = text.trim();
    (!v.is_empty()
        && v.len() <= 40
        && v.as_bytes()[0].is_ascii_digit()
        && v.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        && v.contains('.'))
    .then(|| v.to_owned())
}
#[cfg(windows)]
fn software(id: &str, present: bool, ver: Option<String>, role: &str) -> Json {
    Json::obj()
        .with("name", id)
        .with("status", if present { "detected" } else { "not_detected" })
        .with("version", ver)
        .with(
            "reference",
            if cfg!(feature = "journal-only") && present {
                "not_integrated"
            } else {
                role
            },
        )
}
#[cfg(windows)]
fn office() -> Json {
    let cmd = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    // Только установленные программы в Program Files, без запуска Office, COM, поиска документов или чтения реестра пользователя.
    let script = r#"@('WINWORD','EXCEL','POWERPNT','soffice')|ForEach-Object{
      $program=$_
      $candidates=@()
      foreach($root in @($env:ProgramFiles,${env:ProgramFiles(x86)})){
        if(!$root){continue}
        if($program -eq 'soffice'){ $candidates+=(Join-Path $root 'LibreOffice/program/soffice.exe') }
        else {foreach($v in @('Office16','Office15','Office14')){
          $candidates+=(Join-Path $root ('Microsoft Office/'+$v+'/'+$program+'.EXE'))
          $candidates+=(Join-Path $root ('Microsoft Office/root/'+$v+'/'+$program+'.EXE'))
        }}
      }
      $item=$candidates|ForEach-Object {Get-Item -LiteralPath $_ -ErrorAction SilentlyContinue}|Where-Object {!$_.PSIsContainer}|Select-Object -First 1
      if($item){[Console]::WriteLine($program+':'+$item.VersionInfo.FileVersion)}
    }"#;
    let raw = cmd.and_then(|p| {
        read_command(
            Command::new(p).args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ]),
            8,
        )
    });
    let rows = [
        ("WINWORD", "word", "office_pdf"),
        ("EXCEL", "excel", "office_pdf"),
        ("POWERPNT", "powerpoint", "slide_export"),
        ("soffice", "libreoffice", "not_integrated"),
    ];
    Json::Arr(
        rows.into_iter()
            .map(|(key, id, role)| {
                let v = raw.as_ref().and_then(|s| {
                    s.lines().find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        (k == key).then_some(v)
                    })
                });
                software(
                    id,
                    v.is_some(),
                    v.and_then(version),
                    if v.is_some() { role } else { "unavailable" },
                )
            })
            .collect(),
    )
}
#[cfg(not(windows))]
fn office() -> Json {
    Json::arr()
}

#[cfg(not(feature = "journal-only"))]
fn kind(s: &str) -> &'static str {
    match s {
        "ollama" => "ollama",
        "llamacpp" => "llamacpp",
        "lmstudio" => "lmstudio",
        "basalt" => "basalt",
        "anthropic" => "anthropic",
        _ => "compatible",
    }
}
#[cfg(not(feature = "journal-only"))]
fn model_probe(http: &dyn super::http::HttpClient, p: &super::llm::Provider) -> &'static str {
    if p.validate_endpoint().is_err()
        || super::llm::check_credential_transport(&p.base_url).is_err()
    {
        return "address_rejected";
    }
    let suffix = match p.kind.as_str() {
        "ollama" => "/api/tags",
        "anthropic" => "/v1/models?limit=100",
        _ => "/models",
    };
    // GET metadata only; bounded and no redirect to a different host.
    let Ok(r) = http.get_raw(&format!("{}{suffix}", p.base_url), &p.headers(), 1 << 20, 8) else {
        return "unreachable";
    };
    if r.status == 401 || r.status == 403 {
        return "authorization_failed";
    }
    if r.status != 200 {
        return "http_error";
    }
    if r.body.len() > 1 << 20 {
        return "bad_response";
    }
    let Ok(body) = std::str::from_utf8(&r.body) else {
        return "bad_response";
    };
    let Ok(v) = super::json::parse(body) else {
        return "bad_response";
    };
    let (Json::Arr(a), names) = (
        v.get(if p.kind == "ollama" { "models" } else { "data" }),
        if p.kind == "ollama" {
            ["name", "model"]
        } else {
            ["id", "id"]
        },
    ) else {
        return "bad_response";
    };
    if p.model.is_empty() {
        "reachable"
    } else if a.iter().any(|m| {
        names
            .iter()
            .any(|name| m.get(name).as_str() == Some(p.model.as_str()))
    }) {
        "model_listed"
    } else {
        "model_not_listed"
    }
}
fn model(core: &Core, probe: bool) -> Json {
    #[cfg(not(feature = "journal-only"))]
    if core.checking_enabled() {
        if super::vault::is_locked_in(&core.data_dir) {
            return Json::obj().with("status", "locked");
        }
        if let Some(p) = super::grader::active_provider(core) {
            let code = if probe {
                model_probe(core.http.as_ref(), &p)
            } else {
                "not_tested"
            };
            return Json::obj()
                .with("status", code)
                .with("provider_type", kind(&p.kind))
                .with("model_configured", !p.model.is_empty());
        }
        return Json::obj().with("status", "not_configured");
    }
    let _ = (core, probe);
    Json::obj().with("status", "not_applicable")
}
fn gradebook(core: &Core) -> Json {
    #[cfg(not(feature = "checking-only"))]
    if core.app_mode() != super::app_mode::Mode::Checking {
        if super::vault::is_locked_in(&core.data_dir) {
            return Json::obj().with("status", "locked");
        }
        // Существующий контракт состояния базы; не выгружаем прочитанные записи,
        // путь, ошибки, историю или содержимое снимка.
        if let Ok(v) = super::journal_versions::handle(core, "version_history_health", &Json::obj())
        {
            let cat = |key: &str, allowed: &[&str]| {
                let s = v.get(key).str_or("unknown");
                if allowed.contains(&s.as_str()) {
                    s
                } else {
                    "unknown".into()
                }
            };
            return Json::obj()
                .with("status", "checked")
                .with("storage", cat("storage", &["json", "sqlite"]))
                .with(
                    "journal",
                    cat("journal", &["readable", "read_failed", "unsaved"]),
                )
                .with(
                    "latest_snapshot",
                    cat("latest_snapshot", &["verified", "unreadable", "none"]),
                );
        }
        return Json::obj().with("status", "check_failed");
    }
    let _ = core;
    Json::obj().with("status", "not_applicable")
}
fn parser_status() -> &'static str {
    #[cfg(test)]
    {
        "not_tested"
    }
    #[cfg(not(test))]
    {
        if !cfg!(any(windows, unix)) {
            return "unsupported";
        }
        // Малый RTF собственного изготовления проходит настоящую границу процесса.
        let token = "Evalvium synthetic parser health";
        let bytes = format!("{{\\rtf1 {token}}}");
        match super::parser_worker::extract("synthetic.rtf", bytes.as_bytes()) {
            Ok(v) if v.visible().contains(token) => "synthetic_passed",
            _ => "isolation_or_read_failed",
        }
    }
}
pub(super) fn collect(core: &Core, probe: bool) -> Json {
    // Выбор модели относится к моменту явного запроса, до долгих замеров ОС.
    let connection = model(core, probe);
    let mut h = Hardware::default();
    hardware_probe::probe(&mut h);
    let mut apps = office();
    if !core.checking_enabled() {
        if let Json::Arr(a) = &mut apps {
            for app in a {
                if app.get("status").as_str() == Some("detected") {
                    app.set("reference", "not_integrated");
                }
            }
        }
    }
    let st = core.settings();
    let u = st.get("updates");
    let policy = super::enterprise::status()
        .get("allow_updates")
        .bool_or(false);
    let mode = match u.get("mode").as_str() {
        Some("start") => "start",
        Some("weekly") => "weekly",
        _ => "manual",
    };
    Json::obj()
        .with("hardware", hardware_probe::diagnostic(&h))
        .with("office", apps)
        .with("model", connection)
        .with("journal", gradebook(core))
        .with(
            "parser",
            Json::obj()
                .with("status", parser_status())
                .with("pdf_native", super::parser_worker::pdf_status()),
        )
        .with(
            "updater",
            Json::obj()
                .with("allowed", policy)
                .with(
                    "automatic_install",
                    super::updater::automatic_updates_available(),
                )
                .with("mode", mode)
                .with("checked_before", u.get("last_check").f64_or(0.0) > 0.0)
                .with("this_session", super::diagnostics::update_state()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_software_version() {
        assert_eq!(version("26.8.3.1").as_deref(), Some("26.8.3.1"));
        for s in [
            "",
            "C:\\Users\\Test",
            "VERSION",
            "1.2\nsecret",
            "1.2@example.invalid",
            "1.2evil",
        ] {
            assert!(version(s).is_none());
        }
    }
    #[test]
    fn hardware_has_no_adapter_names() {
        let h = Hardware {
            ram: 16384,
            avail: Some(65535),
            cards: vec![("DEVICE-ID-PRIVATE".into(), 8192, Some(4096))],
            ..Default::default()
        };
        let v = hardware_probe::diagnostic(&h);
        assert!(!v.to_string().contains("DEVICE-ID"));
        assert_eq!(v.get("ram_available_mib").i64_or(0), 16384);
        assert_eq!(
            v.get("gpu_memory").as_arr()[0].get("total_mib").i64_or(0),
            8192
        );
    }
    #[cfg(not(feature = "journal-only"))]
    #[test]
    fn provider_probe_bounded_only_confirmed_metadata_and_no_leaks() {
        use super::super::{
            http::{HttpClient, HttpResponse, RawResponse},
            llm::Provider,
        };
        struct Fake {
            status: u16,
            body: &'static str,
        }
        impl HttpClient for Fake {
            fn get_raw(
                &self,
                url: &str,
                headers: &[(String, String)],
                max: usize,
                time: u64,
            ) -> Result<RawResponse, String> {
                assert_eq!(url, "https://api.example.invalid/v1/models");
                assert_eq!(max, 1 << 20);
                assert_eq!(time, 8);
                assert!(headers
                    .iter()
                    .any(|(k, v)| k == "Authorization" && v == "Bearer SECRET-SYNTHETIC"));
                Ok(RawResponse {
                    status: self.status,
                    body: self.body.as_bytes().to_vec(),
                    headers: vec![],
                })
            }
            fn request(
                &self,
                _: &str,
                _: &str,
                _: &[(String, String)],
                _: Option<&str>,
                _: u64,
            ) -> Result<HttpResponse, String> {
                panic!("never generate")
            }
        }
        let p = Provider::from_json(
            &Json::obj()
                .with("base_url", "https://api.example.invalid/v1")
                .with("api_key", "SECRET-SYNTHETIC")
                .with("model", "private-model"),
        );
        assert_eq!(
            model_probe(
                &Fake {
                    status: 200,
                    body: r#"{"data":[{"id":"private-model"}]}"#
                },
                &p
            ),
            "model_listed"
        );
        assert_eq!(
            model_probe(
                &Fake {
                    status: 401,
                    body: "SECRET-SYNTHETIC"
                },
                &p
            ),
            "authorization_failed"
        );
        assert_eq!(
            model_probe(
                &Fake {
                    status: 302,
                    body: "https://other.invalid"
                },
                &p
            ),
            "http_error"
        );
        assert_eq!(
            model_probe(
                &Fake {
                    status: 200,
                    body: "SECRET-SYNTHETIC"
                },
                &p
            ),
            "bad_response"
        );
    }
}
