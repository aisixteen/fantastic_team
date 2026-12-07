//! The look the team's own agents' views share: the parts of the design mock (header, chip,
//! pill, section, key figure, table, bar), drawn with the base's skin tokens only, and a few pure
//! helpers. A view is a template (`view.html`) with `{{agent}}` (the agent's id) and `{{helpers}}`
//! (the shared script) in it; [`renderer`] makes the ES module the page's thin client mounts.
#![deny(missing_docs)]


/// A renderer's `web_call` of type `ty` as the agent's own verb `C` (its crate's `verbs::Call`), parsed
/// and checked as any call to it is; a type outside `allowed` is refused. One function for every
/// agent that serves a view.
pub fn web_own<C: fantastic_kernel::verbs::Parse>(
    agent_id: &str,
    ty: String,
    rest: serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> Result<C, serde_json::Value> {
    if !allowed.contains(&ty.as_str()) {
        return Err(fantastic_kernel::declared::web::unknown_web(agent_id, &ty, allowed));
    }
    let mut args = rest;
    args.insert("type".to_string(), serde_json::Value::String(ty));
    C::parse(agent_id, &serde_json::Value::Object(args), &[])
}

/// The parts every view draws with, all on the skin's tokens.
pub const COMPONENTS: &str = include_str!("components.css");
/// The shared script: a `// pure` block (tested in node) and the small DOM helpers.
pub const HELPERS: &str = include_str!("helpers.js");

/// The page of a view: the style, then the template with its placeholders filled.
pub fn page(template: &str, agent: &str) -> String {
    format!(
        "<style>\n{COMPONENTS}</style>\n{}",
        template
            .replace("{{helpers}}", HELPERS)
            .replace("{{agent}}", agent)
    )
}

/// The look in a shadow root: `html, body` are not there, so the page rules go on the host and the
/// body's own on the `.view` the renderer host draws in.
fn shadow_css() -> String {
    COMPONENTS
        .replace("html,body{height:100%;margin:0}", ":host{display:block;height:100%}")
        .replace("body{overflow:auto;", ".view{overflow:auto;")
}

/// The renderer of an agent whose view is `template` (an ES module, `export function mount(ctx)`,
/// what the page's thin client mounts): the template's markup is parsed into the host's body, its
/// script runs inside `mount` on a `document` that reads the shadow root and a `fantastic` that
/// is the agent's own `ctx.agent` (`send` is its `web_call`, `watch` its events), `{{agent}}` is
/// `ctx.id`, and `fill` gives any other placeholder (`"{{name}}"` as written, its text).
pub fn renderer(template: &str, fill: &[(&str, &str)]) -> String {
    let open = template.find("<script>").expect("a view has a script");
    let close = template.rfind("</script>").expect("a view closes its script");
    let markup = &template[..open];
    let mut script = template[open + "<script>".len()..close]
        .replace("{{helpers}}", HELPERS)
        .replace("\"{{agent}}\"", "ctx.id");
    for (k, v) in fill {
        script = script.replace(k, v);
    }
    let css = serde_json::to_string(&shadow_css()).expect("css is text");
    let markup = serde_json::to_string(markup).expect("markup is text");
    format!(
        "// A team agent's view as a renderer: the markup and the script of its view.html, mounted in the host's shadow root.\n\
const CSS = {css};\n\
const MARKUP = {markup};\n\
export function mount(ctx) {{\n\
  var real = globalThis.document;\n\
  var style = real.createElement(\"style\");\n\
  style.textContent = CSS;\n\
  ctx.root.appendChild(style);\n\
  var parsed = new DOMParser().parseFromString(MARKUP, \"text/html\");\n\
  Array.prototype.slice.call(parsed.head.childNodes).concat(Array.prototype.slice.call(parsed.body.childNodes)).forEach(function (n) {{ ctx.body.appendChild(real.importNode(n, true)); }});\n\
  var document = {{\n\
    getElementById: function (id) {{ return ctx.root.getElementById(id); }},\n\
    get activeElement() {{ return ctx.root.activeElement; }},\n\
    createElement: function (t) {{ return real.createElement(t); }},\n\
    createElementNS: function (n, t) {{ return real.createElementNS(n, t); }},\n\
    createTextNode: function (t) {{ return real.createTextNode(t); }}\n\
  }};\n\
  var fantastic = {{\n\
    send: function (target, payload) {{ return ctx.agent.call(payload); }},\n\
    watch: function (agent, cb) {{ return ctx.agent.on(cb); }}\n\
  }};\n\
{script}\n\
}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fills_the_agent_and_the_helpers_and_carries_no_skin_of_its_own() {
        let p = page("<i>{{agent}}</i><script>{{helpers}}</script>", "cad");
        assert!(p.contains("<i>cad</i>"));
        assert!(!p.contains("{{"));
        assert!(p.contains("function resultClass"));
        // the host passes the skin (fantastic#698): no `--fc-*` value is declared here
        assert!(!p.contains(":root") && !p.contains("--fc-color-page-bg:"));
    }

    #[test]
    fn the_renderer_mounts_the_markup_and_runs_the_script_on_the_agents_own_calls() {
        let r = renderer("<b id=\"x\"></b><script>{{helpers}}\nvar AGENT = \"{{agent}}\"; var V = {{verbs}};</script>", &[("{{verbs}}", "[1]")]);
        assert!(r.contains("export function mount(ctx)"));
        assert!(r.contains("var AGENT = ctx.id; var V = [1];"));
        assert!(r.contains("function resultClass") && !r.contains("{{"));
        assert!(r.contains("ctx.agent.call(payload)") && r.contains("ctx.agent.on(cb)"));
        assert!(!r.contains(":root") && !r.contains("html,body"));
    }
}
