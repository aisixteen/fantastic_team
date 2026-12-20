//! The PR footer: a lane's usage record rendered as one markdown block that
//! `pr_create` appends to a pull request body, with the SHA-256 of the binary the run ran on
//! (#137: a buyer compares it with the published `SHA256SUMS` or their own rebuild; it is in
//! the footer only, no record field). [`footer`] is pure: the same record and hash always give
//! the same text. It carries no credentials, tokens or paths.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

/// The first line of the footer, so a reader can detect it.
pub(crate) const MARKER: &str = "<!-- fantastic-lane-usage -->";

fn num(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(|x| x.as_u64()).unwrap_or(0)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

/// Wall time as `Hh Mm Ss`.
pub(crate) fn hms(secs: u64) -> String {
    format!(
        "{}h {:02}m {:02}s",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// Cache hit rate: cache reads over all input tokens, or `n/a` when there are none.
pub(crate) fn cache_rate(input: u64, cache_read: u64) -> String {
    let total = input + cache_read;
    if total == 0 {
        "n/a".into()
    } else {
        format!("{:.0}%", cache_read as f64 * 100.0 / total as f64)
    }
}

/// The SHA-256 (lowercase hex) of a file's bytes, or none when it cannot be read.
pub(crate) fn file_sha256(path: &std::path::Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).ok()?;
    Some(
        h.finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    )
}

/// The SHA-256 of the running binary, read once per process (off the async threads: the
/// first footer's caller hashes it on a blocking thread), or none when it cannot be read.
pub(crate) async fn binary_sha256() -> Option<String> {
    static HASH: OnceLock<Option<String>> = OnceLock::new();
    if let Some(h) = HASH.get() {
        return h.clone();
    }
    let h =
        tokio::task::spawn_blocking(|| std::env::current_exe().ok().and_then(|p| file_sha256(&p)))
            .await
            .ok()
            .flatten();
    HASH.get_or_init(|| h).clone()
}

/// The footer text for one usage record, and the binary's hash when known.
pub(crate) fn footer(usage: &Value, binary: Option<&str>) -> String {
    let cost = usage
        .get("cost_usd")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0);
    format!(
        "{MARKER}\n---\nLane `{}` · model `{}` · wall {} · requests {} · input {} tokens · output {} tokens · cache hit {} · cost ${:.2}",
        text(usage, "lane"),
        text(usage, "model"),
        hms(num(usage, "wall_secs")),
        num(usage, "requests"),
        num(usage, "input_tokens"),
        num(usage, "output_tokens"),
        cache_rate(num(usage, "input_tokens"), num(usage, "cache_read_tokens")),
        cost
    ) + &binary
        .map(|h| format!(" · binary sha256 `{h}`"))
        .unwrap_or_default()
}

/// The body with the footer appended after a blank line, or unchanged without usage.
pub(crate) fn with_footer(body: &str, usage: Option<&Value>, binary: Option<&str>) -> String {
    match usage.filter(|u| !u.is_null()) {
        Some(u) => format!("{body}\n\n{}", footer(u, binary)),
        None => body.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};

    use crate::tests::{fx, mock_app, requests_to};

    fn rec() -> Value {
        json!({
            "lane": "team10",
            "model": "haiku-x",
            "wall_secs": 3723,
            "requests": 12,
            "input_tokens": 5000,
            "output_tokens": 800,
            "cache_read_tokens": 15000,
            "cost_usd": 0.4567
        })
    }

    #[test]
    fn footer_from_fixed_usage_record() {
        assert_eq!(
            footer(&rec(), None),
            "<!-- fantastic-lane-usage -->\n---\nLane `team10` · model `haiku-x` · wall 1h 02m 03s · requests 12 · input 5000 tokens · output 800 tokens · cache hit 75% · cost $0.46"
        );
    }

    #[test]
    fn footer_cache_rate_zero_input_is_na() {
        assert_eq!(cache_rate(0, 0), "n/a");
        let zero = json!({"lane": "l", "model": "m", "input_tokens": 0, "cache_read_tokens": 0});
        assert!(footer(&zero, None).contains("cache hit n/a"));
    }

    #[test]
    fn footer_formats_wall_time_hms() {
        assert_eq!(hms(0), "0h 00m 00s");
        assert_eq!(hms(59), "0h 00m 59s");
        assert_eq!(hms(3723), "1h 02m 03s");
    }

    #[test]
    fn footer_cost_two_decimals() {
        let v = json!({"cost_usd": 2.5});
        assert!(footer(&v, None).ends_with("cost $2.50"));
    }

    #[test]
    fn with_footer_appends_when_usage_given() {
        let out = with_footer("body text", Some(&rec()), None);
        assert_eq!(out, format!("body text\n\n{}", footer(&rec(), None)));
        assert!(out.ends_with(&footer(&rec(), None)));
    }

    #[test]
    fn with_footer_body_unchanged_without_usage() {
        assert_eq!(with_footer("body text", None, None), "body text");
        assert_eq!(
            with_footer("body text", Some(&Value::Null), None),
            "body text"
        );
    }

    async fn mount_repo_and_pulls(gh: &wiremock::MockServer) {
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"default_branch": "main"})),
            )
            .mount(gh)
            .await;
        // the repeat check (#450): no open pull request of the branch yet
        Mock::given(method("GET"))
            .and(path("/repos/acme/widgets/pulls"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(gh)
            .await;
        Mock::given(method("POST"))
            .and(path("/repos/acme/widgets/pulls"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({
                "number": 7, "html_url": "https://example.test/pr/7", "draft": true
            })))
            .mount(gh)
            .await;
    }

    #[tokio::test]
    async fn pr_create_appends_footer_when_usage_given() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        mount_repo_and_pulls(&f.gh).await;
        let reply = f
            .call(json!({
                "type": "pr_create", "repo": "acme/widgets", "branch": "feature",
                "title": "T", "body": "Hello", "usage": rec()
            }))
            .await;
        assert_eq!(reply["number"], json!(7), "{reply}");
        let reqs: Vec<_> = requests_to(&f.gh, "/repos/acme/widgets/pulls")
            .await
            .into_iter()
            .filter(|r| r.method.as_str() == "POST")
            .collect();
        assert_eq!(reqs.len(), 1);
        let sent: Value = serde_json::from_slice(&reqs[0].body).unwrap();
        // the footer ends with the running binary's hash (here the test binary's)
        let exe = std::env::current_exe().unwrap();
        let hash = file_sha256(&exe).expect("the test binary hashes");
        assert_eq!(
            sent["body"],
            json!(format!("Hello\n\n{}", footer(&rec(), Some(&hash))))
        );
        assert!(sent["body"]
            .as_str()
            .unwrap()
            .ends_with(&format!("binary sha256 `{hash}`")));
    }

    #[tokio::test]
    async fn pr_create_body_unchanged_without_usage() {
        let f = fx(json!({})).await;
        mock_app(&f.gh).await;
        mount_repo_and_pulls(&f.gh).await;
        let reply = f
            .call(json!({
                "type": "pr_create", "repo": "acme/widgets", "branch": "feature",
                "title": "T", "body": "Hello"
            }))
            .await;
        assert_eq!(reply["number"], json!(7), "{reply}");
        let reqs: Vec<_> = requests_to(&f.gh, "/repos/acme/widgets/pulls")
            .await
            .into_iter()
            .filter(|r| r.method.as_str() == "POST")
            .collect();
        let sent: Value = serde_json::from_slice(&reqs[0].body).unwrap();
        assert_eq!(sent["body"], json!("Hello"));
    }

    #[test]
    fn footer_names_the_binary_hash_last_when_known() {
        let h = "ab".repeat(32);
        let f = footer(&rec(), Some(&h));
        assert_eq!(f, format!("{} · binary sha256 `{h}`", footer(&rec(), None)));
    }

    #[test]
    fn file_sha256_is_the_sha256_of_the_bytes_and_none_for_no_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bin");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            file_sha256(&p).as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(file_sha256(&d.path().join("missing")), None);
    }

    #[test]
    fn footer_contains_no_secret_like_values() {
        let f = footer(&rec(), None);
        assert!(!f.contains('/'));
        assert!(!f.contains("ghp_"));
        assert!(!f.contains("github_pat_"));
        assert!(!f.contains("BEGIN"));
        assert!(!f.to_lowercase().contains("token\"") && !f.contains("secret"));
    }
}
