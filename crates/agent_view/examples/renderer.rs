//! Prints the renderer module of a view template and its view-model, for the node tests of the views:
//! `cargo run -q -p team-agent-view --example renderer -- <view.html> <view_vm.js> ["{{name}}=text"]...`.

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a view.html path");
    let template = std::fs::read_to_string(&file).expect("the view is readable");
    let model_file = args.next().expect("a view_vm.js path");
    let model = std::fs::read_to_string(&model_file).expect("the view-model is readable");
    let fills: Vec<(String, String)> = args
        .map(|a| {
            let (k, v) = a.split_once('=').expect("a fill is `{{name}}=text`");
            (k.to_string(), v.to_string())
        })
        .collect();
    let pairs: Vec<(&str, &str)> = fills
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    print!("{}", team_agent_view::renderer(&template, &model, &pairs));
}
