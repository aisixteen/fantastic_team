//! The look the team's own agents' views share: the parts of the design mock (header, chip,
//! pill, section, key figure, table, bar), drawn with the base's skin tokens only, and a few pure
//! helpers. A view is a template (`view.html`) with `{{agent}}` (the agent's id) and `{{helpers}}`
//! (the shared script) in it, and its view-model (`view_vm.js` beside it: base's MVVM, its
//! `@fantastic/client/vm.js` imported by the bare name the page's import map gives it); [`renderer`]
//! makes the ES module the page's thin client mounts.
#![deny(missing_docs)]

/// The parts every view draws with, all on the skin's tokens.
pub const COMPONENTS: &str = include_str!("components.css");
/// The shared script: a `// pure` block (tested in node) and the small DOM helpers.
pub const HELPERS: &str = include_str!("helpers.js");

/// [`HELPERS`] cut after its pure block: (the pure helpers, the DOM helpers).
fn helpers_split() -> (&'static str, &'static str) {
    const END: &str = "// end pure\n";
    let at = HELPERS
        .find(END)
        .expect("the helpers mark the end of their pure block")
        + END.len();
    HELPERS.split_at(at)
}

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
        .replace(
            "html,body{height:100%;margin:0}",
            ":host{display:block;height:100%}",
        )
        .replace("body{overflow:auto;", ".view{overflow:auto;")
}

/// The renderer of an agent whose view is `template` and whose view-model is the module `model` (an
/// ES module, `export function mount(ctx)`, what the page's thin client mounts). At its top level:
/// the shared pure helpers, then `model` (its imports and exports as written: the view-model, its
/// pure shaping). The template's markup is parsed into the host's body, its script runs inside
/// `mount` (where `{{helpers}}` is the DOM helpers) on a `document` that reads the shadow root, and
/// it hands `ctx.agent` to its view-model; `{{agent}}` is `ctx.id`, and `fill` gives any other
/// placeholder of the script (`"{{name}}"` as written, its text).
pub fn renderer(template: &str, model: &str, fill: &[(&str, &str)]) -> String {
    let open = template.find("<script>").expect("a view has a script");
    let close = template
        .rfind("</script>")
        .expect("a view closes its script");
    let markup = &template[..open];
    let (pure, dom) = helpers_split();
    let mut script = template[open + "<script>".len()..close]
        .replace("{{helpers}}", dom)
        .replace("\"{{agent}}\"", "ctx.id");
    for (k, v) in fill {
        script = script.replace(k, v);
    }
    let css = serde_json::to_string(&shadow_css()).expect("css is text");
    let markup = serde_json::to_string(markup).expect("markup is text");
    format!(
        "// A team agent's view as a renderer: the shared pure helpers, its view-model, then the markup and the script of its view.html, mounted in the host's shadow root.\n\
{pure}{model}\n\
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
        let model = "import { ViewModel } from \"@fantastic/client/vm.js\";\nexport class XVM extends ViewModel {}\n";
        let r = renderer(
            "<b id=\"x\"></b><script>{{helpers}}\nvar AGENT = \"{{agent}}\"; var V = {{verbs}}; var vm = new XVM({ agent: ctx.agent });</script>",
            model,
            &[("{{verbs}}", "[1]")],
        );
        let mount = r.find("export function mount(ctx)").expect("a mount");
        // the model and the pure helpers are the module's own, before mount; the DOM helpers are mount's
        let at = |needle: &str| r.find(needle).unwrap_or_else(|| panic!("{needle} in {r}"));
        assert!(at(model) < mount && at("function resultClass") < mount);
        assert!(at("function h(tag, cls, text)") > mount);
        assert!(r.contains("var AGENT = ctx.id; var V = [1];"));
        // the script runs in mount, its view-model on the agent's own calls (`ctx.agent`)
        assert!(at("new XVM({ agent: ctx.agent })") > mount);
        assert!(!r.contains("{{"));
        assert!(!r.contains("fantastic.") && !r.contains("var fantastic"));
        assert!(!r.contains(":root") && !r.contains("html,body"));
    }

    #[test]
    fn the_shadow_root_gets_the_page_rules_on_its_host_and_on_the_view() {
        let r = renderer("<i></i><script></script>", "", &[]);
        let css = r
            .lines()
            .find(|l| l.starts_with("const CSS = "))
            .expect("the look is in the module");
        // `html, body` are not in a shadow root: a rule left on them would draw nothing
        assert!(css.contains(":host{display:block;height:100%}"), "{css}");
        assert!(css.contains(".view{overflow:auto;"), "{css}");
        assert!(!css.contains("body{"), "{css}");
    }

    #[test]
    #[should_panic(expected = "a view has a script")]
    fn a_template_without_a_script_is_refused_by_name() {
        let _ = renderer("<b>only markup</b>", "", &[]);
    }

    #[test]
    #[should_panic(expected = "a view closes its script")]
    fn a_template_whose_script_is_not_closed_is_refused_by_name() {
        let _ = renderer("<b></b><script>var a = 1;", "", &[]);
    }
}
