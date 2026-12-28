//! HTTP to the GitHub API.

use std::time::Duration;

use reqwest::Method;
use serde_json::{json, Value};
use team_git_connector::git::redact_all;

/// The entries GitHub gives in one page of a list, at most.
const PAGE: usize = 100;

/// A client bound to one API root and one timeout.
pub(crate) struct Api {
    http: reqwest::Client,
    base: String,
}

impl Api {
    /// Build the client from the record's config.
    pub(crate) fn new(cfg: &crate::Cfg) -> Api {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(cfg.timeout_s))
            .user_agent("fantastic-team-github-connector")
            .build()
            .expect("http client");
        Api {
            http,
            base: cfg.api_url.clone(),
        }
    }

    /// One request. A 2xx answer is its JSON body (null when empty). Any other
    /// answer is `(status, {error, status})`, redacted. Headers are never echoed.
    pub(crate) async fn call(
        &self,
        verb: &str,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        bearer: &str,
        body: Option<&Value>,
    ) -> Result<Value, (u16, Value)> {
        let url = format!("{}{}", self.base, path);
        let mut req = self
            .http
            .request(method.clone(), &url)
            .bearer_auth(bearer)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .query(query);
        if let Some(b) = body {
            req = req.json(b);
        }
        let unreachable = |e: String| {
            (
                0,
                json!({
                    "error": redact_all(
                        &crate::text("unreachable", &[("verb", verb), ("error", &e)]),
                        &[bearer],
                    ),
                    "transport": true,
                }),
            )
        };
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => return Err(unreachable(e.to_string())),
        };
        let status = resp.status();
        let hdr = |n: &str| {
            resp.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        if let (Some(l), Some(r), Some(t)) = (
            hdr("x-ratelimit-limit"),
            hdr("x-ratelimit-remaining"),
            hdr("x-ratelimit-reset"),
        ) {
            crate::callog::set_rate(&self.base, l, r, t);
        }
        let text = resp.text().await.map_err(|e| e.to_string());
        let parsed = text.and_then(|t| match t.trim() {
            "" => Ok(Value::Null),
            t => serde_json::from_str(t)
                .map_err(|e| crate::text("not_json", &[("error", &e.to_string())])),
        });
        // a success cut off in the middle is no empty answer: nothing is known of what GitHub did
        if status.is_success() {
            return parsed.map_err(unreachable);
        }
        let parsed = parsed.unwrap_or(Value::Null);
        let code = status.as_u16();
        // redacted before the cut: a token cut in two would no longer be known as one
        let message = parsed.get("message").and_then(|m| m.as_str()).unwrap_or("");
        let message: String = redact_all(message, &[bearer]).chars().take(300).collect();
        Err((
            code,
            json!({
                "error": redact_all(
                    &crate::text(
                        "answered",
                        &[
                            ("verb", verb),
                            ("code", &code.to_string()),
                            ("method", method.as_str()),
                            ("path", path),
                            ("message", &message),
                        ],
                    ),
                    &[bearer],
                ),
                "status": code,
            }),
        ))
    }

    /// Every entry of a list, page after page until one is not full. `key` names the array
    /// inside an answer that is an object.
    pub(crate) async fn list(
        &self,
        verb: &str,
        path: &str,
        query: &[(&str, String)],
        bearer: &str,
        key: Option<&str>,
    ) -> Result<Vec<Value>, (u16, Value)> {
        let mut all = Vec::new();
        let mut page = 1;
        loop {
            let mut q = query.to_vec();
            q.push(("per_page", PAGE.to_string()));
            q.push(("page", page.to_string()));
            let mut got = self.call(verb, Method::GET, path, &q, bearer, None).await?;
            if let Some(key) = key {
                got = got[key].take();
            }
            let got = match got {
                Value::Array(a) => a,
                _ => Vec::new(),
            };
            let last = got.len() < PAGE;
            all.extend(got);
            if last {
                return Ok(all);
            }
            page += 1;
        }
    }
}
