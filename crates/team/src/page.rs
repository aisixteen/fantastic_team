//! The page agent (`team_page.tools`): the team page (`web/team.html`, the whole web
//! UI) served by the `web` host on `--port`, the way the canvas page is. The host's
//! `GET /<id>/file/<path>` route pipes any agent that answers `read_stream`, so
//! `index.html` is the team page with a small shim that gives it the `fantastic.send` and
//! `fantastic.watch` calls over the team's `web_ws` leg. Read-only.

use std::sync::Arc;

use async_trait::async_trait;
use fantastic_kernel::bundle::{BundleError, Handler, Reply};
use fantastic_kernel::{AgentId, Kernel};
use serde_json::{json, Value};

/// The handler module this bundle registers under.
pub const HANDLER_MODULE: &str = "team_page.tools";

/// The team page: the whole web UI (agent tree, agent views), served on `--port`.
pub const HTML: &str = include_str!("../web/team.html");
/// The page agent's id, under the `web` host.
pub const PAGE_ID: &str = "team_page";
/// The web_ws leg's id, under the `web` host; the page's shim connects to `/team_ws/ws`.
pub const WS_ID: &str = "team_ws";
/// The host's id.
pub const WEB_ID: &str = "web";
/// The page's path under the host.
pub const PAGE_PATH: &str = "/team_page/file/index.html";

const SHIM: &str = include_str!("../web/page_shim.js");
/// INTERIM (fantastic removed  and  at e18f6f0a, with the
/// thin canvas client; the owner decides how the team page gets them): the files as base last shipped them.
pub const VIEW_RELAY_JS: &str = include_str!("../web/view_relay.js");
/// INTERIM, see [`VIEW_RELAY_JS`].
pub const VIEW_SKINS: [(&str, &str); 2] = [
    ("light", include_str!("../web/view_skin_light.css")),
    ("dark", include_str!("../web/view_skin_dark.css")),
];

const ICON: &str = include_str!("../web/icon.svg");

/// The files the page serves, in order. Everything the page loads is one of these.
pub const FILES: [&str; 6] = [
    "index.html",
    "page.css",
    "shim.js",
    "page.js",
    "view_relay.js",
    "icon.svg",
];

/// What the bundle is for: its one short man text; how to call it is rendered from its
/// declared verbs (`docs`, `reflect`).
const MAN: &str = "The team page's files, served read-only: the page, its stylesheet and scripts embedded in the binary, streamed to the web host's file route.";

pub mod record;
pub mod verbs;

/// What a `team_page` record's `verbs` field carries so the web host serves it: the
/// `read_stream` verb as it is declared (its argument schema).
#[must_use]
pub fn read_stream_declared() -> Value {
    let verb = verbs::VERBS
        .iter()
        .find(|v| v.name == "read_stream")
        .expect("read_stream is declared");
    json!({"read_stream": verb.schema()})
}

/// Cut the first `<tag>...</tag>` body out of `html`; the html gets `replacement` in its place.
fn cut(html: &str, open: &str, close: &str, replacement: &str) -> (String, String) {
    let start = html.find(open).expect("page has the tag");
    let body_at = start + open.len();
    let end = body_at + html[body_at..].find(close).expect("page closes the tag");
    let body = html[body_at..end].to_string();
    let out = format!(
        "{}{}{}",
        &html[..start],
        replacement,
        &html[end + close.len()..]
    );
    (out, body)
}

/// The team html cut into the page, its stylesheet and its script, so the page
/// has no inline style or script (the app's CSP allows `'self'` only).
fn split_page(html: &str) -> (String, String, String) {
    let (html, css) = cut(
        html,
        "<style>",
        "</style>",
        "<link rel=\"stylesheet\" href=\"page.css\">",
    );
    let (html, js) = cut(
        &html,
        "<script>",
        "</script>",
        "<script src=\"page.js\"></script>",
    );
    (html, css, js)
}

/// The page served as `index.html`: the team html with the shim script in its head.
pub fn index_html() -> String {
    split_page(HTML)
        .0
        .replacen("</head>", "<script src=\"shim.js\"></script>\n</head>", 1)
}

/// The base's view skin `name` (`VIEW_SKINS`): its `:root { … }` token block.
fn skin(name: &str) -> &'static str {
    VIEW_SKINS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, css)| *css)
        .expect("the base ships the light and dark view skins")
}

/// The page's sheet: the light skin, the dark one under the viewer's dark colour scheme, then the
/// page's own rules on them (fantastic#698).
pub fn page_css() -> String {
    format!(
        "{}@media (prefers-color-scheme: dark) {{\n{}}}\n{}",
        skin("light"),
        skin("dark"),
        split_page(HTML).1
    )
}

/// The page's script: the two skins it passes to the views it mounts (`VIEW_SKINS`), then its own.
pub fn page_js() -> String {
    let skins = json!({"light": skin("light"), "dark": skin("dark")});
    format!("var VIEW_SKINS = {skins};\n{}", split_page(HTML).2)
}

/// The bytes of one served file, or `None` for a path the page does not serve.
pub fn file_bytes(path: &str) -> Option<Vec<u8>> {
    Some(
        match path {
            "index.html" => index_html(),
            "page.css" => page_css(),
            "shim.js" => SHIM.to_string(),
            "page.js" => page_js(),
            "view_relay.js" => VIEW_RELAY_JS.to_string(),
            "icon.svg" => ICON.to_string(),
            _ => return None,
        }
        .into_bytes(),
    )
}

fn read_stream(a: &verbs::ReadStream) -> (Value, Option<Vec<u8>>) {
    let path = a.path.trim_start_matches('/');
    let Some(bytes) = file_bytes(path) else {
        return (
            json!({"error": format!("team_page: no file {path:?} — this page serves {FILES:?}"),
                "reason": "not_found"}),
            None,
        );
    };
    let size = bytes.len() as u64;
    let offset = a.offset.min(size);
    let length = a.length.unwrap_or(size - offset);
    let end = offset.saturating_add(length).min(size);
    (
        json!({"path": path, "offset": offset, "next_offset": end, "eof": end >= size, "size": size}),
        Some(bytes[offset as usize..end as usize].to_vec()),
    )
}

/// The bundle. Stateless: the page is in the binary.
#[derive(Default)]
pub struct PageBundle;

#[async_trait]
impl Handler for PageBundle {
    type Call = verbs::Call;

    fn name(&self) -> &str {
        "team_page"
    }

    fn man(&self) -> &'static str {
        MAN
    }

    fn verbs(&self) -> &'static [fantastic_kernel::Verb] {
        verbs::VERBS
    }

    fn dynamic_verbs(&self, agent: &fantastic_kernel::Agent) -> Vec<fantastic_kernel::DynVerb> {
        verbs::dynamic_verbs(agent)
    }

    fn record(&self) -> &'static fantastic_kernel::RecordDecl {
        &record::RECORD
    }

    async fn handle(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        _kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        Ok(Some(match call {
            verbs::Call::Reflect(_) => {
                json!({"id": agent_id.as_str(), "sentence": MAN, "files": FILES})
            }
            verbs::Call::List(_) => json!({"files": FILES}),
            // Text-only callers get the head; the bytes ride a binary reply.
            verbs::Call::ReadStream(a) => read_stream(&a).0,
        }))
    }

    async fn handle_binary(
        &self,
        agent_id: &AgentId,
        call: Self::Call,
        _body: Option<fantastic_kernel::Blob>,
        kernel: &Arc<Kernel>,
    ) -> Result<(Reply, Option<fantastic_kernel::Blob>), BundleError> {
        if let verbs::Call::ReadStream(a) = &call {
            let (head, body) = read_stream(a);
            return Ok((
                Some(head),
                body.map(|b| fantastic_kernel::Blob::key("bytes", b)),
            ));
        }
        Ok((self.handle(agent_id, call, kernel).await?, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rs(path: &str, offset: u64, length: Option<u64>) -> verbs::ReadStream {
        verbs::ReadStream {
            path: path.into(),
            offset,
            length,
        }
    }

    #[test]
    fn index_is_the_team_page_with_the_shim_in_its_head() {
        let html = index_html();
        let shim_at = html.find("<script src=\"shim.js\">").expect("the shim tag");
        let head_end = html.find("</head>").unwrap();
        assert!(shim_at < head_end);
        let shim = String::from_utf8(file_bytes("shim.js").unwrap()).unwrap();
        assert!(shim.contains("window.fantastic = {"));
        assert!(html.contains("id=\"col-left\"") && html.contains("id=\"col-right\""));
        assert!(!html.contains("innerHTML"));
    }

    /// The left cell is the base's sidebar view, not a column of the team's own: the page asks the
    /// `sidebar` agent for its view and mounts it through the base relay, and it holds no tree markup or rows of its own.
    #[test]
    fn the_left_cell_mounts_the_base_sidebar_view() {
        let (_, _, js) = split_page(HTML);
        assert!(js.contains("'sidebar'") && js.contains("type: 'reflect'"));
        assert!(js.contains("import('./view_relay.js')") && js.contains("mountView"));
        assert!(js.contains("hearSidebar") && js.contains("pageStore"));
        assert!(!js.contains("localStorage"));
        // the relay is the base's module: the page has no panel, gate or iframe code of its own
        assert!(!js.contains("createElement('iframe')") && !js.contains("postMessage"));
        assert!(!HTML.contains("role=\"tree"));
    }

    /// The right cell draws the view of the agent picked in the sidebar through the SAME base relay
    /// (`mountView`): the page asks the agent for its `reflect` and has no chat or relay code of its own.
    #[test]
    fn the_right_cell_mounts_the_picked_agents_view_through_the_base_relay() {
        let (_, _, js) = split_page(HTML);
        // the agent's own `reflect` (the leg's grants are the records'); a file row's view agent comes
        // from the files bridge's `open_view`
        assert!(js.contains("send(t, { type: 'reflect' })"));
        assert!(js.contains("selectPath") && js.contains("kind: 'file'"));
        assert_eq!(
            js.matches("mountSkinned(relay, {").count(),
            2,
            "the sidebar and the opened agent"
        );
        assert_eq!(
            js.matches("relay.mountView(").count(),
            1,
            "one mount, with the skin"
        );
        assert!(js.contains("mount: right") && js.contains("calls: v.calls"));
        assert!(!js.contains("history") && !js.contains("'send'") && !js.contains("\"send\""));
    }

    /// A phone shows one panel at a time (the tree, or the opened agent) with a back button; the wide
    /// page keeps two cells; the page has no mock-only parts (viewport row, Packs, role hues).
    #[test]
    fn a_phone_shows_one_panel_and_a_back_button() {
        let (html, css, js) = split_page(HTML);
        assert!(html.contains("id=\"layout\" data-panel=\"tree\""));
        assert!(html.contains("aria-label=\"Back to the team\""));
        assert!(css.contains("@media (max-width: 760px)"));
        assert!(css.contains("#layout[data-panel=\"tree\"] #col-right"));
        assert!(css.contains("#layout[data-panel=\"agent\"] #col-left"));
        assert!(js.contains("panel('agent')") && js.contains("panel('tree')"));
        assert!(js.contains("send('kernel', { type: 'reflect' })"));
    }

    /// THE SKIN (fantastic#698): the page follows the viewer's colour scheme, light or dark, and so do
    /// the views it mounts: each gets the skin's token block, and the new one on a change.
    #[test]
    fn the_page_and_its_views_follow_the_viewers_colour_scheme() {
        let css = page_css();
        assert!(css.starts_with(skin("light")));
        assert!(css.contains(&format!(
            "@media (prefers-color-scheme: dark) {{\n{}}}",
            skin("dark")
        )));
        let js = page_js();
        let first = js.lines().next().unwrap();
        assert!(first.starts_with("var VIEW_SKINS = {") && first.ends_with("};"));
        let skins: Value = serde_json::from_str(
            first
                .trim_start_matches("var VIEW_SKINS = ")
                .trim_end_matches(';'),
        )
        .unwrap();
        assert_eq!(skins["light"], skin("light"));
        assert_eq!(skins["dark"], skin("dark"));
        assert!(js.contains("matchMedia('(prefers-color-scheme: dark)')"));
        assert!(js.contains("opts.skin = skinNow()") && js.contains("v.skin(css)"));
    }

    /// Every view of the team's own agents draws with the base's skin tokens only: no token block
    /// and no literal colour of its own (the page passes the skin, fantastic#698).
    #[test]
    fn the_team_views_draw_with_skin_tokens_only() {
        for (file, html) in [
            (
                "task_registry",
                include_str!("../../task_registry/src/view.html"),
            ),
            (
                "github_connector",
                include_str!("../../github_connector/src/view.html"),
            ),
            (
                "agentic_resources",
                include_str!("../../agentic_resources/src/view.html"),
            ),
            ("cadencer", include_str!("cadencer/view.html")),
            ("components", team_agent_view::COMPONENTS),
        ] {
            let page = team_agent_view::page(html, "a");
            assert!(
                !page.contains(":root{") && !page.contains(":root {"),
                "{file}"
            );
            for name in page
                .split("var(")
                .skip(1)
                .filter_map(|s| s.split([')', ',']).next())
            {
                if name.starts_with("--fc-") {
                    assert!(
                        skin("light").contains(&format!("{name}:")),
                        "{file}: {name}"
                    );
                }
            }
            for decl in page.split("--fc-").skip(1) {
                let rest = decl.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '-');
                assert!(
                    !rest.trim_start().starts_with(':'),
                    "{file} declares --fc-{}",
                    &decl[..decl.len().min(30)]
                );
            }
            assert!(
                !page.contains("rgb(") && !page.contains("rgba(") && !page.contains("hsl("),
                "{file}"
            );
        }
    }

    /// The page writes no colour of its own: its sheet is the shared skin tokens, then rules on them.
    #[test]
    fn the_page_sheet_has_the_shared_tokens_and_no_literal_colour() {
        let (_, own, _) = split_page(HTML);
        assert!(!own.contains("rgb") && !own.contains("hsl") && !own.contains("--fc-text2"));
        // a `#` + 3, 4, 6 or 8 hex digits that ends there is a hex colour (`#back` is an id, `#col-left` too)
        for (i, _) in own.match_indices('#') {
            let run: String = own[i + 1..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            let hex =
                run.chars().all(|c| c.is_ascii_hexdigit()) && [3, 4, 6, 8].contains(&run.len());
            assert!(!hex, "literal colour #{run}");
        }
        assert!(!own.contains(":root"), "tokens come from the shared block");
        let served = String::from_utf8(file_bytes("page.css").unwrap()).unwrap();
        assert_eq!(served, page_css());
        assert_eq!(
            served.matches(":root {").count(),
            2,
            "light, and dark under the media query"
        );
        for name in own
            .split("var(")
            .skip(1)
            .filter_map(|s| s.split([')', ',']).next())
        {
            assert!(skin("light").contains(&format!("{name}:")), "{name}");
        }
    }

    /// A name card for an agent with no view, and the back button's waiting badge, are in the page.
    #[test]
    fn the_page_has_the_name_card_and_the_waiting_badge() {
        let (html, _, js) = split_page(HTML);
        assert!(js.contains("This agent has no view of its own."));
        assert!(js.contains("send('user', { type: 'inquiries' })"));
        assert!(html.contains("id=\"back-badge\""));
    }

    #[test]
    fn read_stream_serves_index_in_chunks_and_refuses_other_paths() {
        let (head, body) = read_stream(&rs("index.html", 0, Some(10)));
        assert_eq!(body.unwrap().len(), 10);
        assert_eq!(head["eof"], json!(false));
        assert_eq!(head["next_offset"], json!(10));
        let (head, body) = read_stream(&rs("/index.html", 10, None));
        assert_eq!(head["eof"], json!(true));
        assert_eq!(
            body.unwrap().len() as u64,
            head["size"].as_u64().unwrap() - 10
        );
        let (head, body) = read_stream(&rs("secret.txt", 0, None));
        assert!(body.is_none());
        assert_eq!(head["reason"], "not_found");
    }

    #[test]
    fn the_shim_speaks_the_ws_frames_and_uses_the_leg_id() {
        for needle in [
            "type: 'call'",
            "type: 'watch'",
            "type: 'unwatch'",
            "'event'",
            "/team_ws/ws",
        ] {
            assert!(SHIM.contains(needle), "{needle}");
        }
        assert!(!SHIM.contains("innerHTML"));
    }

    #[test]
    fn split_page_moves_style_and_script_out() {
        let (html, css, js) = split_page(HTML);
        assert!(!html.contains("<style>") && !html.contains("</style>"));
        assert_eq!(
            html.matches("<link rel=\"stylesheet\" href=\"page.css\">")
                .count(),
            1
        );
        assert_eq!(html.matches("<script src=\"page.js\"></script>").count(), 1);
        assert_eq!(html.matches("<script").count(), 1);
        assert!(!css.is_empty() && !js.is_empty());
        let rebuilt = html
            .replace(
                "<link rel=\"stylesheet\" href=\"page.css\">",
                &format!("<style>{css}</style>"),
            )
            .replace(
                "<script src=\"page.js\"></script>",
                &format!("<script>{js}</script>"),
            );
        assert_eq!(rebuilt, HTML);
    }

    fn whole(path: &str) -> (Value, Vec<u8>) {
        let (head, body) = read_stream(&rs(path, 0, None));
        (head, body.unwrap_or_else(|| panic!("no file {path}")))
    }

    #[test]
    fn read_stream_serves_every_listed_file() {
        for f in [
            "page.css",
            "shim.js",
            "page.js",
            "view_relay.js",
            "icon.svg",
        ] {
            let (head, body) = whole(f);
            assert!(!body.is_empty(), "{f}");
            assert_eq!(head["eof"], json!(true), "{f}");
        }
        let (_, shim) = whole("shim.js");
        assert!(String::from_utf8(shim)
            .unwrap()
            .contains("window.fantastic = {"));
    }

    #[tokio::test]
    async fn list_and_reflect_name_all_files() {
        let kernel = Arc::new(Kernel::new());
        let id = AgentId::from(PAGE_ID);
        for verb in ["list", "reflect"] {
            use fantastic_kernel::verbs::Parse;
            let call = <verbs::Call as Parse>::parse(PAGE_ID, &json!({"type": verb}), &[]).unwrap();
            let r = PageBundle
                .handle(&id, call, &kernel)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(r["files"], json!(FILES), "{verb}");
        }
    }

    /// The relay is the base's one module, served as it is (no copy in the team).
    #[test]
    fn the_view_relay_is_the_base_module_served_as_is() {
        let served = file_bytes("view_relay.js").unwrap();
        assert_eq!(served, VIEW_RELAY_JS.as_bytes());
        assert!(VIEW_RELAY_JS.contains("export function mountView"));
        assert!(FILES.contains(&"view_relay.js"));
    }
}
