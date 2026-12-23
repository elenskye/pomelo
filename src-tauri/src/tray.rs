//! Menu bar: Pomelo keeps running when its window closes (⌘Q quits).
//! The 柚子 icon (a template image synced from visual-atelier, src/vendor/pomelo/marks/) is always the solid one.
//! The menu shows 柚子现在选的 and the two local services and holds the everyday controls; it is rebuilt only when
//! what it shows changes.

use crate::youzi::runtime::{ServiceState, ServiceStatus, Svc};
use crate::youzi::{self, Status};
use crate::AppState;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

const TRAY: &str = "pomelo";
const ICON: &[u8] = include_bytes!("../../src/vendor/pomelo/marks/menu-solid.png");

static SHOWN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let status = app.state::<AppState>().youzi.status();
    TrayIconBuilder::with_id(TRAY)
        .icon(Image::from_bytes(ICON)?)
        .icon_as_template(true)
        .tooltip("柚儿园")
        .menu(&build(app, &status)?)
        .show_menu_on_left_click(true)
        .on_menu_event(on_menu)
        .build(app)?;
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = signature(&status);
    Ok(())
}

pub fn refresh(app: &AppHandle) {
    let status = app.state::<AppState>().youzi.status();
    let sig = signature(&status);
    {
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        if *shown == sig {
            return;
        }
        *shown = sig;
    }
    let Some(tray) = app.tray_by_id(TRAY) else { return };
    if let Ok(menu) = build(app, &status) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The first line: 柚子现在选的.
fn headline(s: &Status) -> String {
    current(s).map_or_else(|| "还没有模型预设".into(), |p| format!("{} · 云端", p.name))
}

fn current(s: &Status) -> Option<&crate::youzi::profiles::Profile> {
    s.profiles.iter().find(|p| p.code() == s.selection)
}

fn service(s: &Status, svc: Svc) -> &ServiceStatus {
    match svc {
        Svc::Embedding => &s.embedding,
        Svc::Rerank => &s.rerank,
    }
}

fn service_title(s: &Status, svc: Svc) -> String {
    format!("{} · {}", svc.label(), service(s, svc).text)
}

/// Everything the menu shows; a change rebuilds it.
fn signature(s: &Status) -> String {
    let cloud: Vec<String> = s.profiles.iter().map(|p| format!("{}|{}|{}", p.id, p.name, p.model)).collect();
    let models = |st: &ServiceStatus| st.model.as_ref().map(|m| m.name.clone());
    format!(
        "{}\n{}\n{}|{:?}|{}|{:?}|{:?}|{:?}\n{}\n{:?}",
        headline(s),
        s.selection,
        service_title(s, Svc::Embedding),
        s.embedding.state,
        service_title(s, Svc::Rerank),
        s.rerank.state,
        models(&s.embedding),
        models(&s.rerank),
        s.generating,
        cloud,
    )
}

fn build(app: &AppHandle, s: &Status) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str, enabled: bool| MenuItem::with_id(app, id, text, enabled, None::<&str>);
    let sep = || PredefinedMenuItem::separator(app);

    let mut top: Vec<Box<dyn IsMenuItem<Wry>>> = vec![Box::new(item("status", &headline(s), false)?)];
    top.push(Box::new(sep()?));
    top.push(Box::new(item("open", "打开柚儿园", true)?));
    top.push(Box::new(if crate::capture::shortcut_ok() {
        MenuItem::with_id(app, "capture", "速记", true, Some("Alt+Space"))?
    } else {
        item("capture", "速记（⌥Space 被别的 App 占用）", true)?
    }));

    // 切换模型预设
    let mut models: Vec<Box<dyn IsMenuItem<Wry>>> = vec![];
    for p in &s.profiles {
        let on = s.selection == p.code();
        models.push(Box::new(CheckMenuItem::with_id(app, format!("model:{}", p.code()), &p.name, !on, on, None::<&str>)?));
    }
    if s.profiles.is_empty() {
        models.push(Box::new(item("h-none", "还没有模型预设", false)?));
    }
    let refs: Vec<&dyn IsMenuItem<Wry>> = models.iter().map(|b| b.as_ref()).collect();
    let switch = Submenu::with_id_and_items(app, "switch", if s.generating { "切换模型预设（正在生成回复）" } else { "切换模型预设" }, !s.generating, &refs)?;
    top.push(Box::new(switch));
    top.push(Box::new(sep()?));

    // 向量服务、重排服务
    for svc in Svc::ALL {
        let st = service(s, svc);
        let stopped = st.state == ServiceState::Stopped;
        let name = st.model.as_ref().map_or("模型清单里没有", |m| m.name.as_str());
        let id = svc.arg();
        let items = [
            item(&format!("{id}-name"), &format!("{name} · {}", st.text), false)?,
            item(&format!("{id}-start"), &format!("启动{}", svc.label()), stopped && !st.working && st.model.is_some())?,
            item(&format!("{id}-stop"), &format!("停止{}", svc.label()), !stopped && !st.working)?,
        ];
        let refs: Vec<&dyn IsMenuItem<Wry>> = items.iter().map(|i| i as &dyn IsMenuItem<Wry>).collect();
        top.push(Box::new(Submenu::with_id_and_items(app, id, service_title(s, svc), true, &refs)?));
    }
    top.push(Box::new(sep()?));
    top.push(Box::new(MenuItem::with_id(app, "quit", "退出柚儿园", true, Some("CmdOrCtrl+Q"))?));

    let refs: Vec<&dyn IsMenuItem<Wry>> = top.iter().map(|b| b.as_ref()).collect();
    Menu::with_items(app, &refs)
}

fn on_menu(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    // the app menu's items (menu.rs) come here too
    if id.starts_with("app:") {
        return;
    }
    let result = match id {
        "open" => {
            show_main(app);
            Ok(())
        }
        "capture" => {
            crate::capture::show(app);
            Ok(())
        }
        "quit" => {
            crate::native_editor::quit::request();
            Ok(())
        }
        "embedding-start" => youzi::service(app, Svc::Embedding, "start"),
        "embedding-stop" => youzi::service(app, Svc::Embedding, "stop"),
        "rerank-start" => youzi::service(app, Svc::Rerank, "start"),
        "rerank-stop" => youzi::service(app, Svc::Rerank, "stop"),
        other => match other.strip_prefix("model:") {
            Some(choice) => youzi::select(app, choice),
            None => Ok(()),
        },
    };
    if let Err(e) = result {
        eprintln!("menu bar: {e}");
    }
    // a click toggles a check item by itself: always redraw from the real state
    SHOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    refresh(app);
}
