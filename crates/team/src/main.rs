//! The team binary: fantastic's command line, unchanged, with this repo's
//! bundles added to the registry (the `extras` of `fantastic_tui::main_with`).
//! The team's bundles sit on top of fantastic: no config file of its own.
//!
//! The binary takes fantastic's words: `--headless`, `canvas`, `run …`,
//! `mcp` and `send`. Fantastic runs in the directory it is started in.
//! With no words and no terminal on its output it prints fantastic's readme followed by this repo's. One recipe word is the team's own, `webui [--port N] [--host ADDR]`: the team page from the binary (`webui.rs`), which passes its flags to fantastic's `--headless --port --host`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fantastic_kernel::persistence;
use fantastic_team::register_team;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    // `webui [--port N] [--host ADDR]`: the team page from the binary. Fantastic has no
    // extension point for a recipe word, so the team cuts the word out and hands its
    // flags to fantastic's `--headless --port --host` (`webui.rs`).
    let (argv, page) = match fantastic_team::webui::split(&argv) {
        Ok((None, argv)) => (argv, None),
        Ok((Some(w), rest)) => (webui_argv(&w, rest), Some(w)),
        Err(e) => {
            eprintln!("fantastic_team: {e}");
            return ExitCode::from(2);
        }
    };
    let starts = fantastic_tui::starts_kernel(&argv);
    // A folder whose team already runs: its page is the answer, and nothing starts (#548).
    if starts && !joins(&argv) {
        let state = fantastic_tui::state_dir_of(&argv);
        if let Some(said) = state.ok().and_then(|s| fantastic_team::webui::running(&s)) {
            println!("{said}");
            return ExitCode::SUCCESS;
        }
    }
    // The launcher seeds the folder before the kernel starts; fantastic never seeds.
    if starts {
        if let Err(e) = fantastic_tui::state_dir_of(&argv).and_then(|state| {
            fantastic_team::hydrate::seed_at(&state, &work_dir_of(&argv, &state)?)
        }) {
            eprintln!("fantastic_team: init failed: {e}");
            return ExitCode::from(1);
        }
    }
    // The port is known before the boot only when `--port` was given; the page is the main
    // canvas on the canvas page, found by bundle in the seeded state folder (`webui.rs`).
    if let Some(port) = page.as_ref().and_then(|w| w.port) {
        let host = page
            .as_ref()
            .and_then(|w| w.bind.as_deref())
            .unwrap_or(fantastic_web::DEFAULT_HOST);
        match fantastic_tui::state_dir_of(&argv)
            .and_then(|state| fantastic_team::webui::main_page(&state, host, port))
            .and_then(|url| fantastic_team::webui::listens(host, port).map(|()| url))
        {
            Ok(url) => println!("the team page: {url}"),
            Err(e) => eprintln!("fantastic_team: the team page: {e}"),
        }
    }
    // Everything else is fantastic's own command line, parsed by fantastic.
    let extras: &[fantastic_tui::Extra] = &[register_team];
    match fantastic_tui::main_with(argv, extras, &[fantastic_team::AI_README]) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("fantastic_team: {e}");
            ExitCode::from(1)
        }
    }
}

/// True when `argv` joins the team that runs in its folder instead of starting one: `mcp` attaches
/// its client, and the bare command (`--statedir` only finds the folder) its terminal, as
/// fantastic does (its `changes_a_running_kernel`, which it does not export).
fn joins(argv: &[String]) -> bool {
    argv.first().is_some_and(|a| a == "mcp") || argv.chunks(2).all(|c| c[0] == "--statedir")
}

/// The work folder fantastic runs `argv` in: `--workdir`, else the one the root record in
/// `state` keeps, else the current folder (its `Paths::resolve`, which it does not export).
fn work_dir_of(argv: &[String], state: &Path) -> Result<PathBuf, String> {
    // what follows `run` is the command it starts
    let own = argv.split(|a| a == "run").next().unwrap_or_default();
    let given = own
        .iter()
        .rposition(|a| a == "--workdir")
        .and_then(|i| own.get(i + 1).cloned());
    let recorded = || {
        let raw = std::fs::read_to_string(state.join(persistence::RECORD_FILE)).ok()?;
        let root = persistence::parse_record(&raw)?;
        let dir = root.get("workdir")?.as_str()?;
        (!dir.is_empty()).then(|| dir.to_string())
    };
    match given.or_else(recorded) {
        Some(dir) => std::path::absolute(dir),
        None => std::env::current_dir(),
    }
    .map_err(|e| fantastic_team::text("no_work_dir", &[("e", &e.to_string())]))
}

/// The argv fantastic parses for `webui`: the rest of the command line (`split` put
/// `--headless` in it) with the word's `--port` and `--host`.
fn webui_argv(w: &fantastic_team::webui::WebUi, mut rest: Vec<String>) -> Vec<String> {
    if let Some(port) = w.port {
        rest.extend(["--port".to_string(), port.to_string()]);
    }
    if let Some(bind) = &w.bind {
        rest.extend(["--host".to_string(), bind.clone()]);
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::{joins, webui_argv, work_dir_of};
    use fantastic_team::webui::WebUi;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn webui_maps_its_flags_to_headless_port_and_host() {
        let w = WebUi {
            port: Some(7000),
            bind: Some("0.0.0.0".into()),
        };
        assert_eq!(
            webui_argv(&w, v(&["--headless"])),
            v(&["--headless", "--port", "7000", "--host", "0.0.0.0"])
        );
    }

    #[test]
    fn the_work_folder_is_the_flags_then_the_recorded_then_the_current() {
        let state = tempfile::TempDir::new().unwrap();
        let state = state.path().join(".fantastic");
        std::fs::create_dir_all(&state).unwrap();
        let dir = state.display().to_string();
        let given = |more: &[&str]| {
            let argv = [v(&["--headless", "--statedir", &dir]), v(more)].concat();
            work_dir_of(&argv, &state).unwrap()
        };
        let abs = |p: &str| std::path::absolute(p).unwrap();
        // the state folder's own place says nothing of the work folder
        assert_eq!(given(&[]), std::env::current_dir().unwrap());
        assert_eq!(given(&["--workdir", "/w"]), abs("/w"));
        // the command `run` starts has flags of its own
        assert_eq!(
            given(&["--workdir", "/w", "run", "x", "--workdir", "/other"]),
            abs("/w")
        );
        std::fs::write(state.join("agent.yaml"), "id: root\nworkdir: /recorded\n").unwrap();
        assert_eq!(given(&[]), abs("/recorded"));
        assert_eq!(given(&["--workdir", "/w"]), abs("/w"));
    }

    #[test]
    fn webui_without_flags_adds_no_port_or_host() {
        assert_eq!(
            webui_argv(&WebUi::default(), v(&["--headless"])),
            v(&["--headless"])
        );
    }

    /// #548: only a word that would start a team is answered with the running one's page.
    #[test]
    fn mcp_and_the_bare_command_join_a_running_team() {
        for argv in [
            &[] as &[&str],
            &["--statedir", "/s"],
            &["mcp"],
            &["mcp", "--workdir", "/w"],
        ] {
            assert!(joins(&v(argv)), "{argv:?}");
        }
        for argv in [
            &["--headless"][..],
            &["--headless", "--port", "8123"],
            &["canvas"],
            &["run", "htop"],
            &["--statedir", "/s", "--headless"],
            &["--workdir", "/w"],
        ] {
            assert!(!joins(&v(argv)), "{argv:?}");
        }
    }

    #[test]
    fn ai_readme_names_fantastic_s_command_line() {
        let text = fantastic_team::AI_README;
        for word in ["canvas", "webui", "--port", "--headless", "mcp", "send"] {
            assert!(text.contains(word), "missing {word}");
        }
    }

    #[test]
    fn a_work_folder_that_names_nothing_is_the_next_one_or_a_refusal() {
        let state = tempfile::TempDir::new().unwrap();
        let state = state.path();
        let here = std::env::current_dir().unwrap();
        // the flag without its folder names none
        assert_eq!(
            work_dir_of(&v(&["--headless", "--workdir"]), state).unwrap(),
            here
        );
        // a root record with an empty folder, or one that is no record
        for text in ["id: root\nworkdir: ''\n", "- no\n- record\n"] {
            std::fs::write(state.join("agent.yaml"), text).unwrap();
            assert_eq!(work_dir_of(&v(&["--headless"]), state).unwrap(), here);
        }
        let e = work_dir_of(&v(&["--headless", "--workdir", ""]), state).unwrap_err();
        assert!(e.starts_with("no working directory: "), "{e}");
    }
}
