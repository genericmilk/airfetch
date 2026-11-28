//! Replays outputs recorded from the Electron build's main.js
//! (tests/fixtures/recorded_cases.jsonl) against the Rust port.

use serde_json::Value;

use super::args::{build_arguments, tokenise};
use super::manager::{default_title, is_benign_noise, parse_percent, sanitize_engine_message};
use super::model::Options;
use super::ytdlp::{compare_versions, normalize_app_version};

fn options_from(v: &Value) -> Options {
    let mut o: Options = serde_json::from_value(v.clone()).expect("options");
    o.impersonate = v["_impersonate"].as_str().map(str::to_string);
    o.skip_browser_cookies = v["_skipBrowserCookies"].as_bool().unwrap_or(false);
    o
}

fn s(v: &Value) -> &str {
    v.as_str().expect("string arg")
}

#[test]
fn every_recorded_case_matches_the_original() {
    let text = include_str!("../../tests/fixtures/recorded_cases.jsonl");
    let mut failures = Vec::new();
    let mut count = 0;
    for line in text.lines().filter(|l| !l.is_empty()) {
        let case: Value = serde_json::from_str(line).expect("case json");
        let (f, a, want) = (case["fn"].as_str().unwrap(), &case["args"], &case["result"]);
        let got: Value = match f {
            "buildArguments" => {
                let urls: Vec<String> = serde_json::from_value(a[1].clone()).unwrap();
                build_arguments(&options_from(&a[0]), &urls).into()
            }
            "tokenise" => tokenise(s(&a[0])).into(),
            "sanitizeEngineMessage" => sanitize_engine_message(s(&a[0])).into(),
            "isBenignYtDlpNoise" => is_benign_noise(s(&a[0])).into(),
            "defaultTitle" => default_title(s(&a[0])).into(),
            "compareVersions" => (compare_versions(s(&a[0]), s(&a[1])) as i8).into(),
            "parsePercent" => parse_percent(s(&a[0])).into(),
            "normalizeAppVersion" => normalize_app_version(s(&a[0])).into(),
            other => panic!("unknown fn {other}"),
        };
        count += 1;
        let same = match (&got, want) {
            (Value::Number(g), Value::Number(w)) => g.as_f64() == w.as_f64(),
            _ => &got == want,
        };
        if !same {
            failures.push(format!("{f}({a})\n  want {want}\n  got  {got}"));
        }
    }
    assert!(count >= 650, "only {count} cases");
    assert!(failures.is_empty(), "{} of {count} differ:\n{}", failures.len(), failures.join("\n"));
}
