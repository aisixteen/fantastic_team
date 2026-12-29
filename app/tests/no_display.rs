//! THE WINDOW APP ON A MACHINE WITH NO DISPLAY (#212): it says what is missing and exits 1 before
//! anything starts, instead of a crash inside the window toolkit with a team left behind. Needs the
//! window build, no screen: `cargo test -p fantastic-team-app --features tauri --test no_display`.
#![cfg(all(target_os = "linux", feature = "tauri"))]

use std::process::{Command, Stdio};

#[test]
fn without_a_display_the_app_says_so_and_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let team = dir.path().join("team");
    std::fs::create_dir_all(&team).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_fantastic_team_app"))
        .arg("--dir")
        .arg(&team)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(
        said.contains("fantastic-team-app: no display: set DISPLAY or WAYLAND_DISPLAY"),
        "{said}"
    );
    assert!(
        std::fs::read_dir(&team).unwrap().next().is_none(),
        "no team was seeded in the folder"
    );
}
