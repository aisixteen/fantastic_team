//! THE REPEAT CHECK (team #450): a call cut by a kill is made again after the restart,
//! so `pr_create`, `issue_create` and `comment` look for what the first try may have made
//! before they create. A match is answered instead of a second item:
//! - `pr_create`: an open pull request from the same head branch;
//! - `issue_create`: an issue with the same title, made by this credential before this
//!   process started (by the run that was killed);
//! - `comment`: a comment with the same body on that issue, made by this credential before
//!   this process started.
//!
//! What this process made itself is never a first try: a second create of the same title or
//! body after the start is a create the lead asked for.
//!
//! "This credential" is the app (an item's `performed_via_github_app.id` is the app id, its
//! `client_id` the app's Client ID; the store may hold either) or,
//! for a personal token, the token's user (its `user.login`, read with `GET /user`).

use reqwest::Method;
use serde_json::Value;
use std::sync::OnceLock;

use crate::api::Api;
use crate::app::{self, Cred};
use crate::Cfg;

/// When this process started (epoch seconds): set by the connector's boot, else by the first
/// check.
pub(crate) fn started() -> u64 {
    static START: OnceLock<u64> = OnceLock::new();
    *START.get_or_init(app::now_secs)
}

/// Who this call's credential acts as.
pub(crate) enum Me {
    /// A GitHub App, by its id.
    App(String),
    /// A personal token's user, by login.
    User(String),
}

/// Who the credential acts as: the app id from the store, or the token's login.
pub(crate) async fn me(cfg: &Cfg, api: &Api, verb: &str, token: &str) -> Result<Me, Value> {
    match app::read_cred(cfg).await.map_err(app::CredErr::reply)? {
        Cred::App(k) => Ok(Me::App(k.app_id)),
        Cred::Token(_) => {
            let u = api
                .call(verb, Method::GET, "/user", &[], token, None)
                .await
                .map_err(|(_, v)| v)?;
            Ok(Me::User(u["login"].as_str().unwrap_or("").to_string()))
        }
    }
}

/// Did this credential make `item`?
pub(crate) fn mine(item: &Value, me: &Me) -> bool {
    match me {
        // the stored app id is the app's numeric id or its Client ID (`Iv…`): either is
        // what the app's JWT names as its issuer, and GitHub's app object carries both
        Me::App(id) => {
            let app = &item["performed_via_github_app"];
            let by = &app["id"];
            by.as_str().map_or_else(|| by.to_string(), str::to_string) == *id
                || (!id.is_empty() && app["client_id"].as_str() == Some(id.as_str()))
        }
        Me::User(login) => !login.is_empty() && item["user"]["login"].as_str() == Some(login),
    }
}

/// Was `item` created before `start` (by an earlier process)?
pub(crate) fn before(item: &Value, start: u64) -> bool {
    item["created_at"]
        .as_str()
        .and_then(secs_of)
        .is_some_and(|t| t < start)
}

/// Epoch seconds as GitHub writes a time: `2026-01-02T03:04:05Z`.
#[cfg(test)]
pub(crate) fn iso(t: u64) -> String {
    jiff::Timestamp::from_second(t as i64)
        .map(|ts| ts.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}

/// Epoch seconds of a GitHub time (`2026-01-02T03:04:05Z`); `None` for any other text.
pub(crate) fn secs_of(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[10] != b'T' || b[19] != b'Z' {
        return None;
    }
    let ts: jiff::Timestamp = s.parse().ok()?;
    u64::try_from(ts.as_second()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_github_time_round_trips() {
        for t in [0, 951_782_400, 1_767_323_045, 4_102_444_800] {
            assert_eq!(secs_of(&iso(t)), Some(t), "{}", iso(t));
        }
        assert_eq!(iso(1_767_323_045), "2026-01-02T03:04:05Z");
        assert_eq!(secs_of("2026-01-02 03:04:05"), None);
        assert_eq!(secs_of("2026-01-02T03:04:05.000Z"), None);
    }

    #[test]
    fn only_what_was_made_before_the_start_counts() {
        let start = 1_767_323_045;
        assert!(before(&json!({"created_at": iso(start - 1)}), start));
        assert!(before(&json!({"created_at": iso(start - 86_400)}), start));
        assert!(!before(&json!({"created_at": iso(start)}), start));
        assert!(!before(&json!({"created_at": iso(start + 1)}), start));
        assert!(!before(&json!({}), start));
    }

    #[test]
    fn mine_is_the_app_or_the_token_user() {
        let by_app =
            json!({"performed_via_github_app": {"id": 12345}, "user": {"login": "x[bot]"}});
        assert!(mine(&by_app, &Me::App("12345".into())));
        assert!(!mine(&by_app, &Me::App("1".into())));
        assert!(!mine(
            &json!({"user": {"login": "x[bot]"}}),
            &Me::App("12345".into())
        ));
        let with_client =
            json!({"performed_via_github_app": {"id": 12345, "client_id": "Iv23liAbC"}});
        assert!(
            mine(&with_client, &Me::App("Iv23liAbC".into())),
            "the Client ID"
        );
        assert!(mine(&with_client, &Me::App("12345".into())));
        assert!(!mine(&with_client, &Me::App("Iv23liOther".into())));
        assert!(
            !mine(&by_app, &Me::App("Iv23liAbC".into())),
            "no client_id on the item"
        );
        let by_user = json!({"user": {"login": "ann"}});
        assert!(mine(&by_user, &Me::User("ann".into())));
        assert!(!mine(&by_user, &Me::User("bob".into())));
        assert!(!mine(&json!({}), &Me::User(String::new())));
    }
}
