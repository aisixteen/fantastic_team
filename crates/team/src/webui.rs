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
use serde_json::Value;

/// What `webui` was given.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WebUi {
    /// `--port N`; none keeps the recorded port, else picks a free one.
    pub port: Option<u16>,
    /// `--host ADDR`: the address the web host binds (loopback unless named).
    pub bind: Option<String>,
}

/// Why the two are refused together.
pub const WITH_CANVAS: &str = "`webui` and `canvas` cannot run together: both put a socket leg on the web host's one /{host_id}/ws route and the second would win; run one of them";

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
/// bundle and whether its record says `main: true`. Disk position is the parent.
#[derive(Debug, Clone)]
struct Held {
    id: String,
    parent: Option<String>,
    bundle: String,
    main: bool,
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
            });
            walk(&p.join("agents"), Some(&id), out)?;
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(&state.join("agents"), None, &mut out)?;
    Ok(out)
}

/// The page `webui` announces for the state folder `state`, at `host` on `port`: the main canvas
/// (the canvases no other canvas holds, a `main` one first, then in id order) on the canvas page
/// the first web host holding one holds (each by its bundle, `fantastic_tui::find`'s names), or
/// why there is none.
pub fn main_page(state: &Path, host: &str, port: u16) -> Result<String, String> {
    let all = held(state)?;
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
    let canvas = tops
        .first()
        .map(|c| c.id.clone())
        .ok_or_else(|| format!("the tree holds no canvas (`{}`)", find::CANVAS))?;
    let page = of(find::WEB)
        .iter()
        .find_map(|w| {
            of(find::PAGE)
                .into_iter()
                .find(|p| p.parent.as_deref() == Some(w.id.as_str()))
        })
        .map(|p| p.id.clone())
        .ok_or_else(|| format!("no web host holds a canvas page (`{}`)", find::PAGE))?;
    Ok(page_url(host, port, &page, &canvas))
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
        let value = |what: &str| {
            argv.get(i + 1)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| what.to_string())
        };
        match flag {
            "--port" => {
                w.port = Some(fantastic_tui::port_of(
                    value("--port needs a number")?,
                    "--port",
                )?)
            }
            "--host" => {
                w.bind = Some(fantastic_tui::bind_of(value(
                    "--host needs an IP address",
                )?)?)
            }
            _ => break,
        }
        i += 2;
    }
    rest.extend_from_slice(&argv[i..]);
    if rest.iter().any(|a| a == "webui") {
        return Err("`webui` is named twice".into());
    }
    if rest.iter().any(|a| a == "canvas") {
        return Err(WITH_CANVAS.into());
    }
    if rest.iter().any(|a| a == "run") {
        return Err("`run` needs a View: the terminal UI or the canvas; `webui` is neither".into());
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
            "ai anthropic --model m",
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
        let (w, rest) = split(&s("ai anthropic --model m webui --port 5")).unwrap();
        assert_eq!(w.unwrap().port, Some(5));
        assert_eq!(rest, s("--headless ai anthropic --model m"));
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
        for line in [
            "webui canvas",
            "canvas webui --port 5",
            "webui --port 5 ai canvas",
        ] {
            assert_eq!(split(&s(line)).unwrap_err(), WITH_CANVAS, "{line}");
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
