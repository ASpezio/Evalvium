// Проверка Linux-транспорта Evalvium. Qt/GTK-демон уведомлений заменяется только
// внутри отдельной тестовой сессии; плагин, D-Bus и сериализация настоящие.
#![cfg(target_os = "linux")]

use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_notification::NotificationExt;
use zbus::{OwnedVariant, message::Header};

const BUS: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

#[derive(Debug)]
enum Event {
    Show(String, String, String),
    Close(u32),
}

struct Desktop(Sender<Event>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        _app: String,
        _replaces_id: u32,
        _icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        _hints: HashMap<String, OwnedVariant>,
        _timeout: i32,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> u32 {
        let peer = header.sender().expect("имя соединения").to_string();
        if actions.chunks_exact(2).any(|pair| pair[0] == "default") {
            // Реальный допустимый порядок: сигнал приходит раньше ответа Notify.
            // Чтение ответа должно продолжаться, событие не должно потеряться.
            connection
                .emit_signal(
                    Some(peer.as_str()),
                    PATH,
                    BUS,
                    "ActionInvoked",
                    &(41u32, "default"),
                )
                .await
                .unwrap();
        }
        self.0.send(Event::Show(peer, summary, body)).unwrap();
        41
    }

    fn close_notification(&self, id: u32) {
        self.0.send(Event::Close(id)).unwrap();
    }
}

fn receive<T>(rx: &Receiver<T>) -> T {
    rx.recv_timeout(Duration::from_secs(8))
        .expect("нет ожидаемого события D-Bus")
}

#[test]
#[ignore = "только в отдельной сессии dbus-run-session"]
fn desktop_notification_round_trip() {
    assert_eq!(
        std::env::var("EVALVIUM_PRIVATE_TEST_BUS").as_deref(),
        Ok("1"),
        "используйте tools/test_linux_dbus.sh"
    );
    let (tx, rx) = mpsc::channel();
    let desktop = tauri::async_runtime::block_on(
        zbus::connection::Builder::session()
            .name(BUS)
            .replace_existing_names(false)
            .allow_name_replacements(false)
            .serve_at(PATH, Desktop(tx))
            .build(),
    )
    .unwrap();
    let app = mock_builder()
        .plugin(tauri_plugin_notification::init())
        .build(mock_context(noop_assets()))
        .unwrap();

    // Тот же вызов, что у кнопки тестового уведомления, без слушателей.
    app.notification()
        .builder()
        .title("Evalvium QA")
        .body("Первое сообщение")
        .show()
        .unwrap();
    let Event::Show(peer, title, body) = receive(&rx) else {
        panic!("ожидался Notify");
    };
    assert_eq!(
        (title.as_str(), body.as_str()),
        ("Evalvium QA", "Первое сообщение")
    );

    let (act_tx, act_rx) = mpsc::channel();
    app.notification()
        .on_action(move |act| act_tx.send(act.action_id().to_owned()).unwrap())
        .unwrap();
    let (closed_tx, closed_rx) = mpsc::channel();
    app.notification()
        .builder()
        .id(17)
        .title("Evalvium QA")
        .body("Второе сообщение")
        .on_close(move || closed_tx.send(()).unwrap())
        .show()
        .unwrap();
    let Event::Show(second_peer, title, body) = receive(&rx) else {
        panic!("ожидался второй Notify");
    };
    assert_eq!(
        (title.as_str(), body.as_str()),
        ("Evalvium QA", "Второе сообщение")
    );
    assert_eq!(peer, second_peer, "плагин должен сохранять соединение");

    assert_eq!(receive(&act_rx), "tap");
    // Удаление запрашивает асинхронная команда, а не только обычный поток.
    let handle = app.handle().clone();
    tauri::async_runtime::block_on(tauri::async_runtime::spawn(async move {
        handle.notification().remove_active(vec![17]).unwrap();
    }))
    .unwrap();
    assert!(matches!(receive(&rx), Event::Close(41)));
    tauri::async_runtime::block_on(desktop.emit_signal(
        Some(peer.as_str()),
        PATH,
        BUS,
        "NotificationClosed",
        &(41u32, 3u32),
    ))
    .unwrap();
    receive(&closed_rx);
}
