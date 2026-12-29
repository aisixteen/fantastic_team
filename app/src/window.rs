//! The desktop window (#37): which URL it opens, with what title and size.
//! And its menu's two items (#548): install the `fantastic_team` command, or remove it.
//! The spec is pure and always compiled; the Tauri wiring sits behind the
//! off-by-default `tauri` feature. No logic in the wiring.

use crate::command::Place;
use crate::validate_loopback;

/// The window title (`app.windows[0].title` in `app/tauri.conf.json`).
pub const TITLE: &str = "Fantastic Team";
/// The window width (`app.windows[0].width`).
pub const WIDTH: f64 = 1280.0;
/// The window height (`app.windows[0].height`).
pub const HEIGHT: f64 = 800.0;

/// What the one window shows.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSpec {
    pub label: &'static str,
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub url: String,
}

/// The window for `url`. Refuses anything but plain http on loopback, so the
/// window never opens a remote page.
pub fn window_spec(url: &str) -> Result<WindowSpec, String> {
    validate_loopback(url)?;
    Ok(WindowSpec {
        label: "main",
        title: TITLE.to_string(),
        width: WIDTH,
        height: HEIGHT,
        url: url.to_string(),
    })
}

/// The id of the menu item that installs the command.
pub const INSTALL: &str = "install_command";
/// The id of the menu item that removes it.
pub const REMOVE: &str = "remove_command";
/// The text of [`REMOVE`].
pub const REMOVE_TEXT: &str = "Remove the fantastic_team command";

/// The text of [`INSTALL`]; `moved`: the installed command leads to a place the app has left.
pub fn install_text(moved: bool) -> &'static str {
    if moved {
        "Install the fantastic_team command again (the app was moved)"
    } else {
        "Install the fantastic_team command"
    }
}

/// What a click on the menu item `id` answers, done at `place`; `None` for any other item.
pub fn clicked(id: &str, place: impl FnOnce() -> Result<Place, String>) -> Option<String> {
    let act = match id {
        INSTALL => Place::install,
        REMOVE => Place::remove,
        _ => return None,
    };
    Some(place().map_or_else(|e| e, |p| act(&p).to_string()))
}

/// Does the installed command lead to a place the app has left?
#[cfg(feature = "tauri")]
fn moved() -> bool {
    crate::command::here().is_ok_and(|p| p.moved())
}

/// The error when a Linux session has neither an X11 nor a Wayland display
/// (`DISPLAY`, `WAYLAND_DISPLAY`); `None` when one is set or off Linux.
pub fn display_error(x11: Option<&str>, wayland: Option<&str>) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let set = |v: Option<&str>| v.is_some_and(|v| !v.is_empty());
    if set(x11) || set(wayland) {
        return None;
    }
    Some("no display: set DISPLAY or WAYLAND_DISPLAY to open the window".to_string())
}

/// Installs the SIGINT and SIGTERM handlers now (inside a tokio runtime) and
/// returns the future that resolves when either arrives (Ctrl-C off unix).
#[cfg(unix)]
pub fn termination() -> Result<impl std::future::Future<Output = ()> + Send + 'static, String> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut int = signal(SignalKind::interrupt()).map_err(|e| format!("SIGINT: {e}"))?;
    let mut term = signal(SignalKind::terminate()).map_err(|e| format!("SIGTERM: {e}"))?;
    Ok(async move {
        tokio::select! {
            _ = int.recv() => {}
            _ = term.recv() => {}
        }
    })
}

/// Off unix: Ctrl-C.
#[cfg(not(unix))]
pub fn termination() -> Result<impl std::future::Future<Output = ()> + Send + 'static, String> {
    Ok(async {
        let _ = tokio::signal::ctrl_c().await;
    })
}

/// The menu, and its [`INSTALL`] item, whose text changes. macOS: the system's usual menus, with
/// the two items in the application menu under About; the other systems: one small menu.
#[cfg(feature = "tauri")]
fn menu(
    app: &tauri::AppHandle,
) -> tauri::Result<(
    tauri::menu::Menu<tauri::Wry>,
    tauri::menu::MenuItem<tauri::Wry>,
)> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let install = MenuItem::with_id(app, INSTALL, install_text(moved()), true, None::<&str>)?;
    let remove = MenuItem::with_id(app, REMOVE, REMOVE_TEXT, true, None::<&str>)?;
    if !cfg!(target_os = "macos") {
        let small = Submenu::with_items(app, "Command", true, &[&install, &remove])?;
        return Ok((Menu::with_items(app, &[&small])?, install));
    }
    let menu = Menu::default(app)?;
    let items = menu.items()?;
    if let Some(application) = items.first().and_then(|i| i.as_submenu()) {
        // About and its separator come first
        let line = PredefinedMenuItem::separator(app)?;
        application.insert_items(&[&install, &remove, &line], 2)?;
    }
    Ok((menu, install))
}

/// Show `answer` in the system's message window, and on the app's output, where it can be copied.
#[cfg(feature = "tauri")]
fn tell(app: &tauri::AppHandle, answer: &str) {
    use tauri_plugin_dialog::DialogExt;

    println!("fantastic-team-app: {answer}");
    app.dialog().message(answer).title(TITLE).show(|_| {});
}

/// Open the window on the main thread and block until the app exits; then
/// call `on_exit`. The packaged config already declares the `main` window,
/// so it is pointed at the spec's URL; without one, it is built here.
#[cfg(feature = "tauri")]
pub fn run_window(spec: WindowSpec, on_exit: impl FnOnce() + Send + 'static) -> Result<(), String> {
    run_window_with(spec, |_| {}, on_exit)
}

/// [`run_window`], and `opened` is handed the app once its window is set up: the window's own
/// test reads and closes the window through it (`tests/window.rs`).
#[cfg(feature = "tauri")]
pub fn run_window_with(
    spec: WindowSpec,
    opened: impl FnOnce(tauri::AppHandle) + Send + 'static,
    on_exit: impl FnOnce() + Send + 'static,
) -> Result<(), String> {
    use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};

    let url: tauri::Url = spec
        .url
        .parse()
        .map_err(|e| format!("window url {}: {e}", spec.url))?;
    let item = std::sync::Arc::new(std::sync::OnceLock::new());
    let shown = item.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .menu(move |app| {
            let (menu, install) = menu(app)?;
            let _ = item.set(install);
            Ok(menu)
        })
        .on_menu_event(move |app, event| {
            let Some(answer) = clicked(event.id().as_ref(), crate::command::here) else {
                return;
            };
            tell(app, &answer);
            if let Some(install) = shown.get() {
                let _ = install.set_text(install_text(moved()));
            }
        })
        .setup(move |app| {
            if let Some(w) = app.get_webview_window(spec.label) {
                w.set_title(&spec.title)?;
                w.navigate(url)?;
            } else {
                WebviewWindowBuilder::new(app, spec.label, WebviewUrl::External(url))
                    .title(&spec.title)
                    .inner_size(spec.width, spec.height)
                    .build()?;
            }
            opened(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .map_err(|e| format!("tauri: {e}"))?;
    let mut on_exit = Some(on_exit);
    app.run(move |_, event| {
        if let RunEvent::Exit = event {
            if let Some(f) = on_exit.take() {
                f();
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{page_url, DEFAULT_PORT};

    #[test]
    fn window_spec_opens_the_teams_page_url() {
        let url = page_url(9123, "pg", "c");
        let spec = window_spec(&url).unwrap();
        assert_eq!(
            spec.url,
            "http://127.0.0.1:9123/pg/file/index.html?canvas=c"
        );
        assert_eq!(spec.label, "main");
        assert_eq!(spec.title, TITLE);
    }

    #[test]
    fn display_error_needs_x11_or_wayland_on_linux() {
        if cfg!(target_os = "linux") {
            assert!(display_error(None, None).unwrap().contains("no display"));
            assert!(display_error(Some(""), Some("")).is_some());
            assert!(display_error(Some(":0"), None).is_none());
            assert!(display_error(None, Some("wayland-0")).is_none());
        } else {
            assert!(display_error(None, None).is_none());
        }
    }

    #[test]
    fn a_click_does_the_items_own_action_and_no_other() {
        use std::cell::Cell;
        let asked = Cell::new(0);
        let click = |id: &str, place: Result<Place, String>| {
            clicked(id, || {
                asked.set(asked.get() + 1);
                place
            })
        };
        let package = || Ok(Place::Package("/usr/bin".into()));
        let install = click(INSTALL, package()).unwrap();
        assert!(install.contains("already installed"), "{install}");
        let remove = click(REMOVE, package()).unwrap();
        assert!(remove.contains("when the package is removed"), "{remove}");
        assert_eq!(click(INSTALL, Err("no home".into())).unwrap(), "no home");
        assert_eq!(asked.get(), 3);
        // the system's own items reach the same listener
        assert_eq!(click("quit", package()), None);
        assert_eq!(asked.get(), 3, "another item looks at nothing");
    }

    #[test]
    fn the_install_item_says_when_the_app_was_moved() {
        assert_eq!(install_text(false), "Install the fantastic_team command");
        assert!(install_text(true).contains("again"));
    }

    #[test]
    fn window_spec_refuses_a_non_loopback_url() {
        let err = window_spec("http://example.com:8765/").unwrap_err();
        assert!(err.contains("example.com"), "{err}");
        assert!(window_spec("https://127.0.0.1:1/").is_err());
    }

    #[test]
    fn window_spec_accepts_ipv6_and_localhost() {
        assert!(window_spec("http://[::1]:8765/").is_ok());
        assert!(window_spec("http://localhost:8765/").is_ok());
    }

    #[test]
    fn window_spec_matches_tauri_conf() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json");
        let text = std::fs::read_to_string(&path).expect("read app/tauri.conf.json");
        let conf: serde_json::Value = serde_json::from_str(&text).expect("conf is JSON");
        let w = &conf["app"]["windows"][0];
        assert_eq!(w["title"].as_str(), Some(TITLE));
        assert_eq!(w["width"].as_f64(), Some(WIDTH));
        assert_eq!(w["height"].as_f64(), Some(HEIGHT));
        let url = page_url(DEFAULT_PORT, "pg", "c");
        let conf_url = w["url"].as_str().expect("window url");
        assert!(
            url.starts_with(conf_url.trim_end_matches('/')),
            "{url} vs {conf_url}"
        );
    }
}
