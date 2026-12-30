//! Packaging config checks for the desktop app (`app/tauri.conf.json`).

use std::path::PathBuf;

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("app")
}

fn load_conf() -> serde_json::Value {
    let path = app_dir().join("tauri.conf.json");
    let text = std::fs::read_to_string(&path).expect("read app/tauri.conf.json");
    serde_json::from_str(&text).expect("tauri.conf.json parses as JSON")
}

#[test]
fn tauri_conf_parses_and_names_the_team_app() {
    let conf = load_conf();
    assert_eq!(conf["productName"], "Fantastic Team");
    assert_eq!(conf["identifier"], "com.aisixteen.team");
}

#[test]
fn bundle_targets_cover_three_desktop_platforms() {
    let conf = load_conf();
    let targets: Vec<String> = conf["bundle"]["targets"]
        .as_array()
        .expect("bundle.targets is an array")
        .iter()
        .map(|t| t.as_str().unwrap_or_default().to_string())
        .collect();
    for required in ["app", "dmg", "msi", "nsis", "deb"] {
        assert!(
            targets.iter().any(|t| t == required),
            "bundle target missing: {required} (targets: {targets:?})"
        );
    }
    assert!(
        !targets.iter().any(|t| t.eq_ignore_ascii_case("appimage")),
        "appimage must not be a target: {targets:?}"
    );
}

#[test]
fn bundle_targets_drop_appimage() {
    let conf = load_conf();
    let targets: Vec<String> = conf["bundle"]["targets"]
        .as_array()
        .expect("bundle.targets is an array")
        .iter()
        .map(|t| t.as_str().unwrap_or_default().to_lowercase())
        .collect();
    assert!(!targets.iter().any(|t| t == "appimage"), "{targets:?}");
    for t in &targets {
        assert!(
            ["app", "dmg", "msi", "nsis", "deb"].contains(&t.as_str()),
            "unexpected bundle target {t:?}"
        );
    }
}

#[test]
fn descriptions_describe_the_agent_tree_app() {
    let conf = load_conf();
    let short = conf["bundle"]["shortDescription"].as_str().unwrap_or("");
    let long = conf["bundle"]["longDescription"].as_str().unwrap_or("");
    assert!(!short.is_empty() && !long.is_empty());
    for d in [short, long] {
        let d = d.to_lowercase();
        assert!(!d.contains("every folder"), "{d}");
        assert!(!d.contains("live canvas for"), "{d}");
    }
    assert!(long.to_lowercase().contains("agent"), "{long}");
}

/// The CSP as directive -> sources.
fn csp() -> std::collections::BTreeMap<String, Vec<String>> {
    let conf = load_conf();
    let text = conf["app"]["security"]["csp"]
        .as_str()
        .expect("a csp string");
    text.split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut it = d.split_whitespace();
            let name = it.next().unwrap().to_string();
            (name, it.map(str::to_string).collect())
        })
        .collect()
}

#[test]
fn csp_stays_limited_to_the_one_port() {
    let conf = load_conf();
    let dist = conf["build"]["frontendDist"].as_str().unwrap();
    let port = dist.rsplit(':').next().unwrap();
    let csp = csp();
    assert_eq!(
        csp["connect-src"],
        [
            "'self'".to_string(),
            format!("http://127.0.0.1:{port}"),
            format!("ws://127.0.0.1:{port}")
        ]
    );
    for s in csp.values().flatten() {
        assert!(s != "*" && !s.contains("localhost"), "{s}");
        if s.contains("://") {
            assert!(s.ends_with(&format!("127.0.0.1:{port}")), "other port {s}");
        }
    }
    assert!(!csp.contains_key("script-src"));
    assert!(!csp.contains_key("frame-src"));
}

#[test]
fn every_listed_icon_exists() {
    let conf = load_conf();
    let icons = conf["bundle"]["icon"]
        .as_array()
        .expect("bundle.icon is an array");
    assert!(!icons.is_empty(), "no icons listed");
    for icon in icons {
        let rel = icon.as_str().expect("icon entry is a string");
        let path = app_dir().join(rel);
        assert!(path.is_file(), "listed icon missing: {}", path.display());
    }
}

#[test]
fn no_signing_identity_is_committed() {
    let text = std::fs::read_to_string(app_dir().join("tauri.conf.json")).expect("read conf");
    for key in [
        "signingIdentity",
        "certificateThumbprint",
        "providerShortName",
    ] {
        assert!(!text.contains(key), "signing key committed: {key}");
    }
    for marker in ["APPLE_", "password"] {
        assert!(
            !text.contains(marker),
            "secret-like marker committed: {marker}"
        );
    }
}

/// The Xcode project is made anew from `app/buildconfig/project.yml` and ignored by git: that file
/// names no team, no identity and no profile, and it describes the app `tauri.conf.json` packs.
#[test]
fn the_xcode_recipe_names_no_team_and_the_same_app() {
    let recipe = std::fs::read_to_string(app_dir().join("buildconfig/project.yml")).expect("read");
    for key in [
        "DEVELOPMENT_TEAM",
        "DevelopmentTeam",
        "PROVISIONING_PROFILE",
        "Developer ID",
        "Apple Development",
    ] {
        assert!(!recipe.contains(key), "signing data in the recipe: {key}");
    }
    let has = |line: &str| recipe.lines().any(|l| l.trim() == line);
    assert!(has("CODE_SIGN_IDENTITY: \"-\""), "no person's identity");
    let conf = load_conf();
    let text = |v: &serde_json::Value| v.as_str().expect("a string").to_string();
    for (key, value) in [
        ("PRODUCT_BUNDLE_IDENTIFIER", text(&conf["identifier"])),
        ("PRODUCT_NAME", text(&conf["productName"])),
        (
            "deploymentTarget",
            format!(
                "{:?}",
                text(&conf["bundle"]["macOS"]["minimumSystemVersion"])
            ),
        ),
    ] {
        assert!(has(&format!("{key}: {value}")), "{key} is not {value}");
    }
    let ignored = std::fs::read_to_string(app_dir().join("../.gitignore")).expect("read");
    for line in [
        "/app/buildconfig/*",
        "!/app/buildconfig/project.yml",
        "*.xcodeproj/",
        "*.xcconfig",
        "xcuserdata/",
    ] {
        assert!(ignored.lines().any(|l| l == line), "not ignored: {line}");
    }
}

#[test]
fn the_window_loads_a_loopback_url() {
    let conf = load_conf();
    let windows = conf["app"]["windows"]
        .as_array()
        .expect("app.windows is an array");
    assert!(!windows.is_empty(), "no window declared");
    for window in windows {
        let url = window["url"].as_str().expect("window url is a string");
        let host_ok = url.starts_with("http://127.0.0.1") || url.starts_with("http://localhost");
        assert!(host_ok, "window url is not loopback: {url}");
    }
}

#[test]
fn window_url_and_frontend_dist_name_the_same_origin() {
    let conf = load_conf();
    let dist = conf["build"]["frontendDist"]
        .as_str()
        .expect("build.frontendDist is a string");
    let url = conf["app"]["windows"][0]["url"]
        .as_str()
        .expect("window url is a string");
    assert_eq!(dist, url, "window url and frontendDist must match");
}

/// The window shows the base canvas page (checked by the owner on the Mac, 2026-12-07: the page draws
/// under this policy), so the policy stays as it is: no `unsafe-inline`, one port.
#[test]
fn csp_has_no_unsafe_inline_and_one_port() {
    let conf = load_conf();
    let csp = conf["app"]["security"]["csp"]
        .as_str()
        .expect("app.security.csp is a string");
    assert!(
        !csp.contains("unsafe-inline"),
        "CSP allows unsafe-inline: {csp}"
    );
    assert!(!csp.contains(":*"), "CSP has a wildcard port: {csp}");
    let dist = conf["build"]["frontendDist"]
        .as_str()
        .expect("build.frontendDist is a string");
    let port = dist.rsplit(':').next().expect("frontendDist has a port");
    let expected = format!("connect-src 'self' http://127.0.0.1:{port} ws://127.0.0.1:{port}");
    assert!(
        csp.contains(&expected),
        "connect-src is not limited to the frontendDist port {port}: {csp}"
    );
}

fn team_app_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("app")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn tauri_feature_is_optional_and_pinned() {
    let toml = team_app_file("Cargo.toml");
    let features = toml
        .split("[features]")
        .nth(1)
        .expect("team_app has a [features] table");
    let features = features.split("\n[").next().unwrap_or_default();
    assert!(
        features
            .lines()
            .any(|l| l.trim_start().starts_with("tauri = [")),
        "no `tauri = [` feature: {features}"
    );
    for line in toml
        .lines()
        .filter(|l| l.trim_start().starts_with("default ="))
    {
        assert!(
            !line.contains("tauri"),
            "tauri is a default feature: {line}"
        );
    }
    let dep = toml
        .lines()
        .find(|l| l.trim_start().starts_with("tauri = {"))
        .expect("a tauri dependency line");
    assert!(
        dep.contains("\"=2.12.1\""),
        "tauri not pinned to =2.12.1: {dep}"
    );
    assert!(dep.contains("optional = true"), "tauri not optional: {dep}");
    let build = toml
        .lines()
        .find(|l| l.trim_start().starts_with("tauri-build = {"))
        .expect("a tauri-build dependency line");
    assert!(
        build.contains("\"=2.7.1\""),
        "tauri-build not pinned to =2.7.1: {build}"
    );
    assert!(
        build.contains("optional = true"),
        "tauri-build not optional: {build}"
    );
}

#[test]
fn team_app_without_feature_has_no_tauri_code_path() {
    let lib = team_app_file("src/lib.rs");
    assert!(
        !lib.contains("tauri::"),
        "lib.rs names tauri:: outside a cfg"
    );
    for rel in ["src/main.rs", "src/window.rs"] {
        let text = team_app_file(rel);
        let marker = text
            .find("#[cfg(feature = \"tauri\")]")
            .unwrap_or_else(|| panic!("{rel} has no #[cfg(feature = \"tauri\")]"));
        for word in ["tauri::", "tauri_build"] {
            if let Some(i) = text.find(word) {
                assert!(i > marker, "{rel} names {word} before the tauri cfg");
            }
        }
    }
}

fn repo_file(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The value of `key = "..."` on its own line in a TOML text.
fn toml_string(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let rest = l.trim_start().strip_prefix(key)?.trim_start();
        let rest = rest.strip_prefix('=')?.trim();
        Some(rest.split('"').nth(1)?.to_string())
    })
}

/// The Tauri CLI takes the app crate from the folder that holds tauri.conf.json: its
/// `Cargo.toml` must sit there, and name the bundled binary as its default-run (the binary's
/// name differs from the package name).
#[test]
fn tauri_conf_sits_beside_the_app_crate_manifest() {
    assert!(app_dir().join("Cargo.toml").is_file(), "no app/Cargo.toml");
    let toml = team_app_file("Cargo.toml");
    assert_eq!(
        toml_string(&toml, "name").as_deref(),
        Some("fantastic-team-app")
    );
    let bin = toml
        .split("[[bin]]")
        .nth(1)
        .and_then(|b| toml_string(b, "name"))
        .expect("app/Cargo.toml has a [[bin]] name");
    assert_eq!(bin, "fantastic_team_app");
    assert_eq!(toml_string(&toml, "default-run"), Some(bin));
    let build = team_app_file("build.rs");
    assert!(
        !build.contains("config_path"),
        "build.rs must read the tauri.conf.json beside it"
    );
    let window = team_app_file("src/window.rs");
    assert!(
        window.contains("tauri::generate_context!()"),
        "the window must read the tauri.conf.json beside it"
    );
    let root = repo_file("Cargo.toml");
    assert!(root.contains("\"app\""), "app is not a workspace member");
}

fn bundle_fragment() -> serde_json::Value {
    let text = std::fs::read_to_string(app_dir().join("tauri.bundle.json"))
        .expect("read app/tauri.bundle.json");
    serde_json::from_str(&text).expect("tauri.bundle.json parses as JSON")
}

/// The fragment `scripts/bundle.sh` merges at bundle time adds the headless CLI beside the app
/// (the installers ship both, #377; the app never starts it), and nothing else. The main config has no `externalBin`, so a plain
/// `cargo build --features tauri` needs no staged binary.
#[test]
fn bundle_fragment_adds_only_the_headless_sidecar() {
    let frag = bundle_fragment();
    let top: Vec<&String> = frag.as_object().expect("an object").keys().collect();
    assert_eq!(top, ["bundle"]);
    let bundle: Vec<&String> = frag["bundle"]
        .as_object()
        .expect("an object")
        .keys()
        .collect();
    assert_eq!(bundle, ["externalBin"]);
    let team = repo_file("crates/team/Cargo.toml");
    let headless = team
        .split("[[bin]]")
        .nth(1)
        .and_then(|b| toml_string(b, "name"))
        .expect("crates/team has a [[bin]] name");
    assert_eq!(
        frag["bundle"]["externalBin"],
        serde_json::json!([format!("binaries/{headless}")])
    );
    assert!(load_conf()["bundle"].get("externalBin").is_none());
    assert!(
        load_conf().get("version").is_none(),
        "the scripts pass the version"
    );
}

/// Each bundle target belongs to one desktop OS, and `scripts/app-env.sh` asks the bundler for
/// exactly the targets the config lists: app and dmg on macOS, msi and nsis on Windows, deb on
/// Linux.
#[test]
fn every_bundle_target_belongs_to_one_os_in_the_scripts() {
    let env = repo_file("scripts/app-env.sh");
    let per_os = |triple: &str| -> Vec<String> {
        let line = env
            .lines()
            .find(|l| l.trim_start().starts_with(triple))
            .unwrap_or_else(|| panic!("app-env.sh has no case for {triple}"));
        let list = line
            .split("BUNDLES=")
            .nth(1)
            .unwrap_or_else(|| panic!("no BUNDLES on {line}"));
        let list = list.split(';').next().unwrap().trim();
        list.split(',').map(str::to_string).collect()
    };
    let mac = per_os("*-apple-darwin)");
    let win = per_os("*-pc-windows-msvc)");
    let linux = per_os("*-unknown-linux-gnu)");
    assert_eq!(mac, ["app", "dmg"]);
    assert_eq!(win, ["msi", "nsis"]);
    assert_eq!(linux, ["deb"]);
    let mut from_scripts: Vec<String> = mac.into_iter().chain(win).chain(linux).collect();
    from_scripts.sort();
    let mut from_conf: Vec<String> = load_conf()["bundle"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    from_conf.sort();
    assert_eq!(from_scripts, from_conf);
}

/// WiX (the msi) takes only a numeric `major.minor.patch` version, at most 255.255.65535.
#[test]
fn the_workspace_version_fits_the_msi() {
    let v = toml_string(&repo_file("Cargo.toml"), "version").expect("a workspace version");
    let parts: Vec<u32> = v
        .split('.')
        .map(|p| p.parse().unwrap_or_else(|_| panic!("not numeric: {v}")))
        .collect();
    assert_eq!(parts.len(), 3, "{v}");
    assert!(
        parts[0] <= 255 && parts[1] <= 255 && parts[2] <= 65535,
        "{v}"
    );
}

/// The build outputs of the scripts stay out of git: the staged sidecar, tauri-build's schemas
/// and dist/.
#[test]
fn build_outputs_are_ignored() {
    let ignore = repo_file(".gitignore");
    for line in ["/app/binaries/", "/app/gen/", "/dist/"] {
        assert!(
            ignore.lines().any(|l| l == line),
            "{line} not in .gitignore"
        );
    }
}

/// The macOS bundle keeps the minimum system version and hardened runtime fantastic's app
/// ships with; Windows installs per user; nothing names a signing identity (the maintainer signs
/// on his laptop).
#[test]
fn per_os_bundle_settings_match_fantastic() {
    let b = &load_conf()["bundle"];
    assert_eq!(b["macOS"]["minimumSystemVersion"], "14.0");
    assert_eq!(b["macOS"]["hardenedRuntime"], true);
    assert_eq!(b["windows"]["nsis"]["installMode"], "currentUser");
    assert!(b["macOS"].get("signingIdentity").is_none());
    assert!(b["windows"].get("certificateThumbprint").is_none());
    let frag = std::fs::read_to_string(app_dir().join("tauri.bundle.json")).unwrap();
    for key in ["signingIdentity", "certificateThumbprint", "signCommand"] {
        assert!(!frag.contains(key), "{key} in tauri.bundle.json");
    }
}
