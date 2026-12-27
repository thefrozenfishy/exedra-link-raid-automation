//! "A new version is available": the latest release and the last few code changes this build is
//! missing (the Android app does the same in MainActivity.kt: keep the two in step).
//!
//! The changes are commits, merges left out, that touch the code folders (`CODE_PATHS`), so the
//! boss schedule / community list / docs commits don't crowd them out; "Internal:" commits (tests,
//! tooling) are left out too. Commit titles are written for users: see CONTRIBUTING.md. A release build lists the
//! ones between its own tag and the latest (`compare`); a dev build ("vDEV") counts as v1, so it
//! always shows the latest release and its last three changes.

use serde_json::Value;
use std::collections::HashSet;

const API: &str = "https://api.github.com/repos/thefrozenfishy/exedra-link-raid-automation";
/// The folders whose commits are patches (the exe and the APK are built from these).
pub const CODE_PATHS: [&str; 4] = ["core", "kernel", "crys", "shells"];
/// How many changes the banner lists.
pub const SHOWN: usize = 3;
/// Description lines shown per change (squash merges carry every squashed commit).
const BODY_LINES: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug)]
pub struct Update {
    /// "v199"
    pub latest: String,
    /// the release page
    pub url: String,
    /// this build is a dev build (the banner shows even though it isn't behind)
    pub dev: bool,
    /// newest first, at most `SHOWN`
    pub changes: Vec<Change>,
    /// changes missing beyond the ones listed
    pub more: usize,
    /// those `more` changes, newest first ("…and N more" opens them)
    pub rest: Vec<Change>,
}

/// "v198" / "version-198" -> 198; None for dev builds.
fn num(v: &str) -> Option<u32> {
    v.trim_start_matches("version-").trim_start_matches('v').parse().ok()
}

struct Commit {
    sha: String,
    date: String,
    message: String,
}

fn commits(body: &str) -> Vec<Commit> {
    let Ok(Value::Array(a)) = serde_json::from_str::<Value>(body) else { return vec![] };
    a.iter()
        .filter(|c| c["parents"].as_array().map_or(0, |p| p.len()) <= 1)
        .filter(|c| !c["commit"]["message"].as_str().unwrap_or("").to_lowercase().starts_with("internal:"))
        .filter_map(|c| {
            Some(Commit {
                sha: c["sha"].as_str()?.to_string(),
                date: c["commit"]["committer"]["date"].as_str().unwrap_or("").to_string(),
                message: c["commit"]["message"].as_str()?.to_string(),
            })
        })
        .collect()
}

/// A commit message as a title and a description (trailers like "Co-authored-by:" dropped,
/// long descriptions cut).
pub fn split_message(m: &str) -> Change {
    let mut lines = m.lines();
    let title = lines.next().unwrap_or("").trim().to_string();
    let rest: Vec<&str> = lines
        .map(|l| l.trim_end())
        .filter(|l| !l.starts_with("Co-authored-by:") && !l.starts_with("Signed-off-by:"))
        .collect();
    let rest: Vec<&str> = rest.into_iter().skip_while(|l| l.trim().is_empty()).collect();
    let mut kept: Vec<&str> = rest.iter().copied().take(BODY_LINES).collect();
    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }
    let mut body = kept.join("\n");
    if rest.iter().skip(BODY_LINES).any(|l| !l.trim().is_empty()) {
        body.push_str("\n…");
    }
    Change { title, body }
}

/// The update, or None when this build is the latest (or GitHub didn't answer). `get` fetches a
/// URL (None on any failure).
pub fn check(version: &str, get: impl Fn(&str) -> Option<String>) -> Option<Update> {
    let dev = num(version).is_none();
    let mine = num(version).unwrap_or(1);
    let rel: Value = serde_json::from_str(&get(&format!("{API}/releases/latest"))?).ok()?;
    let tag = rel.get("tag_name")?.as_str()?.to_string();
    let latest = num(&tag)?;
    if latest <= mine {
        return None;
    }
    let mut seen = HashSet::new();
    let mut code: Vec<Commit> = vec![];
    for p in CODE_PATHS {
        if let Some(b) = get(&format!("{API}/commits?sha={tag}&path={p}&per_page=30")) {
            code.extend(commits(&b).into_iter().filter(|c| seen.insert(c.sha.clone())));
        }
    }
    code.sort_by(|a, b| b.date.cmp(&a.date));
    if !dev {
        // only what came after this build's own release
        if let Some(b) = get(&format!("{API}/compare/version-{mine}...{tag}")) {
            if let Ok(v) = serde_json::from_str::<Value>(&b) {
                if let Some(a) = v["commits"].as_array() {
                    let since: HashSet<&str> = a.iter().filter_map(|c| c["sha"].as_str()).collect();
                    code.retain(|c| since.contains(c.sha.as_str()));
                }
            }
        }
    }
    let more = code.len().saturating_sub(SHOWN);
    Some(Update {
        latest: format!("v{latest}"),
        url: format!("https://github.com/thefrozenfishy/exedra-link-raid-automation/releases/tag/{tag}"),
        dev,
        changes: code.iter().take(SHOWN).map(|c| split_message(&c.message)).collect(),
        more,
        rest: code.iter().skip(SHOWN).map(|c| split_message(&c.message)).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, date: &str, msg: &str, parents: usize) -> Value {
        serde_json::json!({
            "sha": sha,
            "parents": (0..parents).map(|i| serde_json::json!({"sha": format!("p{i}")})).collect::<Vec<_>>(),
            "commit": {"message": msg, "committer": {"date": date}},
        })
    }

    fn fake(url: &str) -> Option<String> {
        if url.ends_with("/releases/latest") {
            return Some(r#"{"tag_name":"version-200"}"#.into());
        }
        if url.contains("/compare/version-198...version-200") {
            let c = serde_json::json!({"commits": [{"sha": "a"}, {"sha": "b"}, {"sha": "m"}]});
            return Some(c.to_string());
        }
        if url.contains("path=kernel") {
            let a = vec![
                commit("b", "2026-12-20T12:00:00Z", "Host level: read the Lvl. label\n\nWhen the number alone reads empty.", 1),
                commit("m", "2026-12-20T11:00:00Z", "Merge branch 'main'", 2),
                commit("i", "2026-12-20T10:30:00Z", "Internal: a test", 1),
                commit("x", "2026-12-01T10:00:00Z", "Old fix", 1),
                commit("y", "2026-11-30T10:00:00Z", "Older fix", 1),
            ];
            return Some(Value::Array(a).to_string());
        }
        if url.contains("path=shells") {
            let a = vec![
                commit("a", "2026-12-20T13:00:00Z", "PC: tool tabs\n\nCo-authored-by: x", 1),
                commit("b", "2026-12-20T12:00:00Z", "Host level: read the Lvl. label\n\nWhen the number alone reads empty.", 1),
            ];
            return Some(Value::Array(a).to_string());
        }
        Some("[]".into())
    }

    #[test]
    fn release_build_lists_what_came_after_it() {
        let u = check("v198", fake).unwrap();
        assert_eq!(u.latest, "v200");
        assert!(!u.dev);
        let titles: Vec<&str> = u.changes.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["PC: tool tabs", "Host level: read the Lvl. label"]);
        assert_eq!(u.changes[0].body, "");
        assert_eq!(u.changes[1].body, "When the number alone reads empty.");
        assert_eq!(u.more, 0);
    }

    #[test]
    fn dev_build_shows_the_last_three() {
        let u = check("vDEV", fake).unwrap();
        assert!(u.dev);
        let titles: Vec<&str> = u.changes.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["PC: tool tabs", "Host level: read the Lvl. label", "Old fix"]);
        assert_eq!(u.more, 1);
    }

    #[test]
    fn latest_build_has_no_banner() {
        assert!(check("v200", fake).is_none());
    }

    #[test]
    fn long_descriptions_are_cut() {
        let m = format!("Title\n\n{}", (1..=12).map(|i| format!("* line {i}")).collect::<Vec<_>>().join("\n"));
        let c = split_message(&m);
        assert_eq!(c.body.lines().count(), BODY_LINES + 1);
        assert!(c.body.ends_with('…'));
    }
}
