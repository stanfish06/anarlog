//! Html-style tags for TipTap nodes that have no Markdown construct. The web editor
//! already writes mentions as `<mention data-id=".." data-type=".." data-label=".."></mention>`;
//! the other atoms follow the same shape, with `data-*` names taken from each node's DOM
//! attributes, so every attribute survives a Markdown round trip.

use serde_json::{Map, Value};

/// TipTap node type, tag name, and the attributes written, in order.
const TAGS: &[(&str, &str, &[&str])] = &[
    ("mention-@", "mention", &["id", "type", "label"]),
    (
        "appLink",
        "app-link",
        &[
            "provider",
            "kind",
            "url",
            "owner",
            "repo",
            "number",
            "subId",
            "workspace",
            "channelId",
            "messageTs",
            "threadTs",
            "guildId",
            "messageId",
            "inviteCode",
            "resourceId",
            "resourceTitle",
        ],
    ),
    // The chat composer's dropped-file chip.
    (
        "attachment",
        "attachment",
        &["id", "name", "mimeType", "url", "size"],
    ),
    ("session", "session", &["sessionId", "status", "checked"]),
    // Task identity and status beyond what the `[ ]`/`[x]` checkbox holds.
    ("taskItem", "task", &["status", "taskId", "taskItemId"]),
];

fn spec(node_type: &str) -> Option<(&'static str, &'static [&'static str])> {
    TAGS.iter()
        .find(|(typ, _, _)| *typ == node_type)
        .map(|(_, tag, attrs)| (*tag, *attrs))
}

/// Opening tag for `node_type` with its non-null `attrs`. Mentions always carry all three
/// attributes because the web parser requires them.
pub(crate) fn open_tag(node_type: &str, attrs: Option<&Value>) -> Option<String> {
    let (tag, names) = spec(node_type)?;
    let mut out = format!("<{tag}");
    for name in names {
        let value = match attrs.and_then(|a| a.get(*name)) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None if node_type == "mention-@" => String::new(),
            Some(Value::Null) | None => continue,
            Some(other) => other.to_string(),
        };
        out.push_str(&format!(
            " data-{}=\"{}\"",
            kebab(name),
            escape_attr(&value)
        ));
    }
    out.push('>');
    Some(out)
}

pub(crate) fn close_tag(node_type: &str) -> Option<String> {
    spec(node_type).map(|(tag, _)| format!("</{tag}>"))
}

pub(crate) fn is_close_tag(html: &str, node_type: &str) -> bool {
    close_tag(node_type).is_some_and(|close| html.trim().eq_ignore_ascii_case(&close))
}

/// Parses an opening tag written by [`open_tag`] into its node type and attributes.
pub(crate) fn parse_open_tag(html: &str) -> Option<(&'static str, Map<String, Value>)> {
    let rest = html.trim().strip_prefix('<')?;
    let name_len = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    let (tag, mut rest) = rest.split_at(name_len);
    let (node_type, _, names) = TAGS.iter().find(|(_, t, _)| t.eq_ignore_ascii_case(tag))?;

    let mut found = Vec::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() || rest.starts_with('>') || rest.starts_with("/>") {
            break;
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim().to_ascii_lowercase();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|q| *q == '"' || *q == '\'')?;
        let end = after[1..].find(quote)? + 1;
        found.push((key, unescape_attr(&after[1..end])));
        rest = &after[end + 1..];
    }

    let mut attrs = Map::new();
    for name in *names {
        let key = format!("data-{}", kebab(name));
        if let Some((_, value)) = found.iter().find(|(k, _)| *k == key) {
            attrs.insert((*name).to_string(), typed(name, value));
        }
    }
    Some((node_type, attrs))
}

fn typed(name: &str, value: &str) -> Value {
    match name {
        "number" | "size" => value
            .parse::<serde_json::Number>()
            .map(Value::Number)
            .unwrap_or_else(|_| Value::String(value.to_string())),
        "checked" => match value {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::String(value.to_string()),
        },
        _ => Value::String(value.to_string()),
    }
}

fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn unescape_attr(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
