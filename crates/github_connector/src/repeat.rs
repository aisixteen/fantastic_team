//! THE REPEAT CHECK (team #450): a call cut by a kill is made again after the restart,
//! so `pr_create`, `issue_create` and `comment` look for what the first try may have made
//! before they create. A match is answered instead of a second item:
//! - `pr_create`: an open pull request from the same head branch;
//! - `issue_create`: an issue with the same title, made by this credential in the last hour;
//! - `comment`: a comment with the same body on that issue, made by this credential in the
//!   last hour.
//!
//! "This credential" is the app (an item's `performed_via_github_app.id` is the app id) or,
//! for a personal token, the token's user (its `user.login`, read with `GET /user`).

use reqwest::Method;
use serde_json::Value;

use crate::api::Api;
use crate::app::{self, Cred};
use crate::Cfg;

/// How far back an issue or a comment counts as the first try of this one.
pub(crate) const WINDOW_S: u64 = 3600;

/// Who this call's credential acts as.
pub(crate) enum Me {
    /// A GitHub App, by its id.
    App(String),
    /// A personal token's user, by login.
    User(String),
}

/// Who the credential acts as: the app id from the store, or the token's login.
pub(crate) async fn me(cfg: &Cfg, api: &Api, verb: &str, token: &str) -> Result<Me, Value> {
    match app::read_cred(cfg).map_err(app::CredErr::reply)? {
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
        Me::App(id) => {
            let by = &item["performed_via_github_app"]["id"];
            by.as_str().map_or_else(|| by.to_string(), str::to_string) == *id
        }
        Me::User(login) => !login.is_empty() && item["user"]["login"].as_str() == Some(login),
    }
}

/// Was `item` created within [`WINDOW_S`] of `now`?
pub(crate) fn recent(item: &Value, now: u64) -> bool {
    item["created_at"]
        .as_str()
        .and_then(secs_of)
        .is_some_and(|t| t + WINDOW_S >= now)
}

/// The `since` a list asks for: [`WINDOW_S`] before `now`.
pub(crate) fn since(now: u64) -> String {
    iso(now.saturating_sub(WINDOW_S))
}

/// Epoch seconds as GitHub writes a time: `2026-01-02T03:04:05Z`.
pub(crate) fn iso(t: u64) -> String {
    let days = (t / 86_400) as i64;
    let rest = t % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Epoch seconds of a GitHub time (`2026-01-02T03:04:05Z`); `None` for any other text.
pub(crate) fn secs_of(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[19] != b'Z' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, se) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let t = days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se;
    u64::try_from(t).ok()
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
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
    fn recent_is_the_last_hour() {
        let now = 1_767_323_045;
        assert!(recent(&json!({"created_at": iso(now - WINDOW_S)}), now));
        assert!(!recent(
            &json!({"created_at": iso(now - WINDOW_S - 1)}),
            now
        ));
        assert!(!recent(&json!({}), now));
        assert_eq!(since(now), iso(now - WINDOW_S));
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
        let by_user = json!({"user": {"login": "ann"}});
        assert!(mine(&by_user, &Me::User("ann".into())));
        assert!(!mine(&by_user, &Me::User("bob".into())));
        assert!(!mine(&json!({}), &Me::User(String::new())));
    }
}
