//! `LOG_FORMAT=json`: one JSON object per line, for log collectors (Loki, Elasticsearch...).
//!
//! `{"time":"2026-11-13T06:46:39.316714Z","level":"info","target":"hbbs","file":"main.rs","line":42,"msg":"..."}`
use flexi_logger::{DeferredNow, FormatFunction};
use hbb_common::log::Record;

/// `text` unless `LOG_FORMAT` is `json`.
pub fn format_or(text: FormatFunction) -> FormatFunction {
    match std::env::var("LOG_FORMAT") {
        Ok(v) if v.eq_ignore_ascii_case("json") => format,
        _ => text,
    }
}

/// The text of a record, without the secrets that Rocket quotes. Every log format has to use it.
///
/// Rocket logs the requests by itself, some of it at the default level, and has no setting to leave a part out:
/// - a body it cannot read is quoted in full, for instance a login with its password when a field is missing;
/// - a URL is written with its query, which holds the code of a sign-in in `/api/oidc/*`;
/// - at the debug level a request is written with its headers, so with the token of the session.
pub fn message(record: &Record) -> String {
    let text = record.args().to_string();
    // written by code that Rocket generates in the crate of the route: its target is not `rocket`
    if text.starts_with("Data guard `") {
        if let Some((guard, _)) = text.split_once("` failed: ") {
            return format!(
                "{guard}` failed: the body does not have the expected fields (it is not logged)"
            );
        }
    }
    if !record.target().starts_with("rocket") {
        return text;
    }
    if text.starts_with("Received request: ") {
        return "Received request (not logged: it holds the token of the session)".to_owned();
    }
    // the query goes from the `?` to the next space
    text.split_inclusive(char::is_whitespace)
        .map(|word| match word.split_once('?') {
            Some((path, query)) if !query.trim().is_empty() => {
                let end = &query[query.trim_end().len()..];
                format!("{path}?...{end}")
            }
            _ => word.to_owned(),
        })
        .collect()
}

/// Writes a record as one JSON object, without the end of line.
pub fn format(
    w: &mut dyn std::io::Write,
    now: &mut DeferredNow,
    record: &Record,
) -> Result<(), std::io::Error> {
    let file = record.file().unwrap_or("unknown");
    let line = serde_json::json!({
        "time": now
            .now()
            .with_timezone(&chrono::Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
        "level": record.level().as_str().to_lowercase(),
        "target": record.target(),
        "file": file.rsplit('/').next().unwrap_or(file),
        "line": record.line(),
        "msg": message(record),
    });
    write!(w, "{line}")
}

#[cfg(test)]
mod tests {
    /// What is logged for this text, written by the module `target`.
    fn logged(target: &str, text: &str) -> String {
        super::message(
            &hbb_common::log::Record::builder()
                .args(format_args!("{text}"))
                .target(target)
                .build(),
        )
    }

    #[test]
    fn the_secrets_quoted_by_rocket_are_left_out() {
        let body = logged(
            "sctgdesk_api_server::_",
            r#"Data guard `Json < LoginRequest >` failed: Parse("{\"password\":\"pw\"}", Error("missing field"))."#,
        );
        assert!(body.starts_with("Data guard `Json < LoginRequest >` failed"));
        assert!(!body.contains("pw"), "{body}");
        assert_eq!(
            logged(
                "rocket::server",
                "GET /api/oidc/auth-query?code=a&id=b: application/json"
            ),
            "GET /api/oidc/auth-query?... application/json"
        );
        let request = logged(
            "rocket::server",
            "Received request: authorization: Bearer abc",
        );
        assert!(!request.contains("abc"), "{request}");
    }

    #[test]
    fn the_other_messages_are_unchanged() {
        for (target, text) in [
            ("rocket::server", "GET /api/peers application/json:"),
            ("rocket::server", "Really? Yes\nand  no?"),
            ("hbbs", "see http://x/?a=b"),
        ] {
            assert_eq!(logged(target, text), text);
        }
    }

    #[test]
    fn one_json_object_per_record() {
        let mut out = Vec::new();
        super::format(
            &mut out,
            &mut flexi_logger::DeferredNow::new(),
            &hbb_common::log::Record::builder()
                .args(format_args!("a \"quoted\"\nline"))
                .level(hbb_common::log::Level::Warn)
                .target("rocket::server")
                .file(Some("/src/server.rs"))
                .line(Some(132))
                .build(),
        )
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains('\n'), "{out}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["level"], "warn");
        assert_eq!(v["target"], "rocket::server");
        assert_eq!(v["file"], "server.rs");
        assert_eq!(v["line"], 132);
        assert_eq!(v["msg"], "a \"quoted\"\nline");
        assert!(v["time"].as_str().unwrap().ends_with('Z'), "{v}");
    }
}
