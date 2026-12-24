//! Pomelo OS backend. The only place that touches SQLite.
//! Tauri commands here are the application-service layer the UI calls.
//! Commands return `Result<T, String>`; error strings are user-facing Chinese.

mod autostart;
mod backup;
mod calendar;
mod canvas;
mod capture;
mod db;
mod dock;
mod health;
mod home;
mod icons;
mod menu;
pub mod mcp;
mod modules;
mod native_editor;
mod notify;
mod paths;
mod print;
mod youzi;
mod search;
mod secure;
mod settings;
mod site;
mod transfer;
mod tray;
mod undo;

use paths::DataPaths;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub(crate) paths: DataPaths,
    db: Mutex<Option<Connection>>,
    /// Undo / redo stacks for UI edits (see undo.rs).
    history: Mutex<undo::History>,
    /// 芝麻开门: the open vault key, in memory only (see modules/vault.rs).
    vault: Mutex<modules::vault::Session>,
    /// Set when the DB could not be opened/migrated; UI shows it instead of crashing.
    startup_error: Option<String>,
    /// 柚子 (AI): its own youzi.db, model services, cloud keys (see youzi/mod.rs).
    pub(crate) youzi: youzi::Youzi,
    /// search.db and its indexer (see search/mod.rs).
    pub(crate) search: search::Search,
    /// places.db: where each article was left (see native_editor/places.rs).
    pub(crate) places: native_editor::places::Places,
    /// The attachments of the article in the native editor, saved with it or not yet (native_editor/save.rs `hold`).
    held_files: Mutex<Vec<i64>>,
    /// Those of what couldn't be saved when 芝麻开门 shut.
    kept_files: Mutex<Vec<i64>>,
    /// Those a file on its way into it may turn out to be (`eye_files`).
    eyed_files: Arc<Mutex<Vec<i64>>>,
}

/// Attachments cleaning up leaves alone for now (`AppState::eye_files`).
pub(crate) struct Eyed(Arc<Mutex<Vec<i64>>>, Vec<i64>);
impl Drop for Eyed {
    fn drop(&mut self) {
        let mut ids = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for id in &self.1 {
            if let Some(i) = ids.iter().position(|x| x == id) { ids.swap_remove(i); }
        }
    }
}

impl AppState {
    fn init(paths: DataPaths, home: &Path, mode: youzi::Mode) -> Self {
        let existed = paths.db.exists();
        let opened = paths.ensure().and_then(|_| {
            let mut conn = db::open(&paths.db)?;
            db::migrate(&mut conn, db::MIGRATIONS, &paths.backups)?;
            if existed {
                // best effort: a failed daily snapshot must not block startup (UI retries on focus)
                if let Err(e) = backup::daily(&conn, &paths.backups) {
                    eprintln!("daily backup failed: {e}");
                }
            }
            Ok(conn)
        });
        // after pomelo.db: ensure() made the folders; a 柚子 failure never blocks the rest
        let youzi = youzi::Youzi::init(&paths, home, mode);
        let search = search::Search::open(&paths);
        let places = native_editor::places::Places::new(&paths.places_db);
        let (db, startup_error) = match opened {
            Ok(conn) => (Some(conn), None),
            Err(e) => (None, Some(e)),
        };
        Self { paths, db: Mutex::new(db), history: Mutex::default(), vault: Mutex::default(), startup_error, youzi, search, places, held_files: Mutex::default(), kept_files: Mutex::default(), eyed_files: Arc::default() }
    }

    pub(crate) fn keep_files(&self, ids: Vec<i64>) { *self.kept_files.lock().unwrap_or_else(|e| e.into_inner()) = ids; }
    pub(crate) fn hold_files(&self, ids: Vec<i64>) { *self.held_files.lock().unwrap_or_else(|e| e.into_inner()) = ids; }
    /// Until what it gives is dropped.
    pub(crate) fn eye_files(&self, ids: Vec<i64>) -> Eyed {
        self.eyed_files.lock().unwrap_or_else(|e| e.into_inner()).extend(&ids);
        Eyed(self.eyed_files.clone(), ids)
    }
    /// What cleaning up leaves alone, used or not.
    pub(crate) fn held_files(&self) -> Vec<i64> {
        let mut ids = self.held_files.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ids.extend(self.kept_files.lock().unwrap_or_else(|e| e.into_inner()).iter());
        ids.extend(self.eyed_files.lock().unwrap_or_else(|e| e.into_inner()).iter());
        ids
    }

    pub(crate) fn with_db<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T, String>) -> Result<T, String> {
        let mut guard = self.db.lock().map_err(|_| "数据库连接异常，请重启 App".to_string())?;
        match guard.as_mut() {
            Some(conn) => f(conn),
            None => Err(format!("数据库没有打开：{}", self.startup_error.as_deref().unwrap_or("未知原因"))),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    app_version: String,
    is_dev: bool,
    data_dir: String,
    db_path: String,
    schema_version: Option<i64>,
    startup_error: Option<String>,
    native_editor: bool,
}

#[tauri::command]
fn app_info(app: tauri::AppHandle, state: State<AppState>) -> AppInfo {
    AppInfo {
        app_version: app.package_info().version.to_string(),
        is_dev: paths::is_dev(),
        data_dir: state.paths.root.display().to_string(),
        db_path: state.paths.db.display().to_string(),
        schema_version: state.with_db(|c| db::user_version(c)).ok(),
        startup_error: state.startup_error.clone(),
        native_editor: native_editor::enabled(),
    }
}

#[tauri::command]
fn reveal_data_dir(app: tauri::AppHandle, state: State<AppState>) -> Result<(), String> {
    app.opener()
        .open_path(state.paths.root.display().to_string(), None::<&str>)
        .map_err(|e| format!("无法打开数据目录：{e}"))
}

/// Opens a task's link in its default app (see `common::link_target` for what counts as a link).
#[tauri::command]
fn open_link(app: tauri::AppHandle, link: String) -> Result<(), String> {
    use modules::common::{link_target, LinkTarget};
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    match link_target(&link, &home)? {
        LinkTarget::Url(url) => app.opener().open_url(url, None::<&str>),
        LinkTarget::Path(p) if !p.exists() => return Err(format!("找不到这个文件：{}", p.display())),
        LinkTarget::Path(p) => app.opener().open_path(p.display().to_string(), None::<&str>),
    }
    .map_err(|e| format!("打不开这个链接：{e}"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sweep {
    closed: usize,
    posted: usize,
}

/// Day-change chores (launch + when the date moves on): check-ins whose 时间段 ended are completed,
/// 固定支出 due by today are posted. Not undoable (it would just happen again).
#[tauri::command]
fn daily_sweep(state: State<AppState>) -> Result<Sweep, String> {
    state.with_db(|c| {
        let today = modules::todo::today(c)?;
        Ok(Sweep { closed: modules::todo::close_ended(c, &today)?, posted: modules::finance::post_due(c, &today)? })
    })
}

/// Plain copy to the pasteboard (the webview's own clipboard API is not reliable here).
#[tauri::command]
fn copy_text(text: String) {
    secure::copy_plain(&text);
}

#[tauri::command]
fn settings_get(state: State<AppState>, key: String) -> Result<Option<Value>, String> {
    state.with_db(|c| settings::get(c, &key))
}

#[tauri::command]
fn settings_set(state: State<AppState>, key: String, value: Value) -> Result<(), String> {
    state.with_db(|c| settings::set(c, &key, &value))
}

pub fn run() {
    // one Pomelo per data folder (paths.rs `already_open`): a second one leaves here, before any window or Dock icon
    static HELD: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();
    if paths::root_at_start().is_some_and(|root| paths::already_open(&root, &HELD)) {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(autostart::plugin())
        .plugin(capture::plugin())
        .menu(|app| menu::build(app, &menu::first_index()))
        .on_menu_event(|app, e| menu::on_event(app, &e))
        .setup(|app| {
            let base = app.path().data_dir()?; // ~/Library/Application Support
            let overridden = std::env::var_os(paths::DATA_DIR_ENV);
            let scratch = overridden.is_some();
            let mode = youzi::mode(scratch);
            let root = paths::resolve_root(&base, overridden.map(Into::into));
            let home = app.path().home_dir()?;
            app.manage(site::Site::new(site::mode(scratch), &home, &root));
            app.manage(canvas::Canvas::new(&home, scratch));
            app.manage(print::Print::default());
            app.manage(youzi::assistants::janitor::Janitor::new(youzi::assistants::janitor::mode(scratch), &home, &root));
            // 一网打尽's site icons: fetched only by the real app (dev, tests and scratch data dirs stay offline)
            app.manage(icons::Icons::new(root.join("icons"), !cfg!(debug_assertions) && !scratch));
            app.manage(mcp::remote::Remote::new(root.clone(), mode, scratch));
            app.manage(AppState::init(DataPaths::new(root), &home, mode));
            let handle = app.handle().clone();
            app.state::<AppState>().youzi.set_app(handle.clone());
            // Muse: served while Pomelo is open, if its switch is on
            mcp::remote::start_if_on(&handle);
            // DevJanitor 备份: compares when the drive is plugged in
            youzi::assistants::janitor::backup::watch(handle.clone());
            // the API keys' keychain item: read once now (a new build's one prompt), not mid-reply
            let keys = handle.clone();
            std::thread::spawn(move || keys.state::<AppState>().youzi.keys.load());
            // once: 投石问路's old 简历 field becomes the job's résumé in Seeker
            if let Err(e) = youzi::assistants::seeker::output::adopt_job_resumes(&app.state::<AppState>()) {
                eprintln!("[seeker] 简历一栏没搬过去：{e}");
            }
            capture::register(&handle);
            tray::init(&handle)?;
            // the login item opens Pomelo in the menu bar only (hidden before the window is first drawn)
            if autostart::launched_hidden() {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            autostart::init(&handle, scratch);
            notify::init(&handle, scratch);
            youzi::spawn_monitor(handle.clone());
            if scratch {
                modules::articles::export::try_on_start(&handle, &app.state::<AppState>().paths.root);
            }
            native_editor::init(&handle);
            search::indexer::spawn(handle);
            Ok(())
        })
        // 附件 images for the page: pomelo-file://localhost/<id> (stored images only, by id)
        .register_asynchronous_uri_scheme_protocol("pomelo-file", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || {
                let state = app.state::<AppState>();
                let dir = modules::attachments::folder_of(&state.paths.root);
                let found = request.uri().path().trim_start_matches('/').parse::<i64>().map_err(|e| e.to_string()).and_then(|id| state.with_db(|c| modules::attachments::image_bytes(c, &dir, id)));
                let resp = match found {
                    Ok((bytes, mime)) => tauri::http::Response::builder().header("Content-Type", mime).header("Cache-Control", "max-age=31536000, immutable").body(bytes),
                    Err(_) => tauri::http::Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(resp.unwrap_or_else(|_| tauri::http::Response::new(Vec::new())));
            });
        })
        // 呦呦漫游's images for the page: pomelo-site://localhost/<url on the site> (images under the site's public/)
        .register_asynchronous_uri_scheme_protocol("pomelo-site", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || {
                let url = modules::attachments::percent_decode(request.uri().path());
                let resp = match site::public_image(&app, &url) {
                    Some((bytes, mime)) => tauri::http::Response::builder().header("Content-Type", mime).header("Cache-Control", "no-cache").body(bytes),
                    None => tauri::http::Response::builder().status(404).body(Vec::new()),
                };
                responder.respond(resp.unwrap_or_else(|_| tauri::http::Response::new(Vec::new())));
            });
        })
        // closing the window keeps Pomelo running in the menu bar; ⌘Q / the menu bar quits.
        // 速记小窗: closing or losing the focus goes through its page (it writes the draft first)
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let _ = window.hide();
                native_editor::flush_hidden(window.app_handle());
            }
            WindowEvent::CloseRequested { api, .. } if window.label() == capture::LABEL => {
                api.prevent_close();
                capture::request_close(window.app_handle());
            }
            WindowEvent::Focused(false) if window.label() == capture::LABEL => {
                let _ = window.emit_to(capture::LABEL, "capture-blur", ());
            }
            _ => {}
        })
        .invoke_handler(native_editor::render::only_reads(tauri::generate_handler![
            app_info,
            reveal_data_dir,
            menu::app_menu_index,
            capture::capture_load,
            capture::capture_draft,
            capture::capture_files,
            capture::capture_pin,
            capture::capture_note,
            capture::capture_save_markdown,
            capture::capture_todo,
            capture::capture_undo,
            capture::capture_chat,
            capture::capture_chat_clear,
            capture::capture_chat_keep,
            capture::capture_fit,
            capture::capture_open,
            capture::capture_hide,
            copy_text,
            youzi::youzi_info,
            youzi::youzi_status,
            youzi::youzi_ui_get,
            youzi::youzi_ui_set,
            youzi::youzi_select,
            youzi::youzi_service,
            youzi::youzi_service_model,
            youzi::youzi_issue_action,
            youzi::youzi_issue_dismiss,
            youzi::youzi_cloud_model_save,
            youzi::youzi_cloud_model_delete,
            youzi::youzi_cloud_models_reorder,
            youzi::youzi_profile_save,
            youzi::youzi_profile_delete,
            youzi::youzi_profiles_reorder,
            youzi::bill::youzi_bill,
            youzi::bill::youzi_bill_set,
            youzi::youzi_cloud_key_save,
            youzi::youzi_cloud_key_remove,
            youzi::chat::youzi_messages,
            youzi::chat::youzi_send,
            youzi::chat::youzi_edit,
            youzi::chat::youzi_regenerate,
            youzi::chat::youzi_switch_version,
            youzi::chat::youzi_stop,
            youzi::files::youzi_import_file,
            youzi::files::youzi_open_file,
            youzi::knowledge::youzi_retrieval_plan,
            youzi::knowledge::youzi_retrieve,
            youzi::knowledge::youzi_kb_overview,
            youzi::knowledge::youzi_kb_library_create,
            youzi::knowledge::youzi_kb_library_rename,
            youzi::knowledge::youzi_kb_library_delete,
            youzi::knowledge::youzi_kb_libraries_reorder,
            youzi::knowledge::youzi_kb_folder_add,
            youzi::knowledge::youzi_kb_web_add,
            youzi::knowledge::youzi_kb_file_add,
            youzi::knowledge::youzi_kb_source_rename,
            youzi::knowledge::youzi_kb_source_remove,
            youzi::knowledge::youzi_kb_source_cloud,
            youzi::knowledge::youzi_kb_source_rebuild,
            youzi::knowledge::youzi_kb_scans_pause,
            youzi::knowledge::youzi_kb_scans_resume,
            youzi::cite::youzi_pdf_page,
            youzi::knowledge::youzi_kb_scan,
            youzi::knowledge::youzi_kb_open,
            youzi::knowledge::youzi_conversation_knowledge,
            youzi::knowledge::youzi_conversation_kb,
            youzi::knowledge::youzi_conversation_libraries,
            youzi::work::youzi_file_create_confirm,
            youzi::work::youzi_file_edit_confirm,
            youzi::work::youzi_file_edit_cancel,
            youzi::work::youzi_file_undo,
            youzi::work::youzi_word_defaults,
            youzi::work::youzi_save_word,
            youzi::assistants::translate::youzi_translate,
            youzi::assistants::seeker::youzi_seeker,
            youzi::assistants::rater::youzi_rater,
            youzi::assistants::rater::youzi_rater_save,
            youzi::assistants::rater::youzi_rater_delete,
            youzi::assistants::rater::youzi_rater_seconds,
            youzi::assistants::rater::qbank::youzi_rater_suggest,
            youzi::assistants::rater::qbank::youzi_rater_add,
            youzi::assistants::rater::qbank::youzi_rater_defaults,
            youzi::assistants::rater::qbank::youzi_rater_options,
            youzi::assistants::rater::qbank::youzi_rater_options_set,
            youzi::assistants::rater::practice::youzi_rater_practice,
            youzi::assistants::rater::practice::youzi_rater_round,
            youzi::assistants::rater::practice::youzi_rater_round_start,
            youzi::assistants::rater::practice::youzi_rater_mark,
            youzi::assistants::rater::practice::youzi_rater_stop,
            youzi::assistants::rater::practice::youzi_rater_round_delete,
            youzi::assistants::rater::practice::youzi_rater_pick,
            youzi::assistants::rater::practice::youzi_rater_follow,
            youzi::assistants::rater::practice::youzi_rater_keep,
            youzi::assistants::rater::practice::youzi_rater_comment,
            youzi::assistants::rater::practice::youzi_rater_rounds_delete,
            youzi::assistants::rater::youzi_rater_order,
            youzi::assistants::rater::youzi_rater_delete_many,
            youzi::assistants::seeker::catalog::youzi_seeker_records_order,
            youzi::assistants::seeker::catalog::youzi_seeker_records_enable,
            youzi::assistants::seeker::catalog::youzi_seeker_records_delete,
            youzi::assistants::seeker::catalog::youzi_seeker_group_rename,
            youzi::assistants::seeker::catalog::youzi_seeker_groups_order,
            youzi::assistants::seeker::model::youzi_seeker_prompts,
            youzi::assistants::rater::youzi_rater_prompts,
            youzi::assistants::rater::interview::youzi_rater_interviews,
            youzi::assistants::seeker::files::youzi_seeker_files,
            youzi::assistants::seeker::files::youzi_seeker_cv_text,
            youzi::assistants::rater::interview::youzi_rater_prep,
            youzi::assistants::rater::interview::youzi_rater_prep_save,
            youzi::assistants::rater::interview::youzi_rater_prep_keep,
            youzi::assistants::rater::interview::youzi_rater_review_save,
            youzi::assistants::rater::interview::youzi_rater_summarize,
            youzi::assistants::rater::record::youzi_rater_records,
            youzi::assistants::rater::record::youzi_rater_record,
            youzi::assistants::rater::record::youzi_rater_record_start,
            youzi::assistants::rater::record::youzi_rater_record_edit,
            youzi::assistants::rater::record::youzi_rater_record_save,
            youzi::assistants::rater::record::youzi_rater_record_discard,
            youzi::assistants::rater::interview::youzi_rater_review_keep,
            youzi::assistants::rater::interview::youzi_rater_review_rule,
            youzi::assistants::rater::interview::youzi_rater_interview_delete,
            youzi::assistants::rater::interview::youzi_rater_prep_word_place,
            youzi::assistants::rater::interview::youzi_rater_prep_word,
            youzi::assistants::seeker::youzi_seeker_folder,
            youzi::assistants::seeker::youzi_seeker_new,
            youzi::assistants::seeker::youzi_seeker_save,
            youzi::assistants::seeker::youzi_seeker_delete_blocks,
            youzi::assistants::seeker::youzi_seeker_use_job,
            youzi::assistants::seeker::company::youzi_seeker_knowledge,
            youzi::assistants::seeker::company::youzi_seeker_knowledge_add,
            youzi::assistants::seeker::company::youzi_seeker_company_names,
            youzi::assistants::seeker::company::youzi_seeker_job_company,
            youzi::assistants::seeker::company::youzi_seeker_job_company_set,
            youzi::assistants::seeker::catalog::youzi_seeker_record_save,
            youzi::assistants::seeker::catalog::youzi_seeker_record_delete,
            youzi::assistants::seeker::catalog::youzi_seeker_settings,
            youzi::assistants::seeker::import::youzi_seeker_import_preview,
            youzi::assistants::seeker::import::youzi_seeker_import_confirm,
            youzi::assistants::seeker::workflow::youzi_seeker_assemble,
            youzi::assistants::seeker::workflow::youzi_seeker_sources,
            youzi::assistants::seeker::workflow::youzi_seeker_source_apply,
            youzi::assistants::seeker::workflow::youzi_seeker_reorder,
            youzi::assistants::seeker::youzi_seeker_notes_settle,
            youzi::assistants::seeker::model::youzi_seeker_suggest,
            youzi::assistants::seeker::model::youzi_seeker_review,
            youzi::assistants::seeker::output::youzi_seeker_output_save,
            youzi::assistants::seeker::output::youzi_seeker_export_name,
            youzi::assistants::seeker::output::youzi_seeker_job_resume,
            youzi::assistants::seeker::output::youzi_seeker_job_resumes,
            youzi::assistants::translate::youzi_translate_settings,
            youzi::assistants::translate::youzi_translate_input,
            youzi::assistants::translate::youzi_translate_preview,
            youzi::assistants::translate::youzi_translate_run,
            youzi::assistants::translate::youzi_translate_stop,
            youzi::assistants::pub2md::youzi_pub2md,
            youzi::assistants::pub2md::youzi_pub2md_settings,
            youzi::assistants::pub2md::youzi_pub2md_add,
            youzi::assistants::pub2md::youzi_pub2md_resume,
            youzi::assistants::pub2md::youzi_pub2md_unqueue,
            youzi::assistants::pub2md::youzi_pub2md_stop,
            youzi::assistants::pub2md::youzi_pub2md_open,
            youzi::assistants::pub2md::youzi_pub2md_keys_save,
            youzi::assistants::pub2md::youzi_pub2md_keys_remove,
            youzi::assistants::pub2md::youzi_pub2md_preview,
            youzi::assistants::pub2md::youzi_pub2md_prompts,
            youzi::assistants::pub2md::youzi_pub2md_group,
            youzi::assistants::pub2md::youzi_pub2md_delete,
            youzi::assistants::site::youzi_site_draft,
            youzi::assistants::site::youzi_site_draft_run,
            youzi::assistants::site::youzi_site_draft_stop,
            youzi::assistants::site::youzi_site_draft_clear,
            youzi::storage::youzi_storage,
            youzi::storage::youzi_storage_delete_file,
            youzi::storage::youzi_storage_delete_stray,
            youzi::storage::youzi_storage_clean_empty,
            youzi::memory::youzi_memo_book,
            youzi::memory::youzi_memo_save,
            youzi::memory::youzi_memo_layer,
            youzi::memory::youzi_memo_delete,
            youzi::memory::youzi_memo_history,
            youzi::memory::youzi_memo_group_add,
            youzi::memory::youzi_memo_group_rename,
            youzi::memory::youzi_memo_group_delete,
            youzi::memory::youzi_memo_group_order,
            youzi::memory::youzi_memo_tidy,
            youzi::memory::youzi_memo_export,
            youzi::talk::youzi_greet,
            youzi::templates::youzi_templates,
            youzi::templates::youzi_template_save,
            youzi::templates::youzi_template_pin,
            youzi::templates::youzi_template_delete,
            youzi::data::youzi_data_cloud,
            youzi::assist::youzi_assist_models,
            youzi::assist::youzi_assist_model_set,
            youzi::assist::youzi_polish,
            youzi::assist::article_assist,
            youzi::assist::complete::youzi_site_english,
            youzi::assist::complete::youzi_fill_work,
            youzi::assist::complete::youzi_fill_job,
            youzi::assist::complete::youzi_split_task,
            youzi::assist::complete::youzi_trip_missing,
            youzi::assist::quick::youzi_quick_fill,
            youzi::data::youzi_data_cloud_set,
            youzi::templates::youzi_template_used,
            youzi::library::youzi_sides,
            youzi::library::youzi_side_templates,
            youzi::library::youzi_side_create,
            youzi::library::youzi_side_rename,
            youzi::library::youzi_side_prompt,
            youzi::library::youzi_side_icon,
            youzi::library::youzi_side_private,
            youzi::library::youzi_side_reorder,
            youzi::library::youzi_side_delete,
            youzi::library::youzi_side_setup,
            youzi::library::youzi_side_profile,
            youzi::library::youzi_side_seen,
            youzi::delegate::youzi_delegation,
            youzi::delegate::youzi_delegation_process,
            youzi::delegate::youzi_delegation_stop,
            youzi::delegate::youzi_delegation_upload,
            youzi::delegate::youzi_worker_profile,
            youzi::library::youzi_side_template_save,
            youzi::library::youzi_side_template_delete,
            youzi::library::youzi_side_templates_reorder,
            youzi::talk::youzi_main,
            youzi::talk::youzi_page,
            youzi::talk::youzi_main_seen,
            youzi::talk::youzi_queue,
            youzi::talk::youzi_queue_add,
            youzi::talk::youzi_unqueue,
            youzi::talk::youzi_send_queued,
            youzi::talk::youzi_interrupt,
            youzi::talk::youzi_temp,
            youzi::talk::youzi_temp_clear,
            youzi::tidy::youzi_tidy_profile,
            youzi::tidy::youzi_tidy_profile_set,
            youzi::tidy::youzi_whole,
            youzi::recall::youzi_main_days,
            youzi::recall::youzi_main_day,
            youzi::find::youzi_main_find,
            youzi::talk::youzi_temp_keep,
            youzi::prompts::youzi_persona,
            youzi::prompts::youzi_persona_save,
            youzi::prompts::youzi_prompt_save,
            youzi::prompts::youzi_prompt_keep,
            youzi::chat::youzi_ask_answer,
            youzi::atlas::history::atlas_overview,
            youzi::atlas::history::atlas_get,
            youzi::atlas::history::atlas_delete,
            youzi::schedule::atlas_run,
            youzi::export::youzi_export_markdown,
            youzi::export::youzi_export_package,
            open_link,
            daily_sweep,
            settings_get,
            settings_set,
            transfer::import_preview,
            transfer::import_apply,
            transfer::export_to,
            undo::undo_last,
            undo::redo_last,
            backup::backups_list,
            backup::backup_now,
            backup::backup_daily,
            backup::backup_restore,
            backup::reveal_backups_dir,
            modules::books::books_list,
            modules::books::books_create,
            modules::books::books_update,
            modules::books::books_delete,
            modules::bookmarks::bookmarks_list,
            modules::bookmarks::bookmarks_create,
            modules::bookmarks::bookmarks_update,
            modules::bookmarks::bookmarks_place,
            modules::bookmarks::bookmarks_delete,
            icons::bookmarks_icons,
            modules::films::films_list,
            modules::films::films_create,
            modules::films::films_update,
            modules::films::films_delete,
            modules::games::games_list,
            modules::games::games_create,
            modules::games::games_update,
            modules::games::games_delete,
            modules::games::games_move_preview,
            modules::games::games_from_list,
            modules::links::links_lookup,
            modules::links::links_suggest,
            modules::links::links_backlinks,
            modules::links::links_thing,
            modules::kinds::kinds_list,
            modules::kinds::kinds_create,
            modules::kinds::kinds_rename,
            modules::kinds::kinds_delete,
            modules::kinds::kinds_reorder,
            modules::drawing::drawing_courses,
            modules::drawing::drawing_courses_reorder,
            modules::drawing::drawing_lessons_reorder,
            modules::drawing::drawing_course_create,
            modules::drawing::drawing_course_update,
            modules::drawing::drawing_course_delete,
            modules::drawing::drawing_lessons,
            modules::drawing::drawing_lesson_create,
            modules::drawing::drawing_lesson_update,
            modules::drawing::drawing_lesson_delete,
            modules::packing::packing_templates,
            modules::packing::packing_templates_reorder,
            modules::packing::packing_items_reorder,
            modules::finance::fin_accounts,
            modules::finance::fin_account_create,
            modules::finance::fin_account_update,
            modules::finance::fin_account_delete,
            modules::finance::fin_accounts_reorder,
            modules::finance::fin_assets,
            modules::finance::fin_balances_save,
            modules::finance::fin_holdings,
            modules::finance::fin_holdings_save,
            modules::finance::flows::fin_range,
            youzi::assistants::importer::youzi_importer,
            youzi::assistants::importer::youzi_importer_save,
            youzi::assistants::importer::youzi_importer_extract,
            youzi::assistants::importer::youzi_importer_match,
            youzi::assistants::importer::youzi_importer_tidy,
            modules::finance::import::fin_import_link_pending,
            modules::finance::import::fin_import_set_category,
            modules::finance::import::fin_import_resolve,
            modules::finance::import::fin_import_unlink,
            modules::finance::import::fin_import_preview,
            modules::finance::import::fin_import_add,
            modules::finance::import::fin_import_ignore,
            modules::finance::import::fin_import_rename,
            modules::finance::import::fin_import_delete,
            modules::finance::import::fin_imports_reorder,
            modules::finance::import::fin_imports,
            modules::finance::import::fin_import_batch,
            modules::finance::import::fin_import_save,
            modules::finance::import::fin_import_commit,
            modules::finance::import::fin_entry_sources,
            modules::finance::import::fin_refund_candidates,
            modules::finance::fin_entry_create,
            modules::finance::fin_entry_update,
            modules::finance::fin_entry_delete,
            modules::finance::fin_entries_update,
            modules::finance::fin_entries_delete,
            modules::finance::fin_fixed,
            modules::finance::fin_fixed_create,
            modules::finance::fin_fixed_update,
            modules::finance::fin_fixed_delete,
            modules::finance::fin_fixed_reorder,
            modules::finance::fin_budgets,
            modules::finance::fin_budgets_save,
            modules::finance::fin_totals,
            modules::jobs::job_statuses,
            modules::jobs::job_status_create,
            modules::jobs::job_status_update,
            modules::jobs::job_status_delete,
            modules::jobs::job_statuses_reorder,
            modules::jobs::jobs_list,
            modules::jobs::job_stats,
            modules::todo::todo_subtasks_create,
            modules::packing::packing_trip_items_create,
            modules::jobs::job_create,
            modules::jobs::job_update,
            modules::jobs::job_follow_up,
            modules::jobs::job_delete,
            modules::notes::notes_list,
            modules::articles::articles_list,
            modules::articles::articles_overview,
            modules::articles::articles_titles,
            modules::articles::article_get,
            modules::articles::article_create,
            modules::articles::article_update,
            modules::articles::article_trash,
            modules::articles::article_restore,
            modules::articles::article_delete,
            modules::articles::articles_empty_trash,
            modules::articles::article_lock,
            modules::articles::articles_tag_set,
            modules::articles::articles_tag_rename,
            modules::articles::articles_tag_place,
            modules::articles::articles_tag_pins,
            modules::articles::articles_tag_delete,
            modules::articles::import::articles_bear_preview,
            modules::articles::import::articles_bear_import,
            modules::articles::import::articles_import_files,
            modules::articles::export::articles_export,
            modules::articles::export::articles_export_dir,
            modules::articles::export::articles_export_reveal,
            print::print_job,
            print::print_page,
            print::print_picture,
            print::print_pdf_save,
            print::print_docx_save,
            print::print_fail,
            print::print_done,
            modules::notes::notes_overview,
            modules::attachments::attachments_add_paths,
            modules::attachments::attachments_add_bytes,
            modules::attachments::attachments_of,
            modules::attachments::attachment_open,
            modules::attachments::attachments_usage,
            modules::attachments::attachments_clean,
            modules::days::days_list,
            modules::days::day_create,
            modules::days::day_update,
            modules::days::day_delete,
            modules::todo::todo_tasks_from_note,
            youzi::assist::complete::youzi_note_tasks,
            youzi::files::youzi_import_image,
            youzi::files::youzi_import_web,
            modules::custom::custom_list,
            modules::custom::custom_create,
            modules::custom::custom_update,
            modules::custom::custom_delete,
            modules::lists::list_fields,
            modules::lists::list_field_create,
            modules::lists::list_field_update,
            modules::lists::list_field_delete,
            modules::lists::list_fields_reorder,
            modules::lists::list_items,
            modules::lists::list_item_create,
            modules::lists::list_item_update,
            modules::lists::list_item_delete,
            modules::lists::list_items_reorder,
            modules::progress::progress_courses,
            modules::progress::progress_course_create,
            modules::progress::progress_course_update,
            modules::progress::progress_course_delete,
            modules::progress::progress_courses_reorder,
            modules::progress::progress_lessons,
            modules::progress::progress_lesson_create,
            modules::progress::progress_lesson_update,
            modules::progress::progress_lesson_delete,
            modules::progress::progress_lessons_reorder,
            modules::notes::note_create,
            modules::notes::note_update,
            modules::notes::note_delete,
            modules::notes::notes_tag_rename,
            modules::notes::notes_tag_set,
            modules::notes::notes_tag_place,
            modules::notes::notes_tag_pins,
            modules::notes::notes_tag_delete,
            search::search_all,
            search::query::search_similar,
            search::query::search_notes_similar,
            search::query::search_articles_similar,
            youzi::skills::library::youzi_skills,
            youzi::handbook::youzi_handbook,
            mcp::youzi_mcp,
            mcp::youzi_mcp_set,
            mcp::youzi_mcp_rule_set,
            mcp::remote::youzi_mcp_remote_set,
            mcp::remote::youzi_mcp_remote_host,
            mcp::remote::youzi_mcp_pair,
            mcp::remote::youzi_mcp_asks,
            mcp::remote::youzi_mcp_answer,
            mcp::remote::youzi_mcp_revoke,
            youzi::skills::library::youzi_skill_set,
            youzi::skills::library::youzi_my_skill_save,
            youzi::skills::library::youzi_my_skill_delete,
            youzi::skills::library::youzi_skill_key_save,
            youzi::skills::library::youzi_skill_key_remove,
            youzi::skills::library::youzi_skill_contact_set,
            youzi::schedule::youzi_schedules,
            youzi::schedule::youzi_schedule_save,
            youzi::schedule::youzi_schedule_enable,
            youzi::schedule::youzi_schedule_delete,
            youzi::schedule::youzi_schedule_run,
            youzi::brief::youzi_brief,
            youzi::brief::youzi_brief_write,
            youzi::brief::youzi_brief_set,
            autostart::app_autostart,
            autostart::app_autostart_set,
            notify::notify_settings,
            notify::notify_set,
            notify::notify_open_system,
            youzi::act::card::youzi_card_confirm,
            youzi::act::card::youzi_card_cancel,
            youzi::act::card::youzi_card_side_edit,
            search::query::search_index_status,
            health::health_check,
            home::home_overview,
            calendar::calendar_span,
            dock::dock_live,
            youzi::assistants::janitor::janitor_overview,
            youzi::assistants::janitor::janitor_scan,
            youzi::assistants::janitor::janitor_stop,
            youzi::assistants::janitor::janitor_ring,
            youzi::assistants::janitor::janitor_clean,
            youzi::assistants::janitor::janitor_trash,
            youzi::assistants::janitor::janitor_empty_trash,
            youzi::assistants::janitor::janitor_memory,
            youzi::assistants::janitor::janitor_reveal,
            youzi::assistants::janitor::janitor_settings,
            youzi::assistants::janitor::janitor_settings_set,
            youzi::assistants::janitor::janitor_open_privacy,
            youzi::assistants::janitor::janitor_envs,
            youzi::assistants::janitor::janitor_rule_delete,
            youzi::assistants::janitor::janitor_rule_rename,
            youzi::assistants::janitor::janitor_agent,
            youzi::assistants::janitor::janitor_agent_new,
            youzi::assistants::janitor::janitor_agent_set,
            youzi::assistants::janitor::janitor_agent_prompt,
            youzi::assistants::janitor::janitor_card,
            youzi::assistants::janitor::janitor_card_trash,
            youzi::assistants::janitor::janitor_card_run,
            youzi::assistants::janitor::janitor_card_stop,
            youzi::assistants::janitor::janitor_card_rule,
            youzi::assistants::janitor::janitor_card_cancel,
            youzi::assistants::janitor::backup::janitor_backup_overview,
            youzi::assistants::janitor::backup::janitor_backup_compare,
            youzi::assistants::janitor::backup::janitor_backup_drive,
            youzi::assistants::janitor::backup::janitor_backup_pick,
            youzi::assistants::janitor::backup::janitor_backup_start,
            youzi::assistants::janitor::backup::janitor_backup_stop,
            youzi::assistants::janitor::backup::janitor_backup_forget,
            youzi::assistants::janitor::backup::janitor_backup_move,
            youzi::assistants::janitor::backup::look::janitor_backup_look,
            youzi::assistants::janitor::backup::cards::janitor_card_backup,
            youzi::assistants::janitor::backup::pikpak::janitor_pikpak_login,
            youzi::assistants::janitor::backup::pikpak::janitor_pikpak_logout,
            youzi::assistants::janitor::backup::pikpak::janitor_pikpak_set,
            youzi::assistants::janitor::backup::pikpak::janitor_pikpak_stop,
            youzi::assistants::janitor::backup::pikpak::janitor_pikpak_start,
            site::site_overview,
            site::site_changes,
            site::site_diff,
            site::site_prepare,
            site::site_publish,
            site::site_dismiss,
            site::site_history,
            site::site_server_start,
            site::site_server_stop,
            site::site_sandbox,
            site::site_set_folder,
            site::site_works,
            site::site_work,
            site::site_work_save,
            site::site_work_create,
            site::site_work_add_version,
            site::site_work_rename,
            site::site_work_delete,
            site::site_image_bytes,
            site::site_files_add,
            site::site_now_list,
            site::site_now,
            site::site_now_save,
            site::site_now_create,
            site::site_now_delete,
            site::site_status_save,
            site::site_about,
            site::site_about_save,
            site::site_career,
            site::site_career_save,
            site::site_registry,
            site::site_registry_save,
            site::site_registry_citations,
            site::site_registry_delete,
            site::site_registry_unregistered,
            site::site_registry_adopt,
            site::site_terms,
            site::site_terms_save,
            site::site_links_save,
            site::site_assets,
            site::site_preview,
            modules::vault::vault_status,
            modules::vault::vault_setup,
            modules::vault::vault_unlock,
            modules::vault::vault_unlock_touch,
            modules::vault::vault_lock,
            modules::vault::vault_touch,
            modules::vault::vault_change_password,
            modules::vault::vault_list,
            modules::vault::vault_get,
            modules::vault::vault_create,
            modules::vault::vault_update,
            modules::vault::vault_delete,
            modules::vault::vault_reorder,
            modules::vault::vault_copy,
            modules::vault::vault_generate,
            modules::vault::vault_archive,
            modules::vault::vault_categories,
            modules::vault::vault_category_create,
            modules::vault::vault_category_rename,
            modules::vault::vault_category_delete,
            modules::vault::vault_category_reorder,
            modules::packing::packing_template_create,
            modules::packing::packing_template_update,
            modules::packing::packing_template_delete,
            modules::packing::packing_trips,
            modules::packing::packing_trip_create,
            modules::packing::packing_trip_update,
            modules::packing::packing_trip_delete,
            modules::packing::packing_template_items,
            modules::packing::packing_template_item_create,
            modules::packing::packing_template_item_update,
            modules::packing::packing_template_item_delete,
            modules::packing::packing_trip_items,
            modules::packing::packing_trip_item_create,
            modules::packing::packing_trip_item_update,
            modules::packing::packing_trip_item_delete,
            modules::todo::todo_groups,
            modules::todo::todo_group_create,
            modules::todo::todo_group_rename,
            modules::todo::todo_group_delete,
            modules::todo::todo_goals,
            modules::todo::todo_goal_create,
            modules::todo::todo_goal_update,
            modules::todo::todo_goal_delete,
            modules::todo::todo_tasks,
            modules::todo::todo_task_create,
            modules::todo::todo_task_update,
            modules::todo::todo_task_set_done,
            modules::todo::todo_task_delete,
            modules::todo::todo_agenda,
            modules::todo::todo_done_between,
            modules::todo::todo_task_skip,
            modules::todo::todo_logs,
            modules::todo::todo_log,
            modules::todo::todo_log_delete,
            modules::todo::todo_month,
            modules::todo::todo_groups_reorder,
            modules::todo::todo_goals_reorder,
            modules::todo::todo_tasks_reorder,
            canvas::canvas_overview,
            canvas::canvas_start,
            canvas::canvas_stop,
            canvas::canvas_list,
            canvas::canvas_boards,
            canvas::canvas_set_folder,
            canvas::canvas_rename,
            canvas::canvas_delete,
            canvas::canvas_restore,
            canvas::canvas_name,
            native_editor::native_open,
            native_editor::native_kept,
            native_editor::native_leave,
            native_editor::native_stay,
            native_editor::native_drop,
            native_editor::native_flush,
            native_editor::native_close,
            native_editor::native_refresh,
            native_editor::native_resolve,
            native_editor::native_frame,
            native_editor::native_cover,
            native_editor::native_hide,
            native_editor::native_focus,
            native_editor::native_wear, native_editor::native_do,
            native_editor::native_forget_notes,
            native_editor::quit::quit_listen,
            native_editor::quit::quit_saved,
        ]))
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            // Dock icon clicked while the window is hidden
            RunEvent::Reopen { .. } => tray::show_main(app),
            RunEvent::ExitRequested { api, .. } if !native_editor::quit::allowed() => {
                api.prevent_exit();
                native_editor::quit::request();
            }
            RunEvent::Exit => {
                capture::unregister(app);
                youzi::chat::shutdown(app);
                youzi::assistants::janitor::backup::pikpak::on_exit(app);
                app.state::<site::Site>().on_exit();
                app.state::<canvas::Canvas>().on_exit();
                app.state::<mcp::remote::Remote>().stop();
            }
            _ => {}
        });
}
