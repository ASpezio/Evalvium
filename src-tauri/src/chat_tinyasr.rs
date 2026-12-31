//! Два фиксированных GET по явному нажатию. Запись обрабатывается отдельно, без HTTP.
use super::*;
use evalvium_local_asr as asr;
use std::io::Read;

#[derive(Default)]
pub(super) struct LocalSpeech {
    installing: AtomicBool,
    cancel: AtomicBool,
    downloaded: AtomicU64,
    pub(super) job: AtomicU64,
}
fn cache(view: &Webview) -> Result<std::path::PathBuf, String> {
    view.path()
        .app_local_data_dir()
        .map(|p| p.join("speech-models"))
        .map_err(|_| "ASR_STORAGE".into())
}
pub(super) async fn control(
    method: &str,
    p: &Json,
    view: &Webview,
    core: &Arc<Core>,
    shell: &Arc<Shell>,
    session: u64,
) -> Result<String, String> {
    if !visible(view, shell) {
        return Err("ASR_CANCELLED".into());
    }
    let dir = cache(view)?;
    let speech = &shell.local_speech;
    match method {
        "tinyasr_status" => {
            return Ok(Json::obj()
                .with("ready", asr::is_installed(&dir))
                .with("busy", speech.installing.load(Ordering::Acquire))
                .with(
                    "downloaded",
                    speech.downloaded.load(Ordering::Acquire) as i64,
                )
                .with("total", asr::TOTAL as i64)
                .to_string())
        }
        "tinyasr_notices" => return Ok(Json::obj().with("notice", asr::NOTICE).to_string()),
        "tinyasr_cancel_download" => {
            speech.cancel.store(true, Ordering::Release);
            return Ok("{}".into());
        }
        "tinyasr_cancel_recording" => {
            let job = p.get("job").i64_or(-1);
            if job > 0 {
                let _ = speech.job.compare_exchange(
                    job as u64,
                    job as u64 + 1,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
            return Ok("{}".into());
        }
        "tinyasr_install" if p.get("confirmed").bool_or(false) => {}
        _ => return Err("ASR_NOT_CONFIRMED".into()),
    }
    if speech.installing.swap(true, Ordering::AcqRel) {
        return Err("ASR_BUSY".into());
    }
    speech.cancel.store(false, Ordering::Release);
    speech.downloaded.store(0, Ordering::Release);
    let worker = Arc::clone(shell);
    let core = Arc::clone(core);
    let epoch = shell.capture_epoch.load(Ordering::Acquire);
    let res = tauri::async_runtime::spawn_blocking(move || {
        let transport = crate::model_transport::agent(true, 8, Some(12), None, 180);
        asr::install(
            &dir,
            &worker.local_speech.downloaded,
            || {
                current(&worker, session).is_ok()
                    && access(&core).is_ok()
                    && worker.capture_epoch.load(Ordering::Acquire) == epoch
                    && !worker.local_speech.cancel.load(Ordering::Acquire)
            },
            |part| {
                let r = crate::model_transport::send(
                    &transport,
                    "GET",
                    &asr::url(part),
                    &[],
                    &[],
                    None,
                )
                .map_err(|_| "ASR_NETWORK")?;
                if !r.status().is_success() {
                    return Err("ASR_NETWORK".into());
                }
                Ok(Box::new(r.into_body().into_reader()) as Box<dyn Read>)
            },
        )
    })
    .await;
    speech.installing.store(false, Ordering::Release);
    res.map_err(|_| "ASR_FAILED")??;
    Ok("{}".into())
}
pub(super) struct Request {
    pub(super) body: Vec<u8>,
    pub(super) lang: String,
    pub(super) session: u64,
    pub(super) epoch: u64,
    pub(super) job: u64,
}
pub(super) async fn transcribe(
    view: Webview,
    core: Arc<Core>,
    shell: Arc<Shell>,
    req: Request,
) -> Result<String, String> {
    if req.body.len() > asr::MAX_PCM
        || req.job == 0
        || req.job != shell.local_speech.job.load(Ordering::Acquire)
        || shell
            .review_voice
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(_, active)| *active)
    {
        return Err("ASR_INPUT".into());
    }
    let dir = cache(&view)?;
    {
        let mut busy = shell.stt_busy.lock().unwrap();
        if *busy {
            return Err("ASR_BUSY".into());
        }
        *busy = true;
    }
    let worker = Arc::clone(&shell);
    let owner = Arc::clone(&core);
    let res = tauri::async_runtime::spawn_blocking(move || {
        asr::recognize(&dir, &req.body, &req.lang, || {
            current(&worker, req.session).is_ok()
                && access(&owner).is_ok()
                && worker.capture_epoch.load(Ordering::Acquire) == req.epoch
                && worker.local_speech.job.load(Ordering::Acquire) == req.job
        })
    })
    .await;
    *shell.stt_busy.lock().unwrap() = false;
    current(&shell, req.session)?;
    access(&core)?;
    if !visible(&view, &shell)
        || shell.capture_epoch.load(Ordering::Acquire) != req.epoch
        || shell.local_speech.job.load(Ordering::Acquire) != req.job
    {
        return Err("ASR_CANCELLED".into());
    }
    Ok(Json::obj()
        .with("text", res.map_err(|_| "ASR_FAILED")??)
        .to_string())
}
