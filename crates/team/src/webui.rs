//! The `webui` word: `fantastic_team webui [--port N] [--host ADDR]` serves the team page from
//! the binary, the way fantastic's `canvas` serves the canvas.
//!
//! The word is cut out by [`split`] and its flags are passed to fantastic's
//! `--headless --port --host`; the browser is the View.
//!
//! `webui` and `canvas` together are refused: both serve the one canvas page on the one web host.
//!
//! THE PAGE IT ANNOUNCES is found by bundle and position (#920), never by an id: the main canvas
//! (a `canvas.tools` no other canvas holds, a `main` one first) on the canvas page a web host
//! holds (a `canvas_page.tools` directly under a `web.tools`), as base's desktop app finds them.
//! The word reads them from the state folder the first run seeded, before the boot: no root field
//! names either (base#920).

use std::path::Path;

use fantastic_tui::find;
use serde_json::{Map, Value};

/// What `webui` was given.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebUi {
    /// `--port N`; none keeps the recorded port, else picks a free one.
    pub port: Option<u16>,
    /// `--host ADDR`: the address the web host binds (loopback unless named).
    pub bind: Option<String>,
}

/// The page of canvas `canvas` on the canvas page `page`, at the authority a browser dials for
/// `host` on `port`: base's page names its canvas in the URL and has no default (fantastic#1125,
/// a bare page URL is refused since fantastic#1271).
pub fn page_url(host: &str, port: u16, page: &str, canvas: &str) -> String {
    format!(
        "http://{}/{page}/file/index.html?canvas={canvas}",
        fantastic_tui::canvas_authority(host, port)
    )
}

/// One agent the state folder holds: its id, its parent (none at the top: the root's), its
/// bundle, whether its record says `main: true`, and the record. Disk position is the parent.
#[derive(Debug, Clone)]
struct Held {
    id: String,
    parent: Option<String>,
    bundle: String,
    main: bool,
    record: Map<String, Value>,
}

/// Every agent record under `state/agents`, parents first, each level in name order.
fn held(state: &Path) -> Result<Vec<Held>, String> {
    fn walk(dir: &Path, parent: Option<&str>, out: &mut Vec<Held>) -> Result<(), String> {
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        };
        let mut at: Vec<std::path::PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("agent.yaml").is_file())
            .collect();
        at.sort();
        for p in at {
            let file = p.join("agent.yaml");
            let text =
                std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            let rec: Value =
                serde_yaml::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
            let id = rec["id"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| p.file_name().unwrap_or_default().to_string_lossy().into());
            out.push(Held {
                id: id.clone(),
                parent: parent.map(str::to_string),
                bundle: rec["handler_module"].as_str().unwrap_or_default().into(),
                main: rec["main"].as_bool() == Some(true),
                record: rec.as_object().cloned().unwrap_or_default(),
            });
            walk(&p.join("agents"), Some(&id), out)?;
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(&state.join("agents"), None, &mut out)?;
    Ok(out)
}

/// The main canvas (the canvases no other canvas holds, a `main` one first, then in id order), and
/// the first web host that holds a canvas page with that page (each by its bundle,
/// `fantastic_tui::find`'s names): `(web host, page, canvas)`, or why there is none.
fn main_of(all: &[Held]) -> Result<(&Held, &Held, &Held), String> {
    let bundle_of = |id: &str| all.iter().find(|a| a.id == id).map(|a| a.bundle.as_str());
    let of = |b: &str| {
        let mut ids: Vec<&Held> = all.iter().filter(|a| a.bundle == b).collect();
        ids.sort_by(|a, b| a.id.cmp(&b.id));
        ids
    };
    let mut tops: Vec<&Held> = of(find::CANVAS)
        .into_iter()
        .filter(|c| c.parent.as_deref().and_then(bundle_of) != Some(find::CANVAS))
        .collect();
    tops.sort_by_key(|c| !c.main);
    let canvas = *tops
        .first()
        .ok_or_else(|| crate::text("no_canvas", &[("bundle", find::CANVAS)]))?;
    let (web, page) = of(find::WEB)
        .into_iter()
        .find_map(|w| {
            of(find::PAGE)
                .into_iter()
                .find(|p| p.parent.as_deref() == Some(w.id.as_str()))
                .map(|p| (w, p))
        })
        .ok_or_else(|| crate::text("no_page", &[("bundle", find::PAGE)]))?;
    Ok((web, page, canvas))
}

/// The page `webui` announces for the state folder `state`, at `host` on `port`: the main canvas
/// on the canvas page ([`main_of`]), or why there is none.
pub fn main_page(state: &Path, host: &str, port: u16) -> Result<String, String> {
    let all = held(state)?;
    let (_, page, canvas) = main_of(&all)?;
    Ok(page_url(host, port, &page.id, &canvas.id))
}

/// Whether a web host can listen at `host` on `port` now, or why not: a port another program holds
/// answers for that program, so no page is named on it (base#1443).
pub fn listens(host: &str, port: u16) -> Result<(), String> {
    match std::net::TcpListener::bind((host, port)) {
        Ok(_) => Ok(()),
        Err(e) => Err(crate::text(
            "no_listen",
            &[("at", &format!("{host}:{port}")), ("e", &e.to_string())],
        )),
    }
}

/// What a start says instead of starting when the team of the state folder `state` already runs
/// (#548): its pid and its main page, at the address and the port its web host's record names.
/// `None` when nobody holds the lock (a dead holder's is no team), and when the folder names no
/// page or no port: that start goes on to fantastic's own refusal.
pub fn running(state: &Path) -> Option<String> {
    let pid = fantastic_kernel::lock::held(state).ok()??;
    let all = held(state).ok()?;
    let (web, page, canvas) = main_of(&all).ok()?;
    let port = web.record.get("port").and_then(Value::as_u64)?;
    let port = u16::try_from(port).ok().filter(|p| *p > 0)?;
    let host = fantastic_web::listen_host(&web.record);
    let url = page_url(&host, port, &page.id, &canvas.id);
    Some(crate::text(
        "team_runs",
        &[("pid", &pid.to_string()), ("page", &url)],
    ))
}

/// Cut `webui [--port N] [--host ADDR]` out of `argv`. Returns what it was given (none
/// when the word is absent) and the argv fantastic parses: the rest, with `--headless`
/// added since the browser is the View (unless it names it, or `canvas`, itself).
/// `--port` and `--host` count as `webui`'s only directly after it.
pub fn split(argv: &[String]) -> Result<(Option<WebUi>, Vec<String>), String> {
    let Some(at) = argv.iter().position(|a| a == "webui") else {
        return Ok((None, argv.to_vec()));
    };
    let mut w = WebUi::default();
    let mut rest: Vec<String> = argv[..at].to_vec();
    let mut i = at + 1;
    while let Some(flag) = argv.get(i).map(String::as_str) {
        let value = argv.get(i + 1).filter(|v| !v.is_empty());
        match flag {
            "--port" => {
                let v = value.ok_or_else(|| crate::text("port_without_value", &[]))?;
                w.port = Some(fantastic_tui::port_of(v, "--port")?)
            }
            "--host" => {
                let v = value.ok_or_else(|| crate::text("host_without_value", &[]))?;
                w.bind = Some(fantastic_tui::bind_of(v)?)
            }
            _ => break,
        }
        i += 2;
    }
    rest.extend_from_slice(&argv[i..]);
    if rest.iter().any(|a| a == "webui") {
        return Err(crate::text("webui_twice", &[]));
    }
    if rest.iter().any(|a| a == "canvas") {
        return Err(crate::text("webui_with_canvas", &[]));
    }
    if rest.iter().any(|a| a == "run") {
        return Err(crate::text("run_needs_view", &[]));
    }
    if !rest.iter().any(|a| a == "--headless") {
        rest.insert(0, "--headless".into());
    }
    Ok((Some(w), rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn no_word_leaves_the_argv_to_fantastic() {
        for line in [
            "",
            "--headless",
            "canvas --port 8123",
            "--statedir /s --workdir /w",
        ] {
            assert_eq!(split(&s(line)).unwrap(), (None, s(line)));
        }
    }

    #[test]
    fn the_word_takes_port_and_host_in_any_order() {
        let (w, rest) = split(&s("webui --port 8123 --host 0.0.0.0")).unwrap();
        assert_eq!(
            w,
            Some(WebUi {
                port: Some(8123),
                bind: Some("0.0.0.0".into())
            })
        );
        assert_eq!(rest, s("--headless"));
        let (w, _) = split(&s("webui --host ::1 --port 9")).unwrap();
        assert_eq!(
            w,
            Some(WebUi {
                port: Some(9),
                bind: Some("::1".into())
            })
        );
        let (w, rest) = split(&s("webui")).unwrap();
        assert_eq!(w, Some(WebUi::default()));
        assert_eq!(rest, s("--headless"));
    }

    #[test]
    fn the_other_words_go_to_fantastic_headless() {
        let (w, rest) = split(&s("--statedir /s webui --port 5")).unwrap();
        assert_eq!(w.unwrap().port, Some(5));
        assert_eq!(rest, s("--headless --statedir /s"));
        let (_, rest) = split(&s("webui --headless")).unwrap();
        assert_eq!(rest, s("--headless"), "--headless is not doubled");
        // a flag after another word is that word's, left for fantastic to judge
        let (w, rest) = split(&s("webui system --port 5")).unwrap();
        assert_eq!(w, Some(WebUi::default()));
        assert_eq!(rest, s("--headless system --port 5"));
    }

    #[test]
    fn bad_flags_are_refused_in_fantastic_s_words() {
        for (line, want) in [
            ("webui --port", "--port needs a number"),
            ("webui --port 0", "--port must be 1..65535, got `0`"),
            ("webui --port 70000", "--port must be 1..65535, got `70000`"),
            ("webui --port x", "--port must be 1..65535, got `x`"),
            ("webui --host", "--host needs an IP address"),
            (
                "webui --host localhost",
                "--host must be an IP address, got `localhost`",
            ),
            ("webui webui", "named twice"),
        ] {
            let e = split(&s(line)).unwrap_err();
            assert!(e.contains(want), "{line}: {e}");
        }
    }

    #[test]
    fn canvas_and_run_do_not_go_with_it() {
        let with_canvas = "`webui` and `canvas` cannot run together: both put a socket leg on the web host's one /{host_id}/ws route and the second would win; run one of them";
        for line in [
            "webui canvas",
            "canvas webui --port 5",
            "webui --port 5 --statedir /s canvas",
        ] {
            assert_eq!(split(&s(line)).unwrap_err(), with_canvas, "{line}");
        }
        let e = split(&s("webui run htop")).unwrap_err();
        assert!(e.contains("`run` needs a View"), "{e}");
    }

    #[test]
    fn the_page_url_names_a_dialable_host() {
        assert_eq!(
            page_url("127.0.0.1", 8123, "pg", "c1"),
            "http://127.0.0.1:8123/pg/file/index.html?canvas=c1"
        );
        assert_eq!(
            page_url("0.0.0.0", 8123, "pg", "c2"),
            "http://localhost:8123/pg/file/index.html?canvas=c2"
        );
        assert_eq!(
            page_url("::1", 8123, "pg", "c1"),
            "http://[::1]:8123/pg/file/index.html?canvas=c1"
        );
    }

    /// Write `rec` as the record at `rel` (`a/agents/b`) under `state/agents`.
    fn put(state: &Path, rel: &str, rec: &str) {
        let d = state.join("agents").join(rel);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("agent.yaml"), rec).unwrap();
    }

    /// The main canvas and the canvas page are found by bundle and position: a sub-canvas and a
    /// canvas page outside a web host are not picked, a `main` canvas comes first, and no id is
    /// known to the code.
    #[test]
    fn the_main_page_is_found_by_bundle_and_position() {
        let dir = tempfile::TempDir::new().unwrap();
        let s = dir.path();
        put(
            s,
            "a_canvas",
            "id: a_canvas\nhandler_module: canvas.tools\n",
        );
        put(
            s,
            "m_canvas",
            "id: m_canvas\nhandler_module: canvas.tools\nmain: true\n",
        );
        put(
            s,
            "a_canvas/agents/inner",
            "id: inner\nhandler_module: canvas.tools\nmain: true\n",
        );
        put(
            s,
            "stray_page",
            "id: stray_page\nhandler_module: canvas_page.tools\n",
        );
        put(s, "host", "id: host\nhandler_module: web.tools\n");
        put(
            s,
            "host/agents/pg",
            "id: pg\nhandler_module: canvas_page.tools\n",
        );
        assert_eq!(
            main_page(s, "127.0.0.1", 9).unwrap(),
            "http://127.0.0.1:9/pg/file/index.html?canvas=m_canvas"
        );
    }

    #[test]
    fn no_canvas_or_no_page_is_said_by_bundle() {
        let dir = tempfile::TempDir::new().unwrap();
        let s = dir.path();
        let e = main_page(s, "127.0.0.1", 9).unwrap_err();
        assert!(e.contains("canvas.tools"), "{e}");
        put(s, "c", "id: c\nhandler_module: canvas.tools\n");
        let e = main_page(s, "127.0.0.1", 9).unwrap_err();
        assert!(e.contains("canvas_page.tools"), "{e}");
    }

    /// #548: the page of a team that runs is told from its folder, only while its lock is held.
    #[test]
    fn a_running_team_is_told_by_its_pid_and_its_page() {
        let dir = tempfile::TempDir::new().unwrap();
        let s = dir.path();
        let host = |more: &str| {
            put(
                s,
                "host",
                &format!("id: host\nhandler_module: web.tools\n{more}"),
            )
        };
        put(s, "c", "id: c\nhandler_module: canvas.tools\n");
        put(
            s,
            "host/agents/pg",
            "id: pg\nhandler_module: canvas_page.tools\n",
        );
        host("port: 8123\n");
        assert_eq!(running(s), None, "no lock");
        std::fs::write(s.join("lock.yaml"), "pid: 1\n").unwrap();
        assert_eq!(running(s), None, "a lock its dead holder left");
        fantastic_kernel::lock::acquire(s).unwrap();
        let said = |url: &str| {
            let pid = std::process::id();
            Some(format!(
                "this folder's team already runs (pid {pid}): {url}/pg/file/index.html?canvas=c"
            ))
        };
        assert_eq!(running(s), said("http://127.0.0.1:8123"));
        // the address its listener binds, as a browser dials it
        host("port: 8123\nbind: 0.0.0.0\n");
        assert_eq!(running(s), said("http://localhost:8123"));
        // no port to name: the start gets fantastic's refusal
        for more in ["", "port: 0\n", "port: 70000\n"] {
            host(more);
            assert_eq!(running(s), None, "{more:?}");
        }
        fantastic_kernel::lock::release(s).unwrap();
        host("port: 8123\n");
        assert_eq!(running(s), None, "the team stopped");
    }

    /// base#1443: a port another program holds is told, not named as the team's page.
    #[test]
    fn a_port_another_program_holds_is_told() {
        let other = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = other.local_addr().unwrap().port();
        let e = listens("127.0.0.1", port).unwrap_err();
        assert!(
            e.starts_with(&format!("nothing can listen on 127.0.0.1:{port}: ")),
            "{e}"
        );
        assert_eq!(listens("127.0.0.1", 0), Ok(()));
    }

    /// The stock tree a first run seeds: its main canvas on the canvas page its web host holds.
    #[test]
    fn a_seeded_folder_announces_its_main_canvas_page() {
        let dir = tempfile::TempDir::new().unwrap();
        crate::hydrate::seed(dir.path()).unwrap();
        assert_eq!(
            main_page(&dir.path().join(".fantastic"), "127.0.0.1", 8123).unwrap(),
            "http://127.0.0.1:8123/canvas_page/file/index.html?canvas=canvas_root"
        );
    }
}
