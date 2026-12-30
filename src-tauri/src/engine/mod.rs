//! Ядро приложения Evalvium. На Rust; криптографические примитивы берутся из RustCrypto, поэтому собирается и тестируется отдельно от оболочки Tauri
//! (см. tools/devserver).


// Обе автономные сборки разделяют схему данных. Неиспользуемые части
// типов остаются совместимыми; обработчики команд исключаются через cfg.
#![cfg_attr(any(feature = "journal-only", feature = "checking-only"), allow(dead_code))]

mod edition;
pub mod enterprise;
mod file_lock;
mod mcp_data;
// В автономном журнале общими остаются только формат ответов из старых
// ведомостей и константы схемы. Сервера и клиента проверки в сборке нет.
#[cfg(feature = "journal-only")]
use mcp_data as mcp;
pub mod api;
pub mod ipc;
mod os_paths;
mod app_mode;
#[cfg(not(feature = "journal-only"))]
mod intake;
mod operations;
#[cfg(not(feature = "journal-only"))]
mod sounds;
mod agreement;
#[cfg(not(feature = "journal-only"))]
mod validation;
pub mod assign;
pub mod core;
mod photo_edit;
pub mod detect;
pub mod diagnostics;
mod diagnostic_system;
mod hardware_probe;
#[cfg(not(feature = "checking-only"))]
mod journal_versions;
#[cfg(not(feature="journal-only"))]
mod workspace_preflight;
mod friendly_errors;
mod evidence;
mod document_review;
mod grading_gate;
mod free_rubric;
mod excel;
pub(crate) mod subject_runtime;
mod subject;
mod access;
mod hub;
mod curriculum;
#[cfg(not(feature = "journal-only"))]
mod ctt;
#[cfg(not(feature = "journal-only"))]
mod review_audit;
#[cfg(not(feature="journal-only"))]
mod review_signals;
#[cfg(windows)]
mod subject_windows;
pub mod parser_worker;
pub mod docx;
pub mod docview;
#[cfg(not(feature = "journal-only"))]
mod ppt_native;
#[cfg(not(feature = "journal-only"))]
mod office_reference;
#[cfg(not(feature = "journal-only"))]
mod office_original;
mod drawio;
mod source;
mod legacy;
mod open_formats;
mod rtf;
#[cfg(not(feature = "journal-only"))]
pub mod extras;
#[cfg(not(feature = "journal-only"))]
pub mod grader;
#[cfg(not(feature = "journal-only"))]
mod privacy;
mod recovery;
mod revision;
pub mod history;
pub mod imgfit;
pub mod raster_import;
pub mod lessons;
pub mod meta;
pub mod crypto;
pub mod calc;
pub mod vault;
#[cfg(not(feature = "journal-only"))]
pub mod perf;
#[cfg(not(feature = "journal-only"))]
mod ollama_hardware;
pub mod http;
pub mod journal;
#[cfg(not(feature = "checking-only"))]
mod journal_workbench;
mod journal_store;
#[cfg(not(feature = "checking-only"))]
mod journal_sqlite;
mod attestation;
mod submission;
pub mod json;
pub mod links;
#[cfg(not(feature = "journal-only"))]
pub mod llamacpp;
#[cfg(not(feature = "journal-only"))]
pub mod localsrv;
#[cfg(not(feature = "journal-only"))]
mod semantic_compare;
#[cfg(not(feature="journal-only"))]
mod review_drafts;
#[cfg(not(feature="journal-only"))]
mod course_assist;
pub mod anon;
#[cfg(not(feature = "journal-only"))]
pub mod taskphoto;
pub mod notify;
pub mod transfer;
pub mod updater;
pub mod llm;
#[cfg(not(feature = "journal-only"))]
pub mod mcp;
pub mod moodle;
pub mod moodle_ws;
#[cfg(not(any(feature="checking-only",feature="journal-only")))]
mod canvas;
pub mod office;
pub mod report;
mod review;
#[cfg(not(feature = "journal-only"))]
mod research;
mod pedagogy;
mod teacher_exports;
#[cfg(not(feature = "journal-only"))]
mod feedback;
pub mod roster;
#[cfg(not(feature = "checking-only"))]
pub mod schedule;
#[cfg(not(feature = "checking-only"))]
pub mod jimport;
#[cfg(not(feature = "checking-only"))]
mod journal_preset;
#[cfg(not(feature = "journal-only"))]
pub mod variants;
pub mod settings;
pub mod text;
pub mod zip;

#[cfg(not(feature = "journal-only"))]
pub mod chat;

#[cfg(test)]
mod parser_compatibility;
