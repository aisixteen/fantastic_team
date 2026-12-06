//! The page agent (`team_page.tools`): the team page (`web/team.html`, the whole web
//! UI) served by the `web` host on `--port`, the way the canvas page is. The host's
//! `GET /<id>/file/<path>` route pipes any agent that answers `read_stream`, so
//! `index.html` is the team page: it imports the base thin client (`client.min.js`, the canvas
//! page's own file) and mounts agents' renderers over the team's `web_ws` leg. The page agent
//! answers the client's `web_call renderer {id}` with the renderer of agent `id`
//! ([`fantastic_tui::renderer_of`]), the way a canvas does for the agents under it.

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

const ICON: &str = include_str!("../web/icon.svg");

/// The files the page serves, in order. Everything the page loads is one of these.
pub const FILES: [&str; 4] = ["index.html", "page.css", "page.js", "icon.svg"];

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
        "<script type=\"module\">",
        "</script>",
        "<script type=\"module\" src=\"page.js\"></script>",
    );
    (html, css, js)
}

/// The page served as `index.html`: the team html with its style and script moved out.
pub fn index_html() -> String {
    split_page(HTML).0
}

/// The page's sheet: its own rules (its tokens, its two cells).
pub fn page_css() -> String {
    split_page(HTML).1
}

/// The page's script: an ES module that imports the base thin client.
pub fn page_js() -> String {
    split_page(HTML).2
}

/// The bytes of one served file, or `None` for a path the page does not serve.
pub fn file_bytes(path: &str) -> Option<Vec<u8>> {
    Some(
        match path {
            "index.html" => index_html(),
            "page.css" => page_css(),
            "page.js" => page_js(),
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

/// The page client's one call to its host: `renderer {id}` answers `{id, source}`, the renderer
/// of agent `id` (its bundle's, [`fantastic_tui::renderer_of`]; `source: null` when it has none).
async fn web_call(w: verbs::WebCall, kernel: &Arc<Kernel>) -> Value {
    let ty = w.payload.r#type;
    if ty != "renderer" {
        return fantastic_kernel::declared::web::unknown_web(PAGE_ID, &ty, &["renderer"]);
    }
    let Some(id) = w.payload.rest.get("id").and_then(Value::as_str).map(str::to_string) else {
        return json!({"error": "team_page web_call renderer: needs an `id`", "reason": "bad_arg"});
    };
    let k = Arc::clone(kernel);
    let want = id.clone();
    // a py_agent's renderer is a file: read off the async runtime
    let source = tokio::task::spawn_blocking(move || fantastic_tui::renderer_of(&k, &want))
        .await
        .ok()
        .flatten();
    json!({"id": id, "source": source})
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
        kernel: &Arc<Kernel>,
    ) -> Result<Reply, BundleError> {
        Ok(Some(match call {
            verbs::Call::Reflect(_) => {
                json!({"id": agent_id.as_str(), "sentence": MAN, "files": FILES})
            }
            verbs::Call::List(_) => json!({"files": FILES}),
            verbs::Call::WebCall(w) => web_call(w, kernel).await,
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
    fn the_page_imports_the_base_thin_client_and_mounts_renderers() {
        let (html, css, js) = split_page(HTML);
        assert!(html.contains("id=\"col-left\"") && html.contains("id=\"col-right\""));
        assert!(!html.contains("innerHTML") && !js.contains("innerHTML"));
        // the base's own client file, the stock `sidebar` renderer on the left, the opened agent's on the right
        assert!(js.contains("from '/canvas_page/file/client.min.js'"));
        assert!(js.contains("mountRenderer(") && js.contains("renderers.mount('sidebar'"));
        assert!(js.contains("/team_ws/ws"));
        // no relay, skin copy, iframe or inline view of its own
        assert!(!js.contains("iframe") && !js.contains("postMessage") && !js.contains("mountView"));
        assert!(!css.contains("iframe"));
        assert!(!HTML.contains("role=\"tree"));
    }

    /// The tokens the base's renderers read are the viewer's system colours: no palette of the page's own.
    #[test]
    fn the_page_tokens_are_the_viewers_system_colours() {
        let css = page_css();
        assert!(css.contains("color-scheme: light dark"));
        assert!(!css.contains("rgb(237") && !css.contains("#ededed"));
        for t in ["--fc-color-text-bright", "--fc-color-surface-raised", "--fc-color-accent-base", "--fc-font-family-mono", "--fc-radius-panel"] {
            assert!(css.contains(&format!("{t}:")), "{t}");
        }
    }

    /// A phone shows one panel at a time (the tree, or the opened agent) with a back button.
    #[test]
    fn a_phone_shows_one_panel_and_a_back_button() {
        let (html, css, js) = split_page(HTML);
        assert!(html.contains("id=\"layout\" data-panel=\"tree\""));
        assert!(html.contains("aria-label=\"Back to the team\""));
        assert!(css.contains("@media (max-width: 760px)"));
        assert!(css.contains("#layout[data-panel=\"tree\"] #col-right"));
        assert!(js.contains("panel('agent')") && js.contains("panel('tree')"));
    }

    #[test]
    fn read_stream_serves_index_in_chunks_and_refuses_other_paths() {
        let (head, body) = read_stream(&rs("index.html", 0, Some(10)));
        assert_eq!(body.unwrap().len(), 10);
        assert_eq!(head["eof"], json!(false));
        assert_eq!(head["next_offset"], json!(10));
        let (head, body) = read_stream(&rs("/index.html", 10, None));
        assert_eq!(head["eof"], json!(true));
        assert_eq!(body.unwrap().len() as u64, head["size"].as_u64().unwrap() - 10);
        let (head, body) = read_stream(&rs("secret.txt", 0, None));
        assert!(body.is_none());
        assert_eq!(head["reason"], "not_found");
    }

    #[test]
    fn split_page_moves_style_and_script_out() {
        let (html, css, js) = split_page(HTML);
        assert!(!html.contains("<style>") && !html.contains("</style>"));
        assert_eq!(html.matches("<link rel=\"stylesheet\" href=\"page.css\">").count(), 1);
        assert_eq!(html.matches("<script type=\"module\" src=\"page.js\"></script>").count(), 1);
        assert_eq!(html.matches("<script").count(), 1);
        assert!(!css.is_empty() && !js.is_empty());
        let rebuilt = html
            .replace("<link rel=\"stylesheet\" href=\"page.css\">", &format!("<style>{css}</style>"))
            .replace("<script type=\"module\" src=\"page.js\"></script>", &format!("<script type=\"module\">{js}</script>"));
        assert_eq!(rebuilt, HTML);
    }

    fn whole(path: &str) -> (Value, Vec<u8>) {
        let (head, body) = read_stream(&rs(path, 0, None));
        (head, body.unwrap_or_else(|| panic!("no file {path}")))
    }

    #[test]
    fn read_stream_serves_every_listed_file() {
        for f in FILES {
            let (head, body) = whole(f);
            assert!(!body.is_empty(), "{f}");
            assert_eq!(head["eof"], json!(true), "{f}");
        }
    }

    #[tokio::test]
    async fn list_and_reflect_name_all_files() {
        let kernel = Arc::new(Kernel::new());
        let id = AgentId::from(PAGE_ID);
        for verb in ["list", "reflect"] {
            use fantastic_kernel::verbs::Parse;
            let call = <verbs::Call as Parse>::parse(PAGE_ID, &json!({"type": verb}), &[]).unwrap();
            let r = PageBundle.handle(&id, call, &kernel).await.unwrap().unwrap();
            assert_eq!(r["files"], json!(FILES), "{verb}");
        }
    }

    /// The page client's `web_call renderer {id}`: the renderer of the named agent, from its bundle.
    #[tokio::test]
    async fn web_call_renderer_answers_with_the_agents_bundle_renderer() {
        use fantastic_kernel::verbs::Parse;
        let kernel = Arc::new(Kernel::new());
        let id = AgentId::from(PAGE_ID);
        let ask = |p: Value| <verbs::Call as Parse>::parse(PAGE_ID, &json!({"type": "web_call", "payload": p}), &[]).unwrap();
        let none = PageBundle.handle(&id, ask(json!({"type": "renderer", "id": "ghost"})), &kernel).await.unwrap().unwrap();
        assert_eq!(none, json!({"id": "ghost", "source": null}));
        let other = PageBundle.handle(&id, ask(json!({"type": "state"})), &kernel).await.unwrap().unwrap();
        assert!(other["error"].is_string(), "{other}");
        let bare = PageBundle.handle(&id, ask(json!({"type": "renderer"})), &kernel).await.unwrap().unwrap();
        assert_eq!(bare["reason"], "bad_arg", "{bare}");
    }
}
