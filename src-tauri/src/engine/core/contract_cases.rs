//! Engine-level work, grading and image contracts. Real document-worker launch is tested by the native host smoke.
use crate::engine::{self, core::Core, json::Json};
use std::sync::Arc;

fn fixture_bmp(color: u8) -> Vec<u8> {
    // Настоящий BMP 64×64, по три байта на пиксель без выравнивающего хвоста.
    let mut bytes = vec![0; 54];
    bytes[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, 54 + 64 * 64 * 3u32),
        (10, 54),
        (14, 40),
        (18, 64),
        (22, 64),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[26] = 1;
    bytes[28] = 24;
    bytes.resize(54 + 64 * 64 * 3, color);
    bytes
}

#[test]
fn embedded_image_preview_respects_vault_format_and_original() {
    use engine::{api, http::StdHttp, json, vault, zip::ZipWriter};
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().to_path_buf();
    let core = Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    // Exercise a real sealed profile without an interactive desktop keyring.
    vault::enable_with_password(&dir, "fixture-only-session-passphrase").unwrap();
    let original = fixture_bmp(42);
    let mut archive = ZipWriter::new();
    archive.add_str(
        "word/document.xml",
        "<w:document><w:body><w:p><w:r><w:t>Задание</w:t></w:r></w:p></w:body></w:document>",
    );
    archive.add("word/media/image10.bmp", &fixture_bmp(193));
    // Расширение в документе ошибочное, формат определяется по байтам.
    archive.add("word/media/image2.png", &original);
    let path = dir.join("Лесовиков — рисунки.docx");
    fs::write(&path, archive.finish()).unwrap();
    core.add_works(&[path.to_string_lossy().into_owned()], None, "");
    let (id, page) = {
        let ws = core.ws.lock().unwrap();
        let work = &ws.works[0];
        assert_eq!(work.pages.len(), 2);
        (work.id.clone(), work.pages[0].clone())
    };
    let request = |index: i32, preview: bool| {
        let args = Json::obj()
            .with("id", &id)
            .with("page", index)
            .with("preview", preview);
        api::dispatch(&core, "work_image", &args.to_string()).and_then(|s| json::parse(&s))
    };
    let decode = |r: &Json| {
        api::b64_decode(
            r.get("src")
                .as_str()
                .unwrap()
                .strip_prefix("data:image/bmp;base64,")
                .unwrap(),
        )
    };
    assert!(vault::is_sealed(&fs::read(&page.file).unwrap()));
    assert_eq!(decode(&request(0, true).unwrap()), original);
    assert_eq!(decode(&request(1, true).unwrap()), fixture_bmp(193));
    assert!(request(-1, true).is_err() && request(2, false).is_err());
    fs::remove_file(&page.file).unwrap();
    assert_eq!(decode(&request(0, true).unwrap()), original);
    vault::write(core.transcript_cache(page.hash), "Рисунок первый").unwrap();
    let small = fixture_bmp(87);
    core.set_page_image(&mut core.ws.lock().unwrap().works[0], 0, Some(&small));
    let preview = request(0, true).unwrap();
    assert_eq!(decode(&preview), small);
    assert!(preview.get("transcript").is_null());
    let full = request(0, false).unwrap();
    assert_eq!(decode(&full), original);
    assert_eq!(full.get("transcript").as_str(), Some("Рисунок первый"));
    assert_eq!(full.get("path").as_str(), Some(page.file.as_str()));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn photos_and_pdf_scans_use_the_same_data_urls() {
    use engine::{api, docview, http::StdHttp};
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().to_path_buf();
    let core = Core::new(dir.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    let path = dir.join("Страница 1.jpg");
    let photo = api::b64_decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=");
    fs::write(&path, &photo).unwrap();
    core.add_works(&[path.to_string_lossy().into_owned()], None, "");
    let id = core.ws.lock().unwrap().works[0].id.clone();
    let expected = format!("data:image/png;base64,{}", api::b64(&photo));
    assert_eq!(
        core.work_image(&id, 0, true).unwrap().get("src").str_or(""),
        expected
    );
    assert_eq!(
        docview::model("Страница.jpg", &photo)
            .unwrap()
            .get("src")
            .str_or(""),
        expected
    );
    assert!(docview::model("повреждено.jpg", b"no image").is_err());
    assert!(core.work_image("missing", 0, false).is_err());
    let pdf = dir.join("Скан.pdf");
    fs::write(&pdf, b"%PDF-1.4").unwrap();
    core.add_works(&[pdf.to_string_lossy().into_owned()], None, "");
    let scan_id = {
        let mut ws = core.ws.lock().unwrap();
        let scan = ws
            .works
            .iter_mut()
            .find(|w| w.path == pdf.to_string_lossy())
            .unwrap();
        // Preview test only; never mark synthetic bytes as parsed PDF evidence.
        let image = dir.join("native-display-fixture.png");
        fs::write(&image, &photo).unwrap();
        scan.pages.push(crate::engine::core::Page {
            src: scan.path.clone(),
            file: image.to_string_lossy().to_string(),
            original: None,
            hash: crate::engine::core::fnv(&photo),
            ready: true,
        });
        scan.id.clone()
    };
    let page = core.work_image(&scan_id, 0, false).unwrap();
    assert_eq!(page.get("src").str_or(""), expected);
    assert_ne!(page.get("path").str_or(""), pdf.to_string_lossy());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn remove_one_scoped_set_and_restore_checks() {
    use engine::{api, http::StdHttp};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let core = Core::new(root.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    for (file, scope) in [
        ("ПР2.txt", "А"),
        ("ПР2 Ответы.txt", "А"),
        ("ПР2 Пример.txt", "А"),
        ("ПР2 Доп.txt", "Б"),
    ] {
        let path = root.join(file);
        std::fs::write(&path, format!("Вариант 1\nЗадание по теме {file}")).unwrap();
        core.add_tasks(&[path.to_string_lossy().to_string()], None, scope);
    }
    let work = root.join("Лесовиков.txt");
    std::fs::write(&work, "Ответ").unwrap();
    core.add_works(&[work.to_string_lossy().to_string()], None, "А");
    let maps = [
        "learning_links",
        "set_subjects",
        "rubrics",
        "subject_checks",
    ];
    {
        let mut s = core.settings.lock().unwrap();
        for key in maps {
            s.set(
                key,
                Json::obj().with("ПР2@А", "первый").with("ПР2@Б", "второй"),
            );
        }
        s.set(
            "learning_catalogs",
            Json::obj().with("Предмет", Json::arr()),
        );
    }
    core.try_save_settings().unwrap();
    let remove = r#"{"kind":"set","id":"ПР2@А"}"#;
    api::dispatch(&core, "remove", remove).unwrap();
    {
        let ws = core.ws.lock().unwrap();
        assert_eq!(ws.tasks.len(), 1);
        assert_eq!(ws.sets[0].id, "ПР2@Б");
        assert_eq!(ws.works.len(), 1);
    }
    for key in maps {
        assert!(core.settings().get(key).get("ПР2@А").is_null());
        assert_eq!(core.settings().get(key).get("ПР2@Б").str_or(""), "второй");
    }
    assert!(!core
        .settings()
        .get("learning_catalogs")
        .get("Предмет")
        .is_null());
    assert!(api::dispatch(&core, "remove", remove).is_err());
    api::dispatch(&core, "undo", "{}").unwrap();
    assert_eq!(core.ws.lock().unwrap().tasks.len(), 4);
    for key in maps {
        assert_eq!(core.settings().get(key).get("ПР2@А").str_or(""), "первый");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn curriculum_cloud_masks_contacts_and_limits_section() {
    use engine::{
        api,
        http::{HttpClient, HttpResponse},
    };
    struct Cloud;
    impl HttpClient for Cloud {
        fn request(
            &self,
            _: &str,
            _: &str,
            _: &[(String, String)],
            body: Option<&str>,
            _: u64,
        ) -> Result<HttpResponse, String> {
            let body = body.unwrap();
            assert!(body.contains("ОПК-6") && body.contains("study-test"));
            assert!(!body.contains("test@example.org") && !body.contains("Объем дисциплины"));
            Ok(HttpResponse {
                status: 200,
                body:
                    r#"{"choices":[{"message":{"content":"{\"items\":[{\"code\":\"ОПК-6\"}]}"}}]}"#
                        .into(),
            })
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let core = Core::new(root.clone(), Arc::new(Cloud), Arc::new(|_, _| {}));
    {
        let mut st = core.settings.lock().unwrap();
        st.set("active_provider", "example");
        st.set(
            "providers",
            vec![Json::obj()
                .with("kind", "openai")
                .with("id", "example")
                .with("model", "study-test")],
        );
    }
    let payload = Json::obj().with("text", "1. Перечень планируемых результатов обучения по дисциплине\nОПК-6. Знает основы теории баз данных и проектирования таблиц. test@example.org\n2. Объем дисциплины");
    let result = api::dispatch(&core, "learning_parse", &payload.to_string()).unwrap();
    assert!(result.contains("ОПК-6") && result.contains("test@example.org"));
    assert!(api::dispatch(
        &core,
        "learning_parse",
        &payload.with("model", "other").to_string()
    )
    .is_err());
    std::fs::remove_dir_all(root).unwrap();
}

// The journal-only binary deliberately has no MCP client.
#[cfg(not(feature = "journal-only"))]
#[test]
fn learning_without_points_and_bulk_undo() {
    use engine::{api, http::StdHttp, json, mcp::McpClient};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let core = Core::new(root.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    let assignment = root.join("ПР1.txt");
    std::fs::write(
        &assignment,
        "Вариант 1\nЗадание 1. Рассчитайте сумму чисел.",
    )
    .unwrap();
    core.add_tasks(&[assignment.to_string_lossy().into_owned()], None, "");
    for (name, group) in [("Громобоева", "Т-1"), ("Лесовиков", "Т-2")] {
        let path = root.join(format!("{name} Вариант 1.txt"));
        std::fs::write(&path, format!("Вариант 1\nОтвет {name}")).unwrap();
        core.add_works(&[path.to_string_lossy().into_owned()], None, group);
    }
    let call = |method: &str, p: Json| {
        api::dispatch(&core, method, &p.to_string()).and_then(|v| json::parse(&v))
    };
    let (set, id) = {
        let ws = core.ws.lock().unwrap();
        (ws.sets[0].id.clone(), ws.works[0].id.clone())
    };
    let request = Json::obj().with("set", &set).with("subject", "Математика");
    call("set_subject", request.clone()).unwrap();
    call(
        "learning_save",
        request
            .clone()
            .with(
                "items",
                vec![Json::obj()
                    .with("code", "ОК 01")
                    .with("description", "Счёт")],
            )
            .with("selected", vec!["ОК 01".to_string()]),
    )
    .unwrap();
    let items = vec![Json::obj().with("name", "Расчёт").with("max", 5)];
    call(
        "rubric_set",
        request.with(
            "rubric",
            Json::obj().with("enabled", false).with("items", items),
        ),
    )
    .unwrap();
    let client = McpClient::for_work(core.clone(), "тест", &id);
    let crit = client
        .call("get_grading_criteria", Json::obj())
        .unwrap()
        .str_or("");
    assert!(crit.contains("Счёт") && !crit.contains("Поставь баллы по каждому критерию"));
    let args = Json::obj().with("work_id", &id).with("grade", 4).with(
        "rubric",
        vec![Json::obj().with("name", "Расчёт").with("points", 0)],
    );
    client.call("submit_grade", args).unwrap();
    {
        let ws = core.ws.lock().unwrap();
        let o = &ws.outcomes[&id];
        assert_eq!(o.final_grade(), Some(4.0));
        assert!(o.llm.get("rubric").is_null());
    }
    let filter = Json::obj()
        .with("group", "Т-1")
        .with("task", set)
        .with("selected", vec![id.clone()]);
    let removed = Json::obj().with("filter", filter);
    let ids = call("filter_works", removed.clone())
        .unwrap()
        .get("ids")
        .str_list();
    assert_eq!(ids, vec![id.clone()]);
    assert!(call("filter_works", Json::obj().with("filter", Json::obj())).is_err());
    assert!(call("remove", removed.clone().with("ids", Json::arr())).is_err());
    call("remove", removed.with("ids", ids)).unwrap();
    assert_eq!(core.ws.lock().unwrap().works.len(), 1);
    call("undo", Json::obj()).unwrap();
    assert_eq!(core.ws.lock().unwrap().works.len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
// The journal-only binary deliberately has no MCP client.
#[cfg(not(feature = "journal-only"))]
#[test]
fn local_mcp_plugin_protocol_and_grade() {
    use engine::{api, http::StdHttp, json, mcp::McpClient};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let core = Core::new(root.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    let script = root.join("mock.sh");
    std::fs::write(&script,r#"set -eu
read -r init
case "$init" in *initialize*) ;; *) exit 1 ;; esac
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}}}}'
read -r ack
case "$ack" in *notifications/initialized*) ;; *) exit 1 ;; esac
read -r req
test "$TEST_VAR" = "sql"
case "$req" in
 *tools/list*) echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"sql"}]}}';;
 *tools/call*sql*SELECT*reference*42*) echo '{"jsonrpc":"2.0","id":2,"result":{"structuredContent":{"status":"fail","diagnostics":"wrong result"}}}';;
 *) exit 1;;
esac"#).unwrap();
    let call = |method: &str, p: Json| {
        api::dispatch(&core, method, &p.to_string()).and_then(|v| json::parse(&v))
    };
    let server = Json::obj()
        .with("name", "local")
        .with("command", "/bin/sh")
        .with("args", vec![script.to_string_lossy().to_string()])
        .with("env", Json::obj().with("TEST_VAR", "sql"))
        .with("active", true);
    let draft = server.clone().with("active", false);
    let hello = call("mcp_probe", Json::obj().with("server", draft)).unwrap();
    assert_eq!(hello.get("protocol").str_or(""), "2025-06-18");
    assert!(call("mcp_local", Json::obj()).unwrap().as_arr().is_empty());
    call(
        "mcp_local_save",
        Json::obj().with("servers", vec![server.clone()]),
    )
    .unwrap();
    assert_eq!(
        call("mcp_tools", Json::obj().with("name", "local"))
            .unwrap()
            .str_list(),
        vec!["sql"]
    );
    let task = root.join("ПР4.txt");
    std::fs::write(&task, "Задание. Выберите значение").unwrap();
    core.add_tasks(&[task.to_string_lossy().into_owned()], None, "");
    let work = root.join("Пряничков.txt");
    std::fs::write(&work, "SELECT 41").unwrap();
    core.add_works(&[work.to_string_lossy().into_owned()], None, "Т-1");
    let (id, set) = {
        let ws = core.ws.lock().unwrap();
        (ws.works[0].id.clone(), ws.sets[0].id.clone())
    };
    let conf = Json::obj().with(
        "mcp",
        Json::obj()
            .with("server", "local")
            .with("tool", "sql")
            .with("reference", 42),
    );
    call(
        "subject_save",
        Json::obj().with("set", set).with("config", conf),
    )
    .unwrap();
    let client = McpClient::for_work(core.clone(), "тест", &id);
    assert!(client
        .call("scan_work", Json::obj())
        .unwrap()
        .get("subject_checks")
        .str_or("")
        .contains("wrong result"));
    let r = client
        .call(
            "submit_grade",
            Json::obj().with("work_id", &id).with("grade", 5),
        )
        .unwrap();
    assert!(r.get("final_grade").f64_or(5.) < 5.);
    call(
        "mcp_local_save",
        Json::obj().with("servers", vec![server.with("active", false)]),
    )
    .unwrap();
    assert!(call("mcp_tools", Json::obj().with("name", "local")).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

// The journal-only binary deliberately has no MCP client.
#[cfg(not(feature = "journal-only"))]
#[test]
fn subject_checks_apply_on_submit_recalculation_and_recheck() {
    use engine::{api, http::StdHttp, mcp::McpClient, zip::ZipWriter};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let core = Core::new(root.clone(), Arc::new(StdHttp), Arc::new(|_, _| {}));
    let assignment = root.join("ПР1.txt");
    std::fs::write(
        &assignment,
        "Вариант 1\nЗадание 1. Рассчитайте сумму чисел.",
    )
    .unwrap();
    core.add_tasks(&[assignment.to_string_lossy().into_owned()], None, "");
    let mut book = ZipWriter::new();
    book.add_str(
        "xl/workbook.xml",
        r#"<workbook><sheets><sheet name="Расчёт" r:id="r1"/></sheets></workbook>"#,
    );
    book.add_str(
        "xl/_rels/workbook.xml.rels",
        r#"<Relationships><Relationship Id="r1" Target="worksheets/sheet1.xml"/></Relationships>"#,
    );
    book.add_str(
        "xl/worksheets/sheet1.xml",
        r#"<worksheet><sheetData><row r="1">
            <c r="A1"><v>1</v></c><c r="B1"><v>2</v></c>
            <c r="C1"><f>A1+B1</f><v>999</v></c></row></sheetData></worksheet>"#,
    );
    let path = root.join("Лесовиков Вариант 1.xlsx");
    let bytes = book.finish();
    std::fs::write(&path, &bytes).unwrap();
    core.add_works(&[path.to_string_lossy().into_owned()], None, "Т-1");
    let (set, id) = {
        let ws = core.ws.lock().unwrap();
        (ws.sets[0].id.clone(), ws.works[0].id.clone())
    };
    let save = |line: &str| {
        let p = Json::obj()
            .with("set", set.clone())
            .with("variant", "1")
            .with("config", Json::obj().with("excel", line));
        api::dispatch(&core, "subject_save", &p.to_string()).unwrap();
    };
    let submit = |client: &McpClient| {
        // Самоотчёт модели не может подменить результат локального теста.
        let fake = Json::obj().with("code", Json::obj().with("passed", 0).with("failed", 1));
        let args = Json::obj()
            .with("work_id", id.clone())
            .with("grade", 5)
            .with("subject_check", fake);
        client
            .call("submit_grade", args)
            .unwrap()
            .get("final_grade")
            .as_f64()
            .unwrap()
    };
    save("A1=4; B1=5 -> C1=9");
    let client = McpClient::for_work(core.clone(), "тест", &id);
    assert!(client
        .call("scan_work", Json::obj())
        .unwrap()
        .get("subject_checks")
        .str_or("")
        .contains("получено 9"));
    assert_eq!(submit(&client), 5.0);
    let fingerprint = || {
        let ws = core.ws.lock().unwrap();
        core.fingerprint(&ws, &ws.works[0])
    };
    let old = fingerprint();
    save("A1=4; B1=5 -> C1=999");
    assert_ne!(old, fingerprint());
    assert_eq!(submit(&McpClient::for_work(core.clone(), "тест", &id)), 4.0);
    assert_eq!(std::fs::read(path).unwrap(), bytes);

    // Заглушка раннера вместо запуска интерпретатора при тестировании ядра.
    let checks = engine::json::parse(r#"{"code":{"passed":1,"failed":3,"signals":[]}}"#).unwrap();
    let client = McpClient::with_checks(core.clone(), "тест", &id, checks);
    assert_eq!(submit(&client), 3.5);
    core.refinalize(&id).unwrap();
    assert_eq!(core.ws.lock().unwrap().outcomes[&id].grade, Some(3.5));
    std::fs::remove_dir_all(root).unwrap();
}
