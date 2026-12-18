use markdown::mdast;

use crate::from_md::{md_to_tiptap_json, parse_options};

/// Serializes mdast to Markdown with as few backslash escapes as possible.
///
/// The serializer escapes every character that could start markup (`snake\_case`,
/// `a \* b`), which makes notes hard to read and edit as Markdown. Less escaped
/// variants are kept only when they parse to the same HTML and the same TipTap JSON as
/// the fully escaped output, so dropping an escape never changes the content.
pub fn mdast_to_markdown(node: &mdast::Node) -> Result<String, String> {
    let escaped = mdast_util_to_markdown::to_markdown_with_options(
        node,
        &mdast_util_to_markdown::Options {
            bullet: '-',
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;

    let Some(reference) = fingerprint(&escaped) else {
        return Ok(escaped);
    };
    for candidate in [
        unescape(&escaped, |_| true),
        unescape(&escaped, needless_escape),
    ] {
        if candidate != escaped && fingerprint(&candidate).as_ref() == Some(&reference) {
            return Ok(candidate);
        }
    }
    Ok(escaped)
}

fn fingerprint(md: &str) -> Option<(String, serde_json::Value)> {
    let options = markdown::Options {
        parse: parse_options(),
        compile: markdown::CompileOptions {
            allow_dangerous_html: true,
            allow_dangerous_protocol: true,
            ..markdown::CompileOptions::gfm()
        },
    };
    let html = markdown::to_html_with_options(md, &options).ok()?;
    Some((html, md_to_tiptap_json(md).ok()?))
}

/// An escape and its surroundings on the current line.
struct Escape<'a> {
    line_before: &'a str,
    prev: Option<char>,
    c: char,
    next: Option<char>,
}

/// Escapes that rarely change meaning: punctuation mid-line, `_` inside a word, and
/// `*`/`_` between spaces. The fingerprint check rejects any mistake.
fn needless_escape(e: &Escape) -> bool {
    let spaced = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let at_line_start = e
        .line_before
        .chars()
        .all(|c| c.is_whitespace() || c == '>' || c.is_ascii_digit());
    match e.c {
        '_' => {
            (e.prev.is_some_and(char::is_alphanumeric) && e.next.is_some_and(char::is_alphanumeric))
                || (spaced(e.prev) && spaced(e.next))
        }
        '*' => spaced(e.prev) && spaced(e.next) && !at_line_start,
        '#' | '-' | '+' | '>' | '.' | ')' => !at_line_start,
        '!' | '(' | '{' | '}' => true,
        // In `\=\=` escaping the second `=` is enough to keep it from pairing.
        '=' => e.next == Some('\\'),
        _ => false,
    }
}

/// Removes backslash escapes that `keep_out` accepts, leaving code spans, fenced code,
/// and math blocks untouched because backslashes there are literal.
fn unescape(md: &str, keep_out: impl Fn(&Escape) -> bool) -> String {
    let mut out = String::with_capacity(md.len());
    let mut fence: Option<String> = None;

    for (index, line) in md.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let body = line.trim_start_matches(|c: char| c.is_whitespace() || c == '>');
        let marker: String = body
            .chars()
            .take_while(|c| matches!(c, '`' | '~' | '$'))
            .collect();
        match &fence {
            Some(open) => {
                if body.trim_end() == open {
                    fence = None;
                }
                out.push_str(line);
                continue;
            }
            None if marker.len() >= 2 && (marker.len() >= 3 || marker == "$$") => {
                let ch = marker.chars().next().expect("not empty");
                let run: String = marker.chars().take_while(|c| *c == ch).collect();
                fence = Some(run);
                out.push_str(line);
                continue;
            }
            None => {}
        }

        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut line_before = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '`' {
                // Copy a code span verbatim up to the closing run of the same length.
                let run = chars[i..].iter().take_while(|c| **c == '`').count();
                let close = (i + run..chars.len()).find(|&j| {
                    chars[j..].iter().take_while(|c| **c == '`').count() == run
                        && (j == 0 || chars[j - 1] != '`')
                });
                let end = close.map_or(i + run, |j| j + run);
                out.extend(&chars[i..end]);
                line_before += chars[i..end].iter().map(|c| c.len_utf8()).sum::<usize>();
                i = end;
                continue;
            }
            if c == '\\'
                && let Some(&next) = chars.get(i + 1)
                && is_markdown_escapable(next)
            {
                let escape = Escape {
                    line_before: &line[..line_before],
                    prev: i.checked_sub(1).map(|p| chars[p]),
                    c: next,
                    next: chars.get(i + 2).copied(),
                };
                if keep_out(&escape) {
                    out.push(next);
                } else {
                    out.push(c);
                    out.push(next);
                }
                line_before += c.len_utf8() + next.len_utf8();
                i += 2;
                continue;
            }
            out.push(c);
            line_before += c.len_utf8();
            i += 1;
        }
    }

    out
}

fn is_markdown_escapable(c: char) -> bool {
    matches!(
        c,
        '\\' | '`'
            | '*'
            | '_'
            | '{'
            | '}'
            | '['
            | ']'
            | '('
            | ')'
            | '#'
            | '+'
            | '-'
            | '.'
            | '!'
            | '|'
            | '<'
            | '>'
            | '~'
            | '='
            | '$'
            | '&'
    )
}
