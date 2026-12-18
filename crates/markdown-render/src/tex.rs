//! amsmath layer over RaTeX, ported from the reference preview's `tex.ts`. RaTeX renders one
//! formula at a time and has no \label/\eqref, no document-wide \DeclareMathOperator and no
//! multline/flalign, so this module adds them at the document level:
//!   1. `extract_definitions`: pull \newcommand/\def/\DeclareMathOperator out of math into one
//!      macro table that applies to every formula in the note.
//!   2. `number_block`: number display environments the way amsmath does (per row for
//!      align/gather, one number for equation/multline, none for starred environments or rows with
//!      \nonumber/\notag) by appending explicit \tag{n}, and record \label -> number.
//!   3. `resolve_refs`: replace \eqref/\ref inside math with the recorded numbers.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use regex::Regex;

/// Macro name (with backslash) -> replacement body. Ordered so its signature is stable.
pub type Macros = BTreeMap<String, String>;

/// Display environments recognised at the start of a Markdown line, with or without `*`.
const DISPLAY_ENVS: [&str; 9] = [
    "equation",
    "align",
    "gather",
    "multline",
    "alignat",
    "flalign",
    "eqnarray",
    "math",
    "displaymath",
];

pub fn is_display_env(name: &str) -> bool {
    DISPLAY_ENVS.contains(&name.strip_suffix('*').unwrap_or(name))
}

/// Environments that number each row unless starred.
const PER_ROW: [&str; 5] = ["align", "gather", "alignat", "flalign", "eqnarray"];
/// Environments that number the whole block once unless starred.
const SINGLE: [&str; 2] = ["equation", "multline"];

/// Environment each source environment renders as. Always the unnumbered form: numbers come from
/// explicit \tag. `None` renders the body as a plain display formula.
fn render_as(base: &str) -> Option<&'static str> {
    match base {
        "align" | "flalign" | "eqnarray" => Some("align*"),
        // Approximation: multline lines are centred, not staggered left/right.
        "gather" | "multline" => Some("gather*"),
        "alignat" => Some("alignat*"),
        _ => None,
    }
}

/// Reads a balanced `{...}` group whose `{` is at byte `i`. Returns the inner text and the index
/// after the closing `}`.
pub fn read_group(s: &str, i: usize) -> Option<(&str, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            // Skip the escaped character, including \{ and \}.
            b'\\' => j += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&s[i + 1..j], j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn skip_space(s: &str, mut i: usize) -> usize {
    let bytes = s.as_bytes();
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Reads a command name either bare or braced: `\R` or `{\R}`.
fn read_name(s: &str, i: usize) -> Option<(String, usize)> {
    static BRACED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\[a-zA-Z@]+$|^\\.$").unwrap());
    static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\(?:[a-zA-Z@]+|.)").unwrap());
    let i = skip_space(s, i);
    if s.as_bytes().get(i) == Some(&b'{') {
        let (inner, end) = read_group(s, i)?;
        let name = inner.trim();
        return BRACED.is_match(name).then(|| (name.to_owned(), end));
    }
    let m = BARE.find(&s[i..])?;
    Some((m.as_str().to_owned(), i + m.end()))
}

static DEF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(newcommand|renewcommand|providecommand|DeclareMathOperator|def)(\*?)").unwrap()
});
static DEF_PARAMS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\s*#\d)*\s*$").unwrap());

/// Removes macro definitions from `tex`, adding them to `macros`, and returns the remaining TeX.
/// Supports \newcommand{\x}[n]{body} (optional-argument defaults are dropped), \def\x#1{body},
/// and \DeclareMathOperator{\x}{text} with its starred (limits) form.
pub fn extract_definitions(tex: &str, macros: &mut Macros) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut from = 0;
    while let Some(m) = DEF_RE.captures_at(tex, from) {
        let whole = m.get(0).unwrap();
        from = whole.end();
        let cmd = &m[1];
        let star = &m[2];
        let mut i = whole.end();
        // \newcommandx-style longer names: the match must end at a non-letter.
        if tex.as_bytes().get(i).is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let Some((name, after)) = read_name(tex, i) else {
            continue;
        };
        i = after;
        let body = match cmd {
            "DeclareMathOperator" => {
                let Some((text, end)) = read_group(tex, skip_space(tex, i)) else {
                    continue;
                };
                i = end;
                format!("\\operatorname{star}{{{text}}}")
            }
            "def" => {
                // Parameter text (#1#2...) up to the body's opening brace.
                let Some(open) = tex[i..].find('{').map(|offset| i + offset) else {
                    continue;
                };
                if !DEF_PARAMS.is_match(&tex[i..open]) {
                    continue;
                }
                let Some((text, end)) = read_group(tex, open) else {
                    continue;
                };
                i = end;
                text.to_owned()
            }
            _ => {
                // Argument count, then an optional-argument default: RaTeX infers the count from
                // #n in the body, and defaults are unsupported, so both are skipped.
                for _ in 0..2 {
                    i = skip_space(tex, i);
                    if tex.as_bytes().get(i) == Some(&b'[') {
                        match tex[i..].find(']') {
                            Some(close) => i += close + 1,
                            None => break,
                        }
                    }
                }
                let Some((text, end)) = read_group(tex, skip_space(tex, i)) else {
                    continue;
                };
                i = end;
                text.to_owned()
            }
        };
        if cmd != "providecommand" || !macros.contains_key(&name) {
            macros.insert(name, body);
        }
        out.push_str(&tex[last..whole.start()]);
        last = i;
        from = i;
    }
    out.push_str(&tex[last..]);
    out
}

/// Stable string for a macro table; part of the render cache key.
pub fn macro_signature(macros: &Macros) -> String {
    macros
        .iter()
        .map(|(name, body)| format!("{name}={body}"))
        .collect::<Vec<_>>()
        .join("\u{1}")
}

#[derive(Debug, PartialEq)]
pub struct Row<'a> {
    pub content: &'a str,
    /// The row's trailing separator: `\\`, `\\[4pt]`, or empty for the last row.
    pub sep: &'a str,
}

/// Splits an environment body at top-level `\\` (outside braces and nested environments).
pub fn split_rows(body: &str) -> Vec<Row<'_>> {
    static ENV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\\(begin|end)\{[^}]*\}").unwrap());
    static SEP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\\\\(\*?)(\s*\[[^\]]*\])?").unwrap());
    let bytes = body.as_bytes();
    let mut rows = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'\\' => {
                let rest = &body[i..];
                if let Some(env) = ENV.captures(rest) {
                    depth += if &env[1] == "begin" { 1 } else { -1 };
                    i += env[0].len() - 1;
                } else if rest.starts_with("\\\\") && depth == 0 {
                    let sep = SEP.find(rest).unwrap().as_str();
                    rows.push(Row {
                        content: &body[start..i],
                        sep: &body[i..i + sep.len()],
                    });
                    i += sep.len() - 1;
                    start = i + 1;
                } else {
                    // Skip the escaped character (e.g. \{ or \%).
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    rows.push(Row {
        content: body.get(start..).unwrap_or(""),
        sep: "",
    });
    // A trailing `\\` leaves an empty last row; LaTeX does not number it.
    if rows.len() > 1 && rows.last().is_some_and(|row| row.content.trim().is_empty()) {
        rows.pop();
        if let Some(row) = rows.last_mut() {
            row.sep = "";
        }
    }
    rows
}

static LABEL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\label\s*\{([^}]*)\}").unwrap());
static NOTAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\(nonumber|notag)\b").unwrap());
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\tag\*?\s*\{([^}]*)\}").unwrap());
static TRAILING_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\tag\*?\{[^}]*\}\s*$").unwrap());

/// Equation counter and label -> number, shared by all display blocks of one note.
#[derive(Debug, Default)]
pub struct Numbering {
    pub counter: usize,
    pub labels: HashMap<String, String>,
}

/// Turns one display-math block into RaTeX-ready TeX with explicit tags. `env` is the environment
/// name (`align*`, `equation`, ...) or `None` for `$$...$$` / `\[...\]`. Returns the TeX and the
/// labels the block defines (anchors for \eqref links).
pub fn number_block(env: Option<&str>, body: &str, state: &mut Numbering) -> (String, Vec<String>) {
    let starred = env.is_none_or(|env| env.ends_with('*'));
    let base = env.map(|env| env.strip_suffix('*').unwrap_or(env));
    let mut labels = Vec::new();
    let mut args = String::new();
    let mut body = body;
    if base == Some("alignat")
        && let Some((count, end)) = read_group(body, skip_space(body, 0))
    {
        args = format!("{{{count}}}");
        body = &body[end..];
    }

    // amsmath numbering for one unit: a row, or the whole block for equation/multline.
    let mut tag_unit = |unit: &str, numbered: bool| {
        let keys: Vec<String> = LABEL_RE
            .captures_iter(unit)
            .map(|m| m[1].trim().to_owned())
            .collect();
        let mut text = LABEL_RE.replace_all(unit, "").into_owned();
        let explicit = TAG_RE.captures(&text).map(|m| m[1].to_owned());
        let mut value = explicit.clone();
        if NOTAG_RE.is_match(&text) {
            text = NOTAG_RE.replace_all(&text, "").into_owned();
            value = None;
        } else if explicit.is_none() && numbered {
            state.counter += 1;
            let n = state.counter.to_string();
            text = format!("{} \\tag{{{n}}}", text.trim_end());
            value = Some(n);
        }
        for key in keys {
            // Labels on unnumbered units resolve to "??", as in LaTeX.
            state
                .labels
                .entry(key.clone())
                .or_insert_with(|| value.clone().unwrap_or_else(|| "??".into()));
            labels.push(key);
        }
        text
    };

    let inner = match base {
        Some(base) if PER_ROW.contains(&base) => split_rows(body)
            .iter()
            .map(|row| tag_unit(row.content, !starred) + row.sep)
            .collect::<String>(),
        Some("multline") => {
            // One number for the block, placed on the last line.
            let rows = split_rows(body);
            let whole = rows
                .iter()
                .map(|row| row.content)
                .collect::<Vec<_>>()
                .join("\n");
            let tagged = tag_unit(&whole, !starred);
            let tag = TRAILING_TAG
                .find(&tagged)
                .map_or(String::new(), |m| m.as_str().to_owned());
            let last = rows.len() - 1;
            rows.iter()
                .enumerate()
                .map(|(index, row)| {
                    let clean = LABEL_RE.replace_all(row.content, "");
                    let clean = NOTAG_RE.replace_all(&clean, "");
                    let clean = TAG_RE.replace(&clean, "").into_owned();
                    clean + if index == last { tag.as_str() } else { row.sep }
                })
                .collect()
        }
        _ => tag_unit(
            body,
            !starred && base.is_some_and(|base| SINGLE.contains(&base)),
        ),
    };

    let tex = match base.and_then(render_as) {
        Some(target) => format!("\\begin{{{target}}}{args}{inner}\\end{{{target}}}"),
        None => inner,
    };
    (tex, labels)
}

/// Text an \eqref (`(n)`) or \ref (`n`) shows; `??` for unknown labels, as in LaTeX.
pub fn ref_text(eqref: bool, number: Option<&str>) -> String {
    let number = number.unwrap_or("??");
    if eqref {
        format!("({number})")
    } else {
        number.to_owned()
    }
}

/// Replaces \eqref{k} and \ref{k} inside math with the recorded numbers. Math renders to an image,
/// so references inside formulas are plain text; references in prose are links.
pub fn resolve_refs(tex: &str, labels: &HashMap<String, String>) -> String {
    static REF_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\(eqref|ref)\s*\{([^}]*)\}").unwrap());
    REF_RE
        .replace_all(tex, |m: &regex::Captures| {
            let number = labels.get(m[2].trim()).map(String::as_str);
            format!("\\text{{{}}}", ref_text(&m[1] == "eqref", number))
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(tex: &str) -> Vec<String> {
        Regex::new(r"\\tag\{(\d+)\}")
            .unwrap()
            .captures_iter(tex)
            .map(|m| m[1].to_owned())
            .collect()
    }

    #[test]
    fn split_rows_splits_at_top_level_row_breaks_only() {
        let rows = split_rows(r"a &= \frac{1}{2} \\[4pt] b &= \begin{cases}x \\ y\end{cases} \\");
        let contents: Vec<&str> = rows.iter().map(|row| row.content.trim()).collect();
        assert_eq!(
            contents,
            [r"a &= \frac{1}{2}", r"b &= \begin{cases}x \\ y\end{cases}"]
        );
        assert_eq!(rows[0].sep, r"\\[4pt]");
    }

    #[test]
    fn align_numbers_each_row_skipping_nonumber_and_records_labels() {
        let mut state = Numbering::default();
        let (tex, _) = number_block(
            Some("align"),
            r"a &= b \label{one} \\ c &= d \nonumber \\ e &= f \label{three}",
            &mut state,
        );
        assert!(tex.starts_with(r"\begin{align*}"));
        assert_eq!(tags(&tex), ["1", "2"]);
        assert_eq!(state.labels["one"], "1");
        assert_eq!(state.labels["three"], "2");
    }

    #[test]
    fn starred_envs_and_dollars_are_unnumbered_but_explicit_tags_are_labelled() {
        let mut state = Numbering::default();
        let (tex, _) = number_block(Some("align*"), r"a &= b \\ c &= d", &mut state);
        assert!(!tex.contains(r"\tag"));
        number_block(None, r"x \tag{A} \label{a}", &mut state);
        number_block(Some("equation"), r"y \label{y}", &mut state);
        assert_eq!(state.labels["a"], "A");
        assert_eq!(state.labels["y"], "1");
    }

    #[test]
    fn multline_gets_one_number_on_its_last_line() {
        let (tex, _) = number_block(
            Some("multline"),
            r"a + b \\ + c \label{m}",
            &mut Numbering::default(),
        );
        assert_eq!(tex.matches(r"\tag").count(), 1);
        assert!(tex.trim().ends_with(r"\tag{1}\end{gather*}"));
    }

    #[test]
    fn resolve_refs_shows_numbers_and_question_marks_for_unknown_labels() {
        let labels = HashMap::from([("eq:a".to_owned(), "3".to_owned())]);
        assert_eq!(
            resolve_refs(r"\eqref{eq:a} \ref{eq:a}", &labels),
            r"\text{(3)} \text{3}"
        );
        assert_eq!(resolve_refs(r"\eqref{nope}", &labels), r"\text{(??)}");
    }

    #[test]
    fn extract_definitions_handles_newcommand_args_def_and_starred_operators() {
        let mut macros = Macros::new();
        let rest = extract_definitions(
            r"\newcommand{\R}{\mathbb{R}} \renewcommand\norm[1]{\lVert #1 \rVert} \def\pair#1#2{(#1,#2)} \DeclareMathOperator*{\argmax}{arg\,max} x",
            &mut macros,
        );
        assert_eq!(rest.trim(), "x");
        assert_eq!(
            macros,
            Macros::from([
                (r"\R".into(), r"\mathbb{R}".into()),
                (r"\norm".into(), r"\lVert #1 \rVert".into()),
                (r"\pair".into(), "(#1,#2)".into()),
                (r"\argmax".into(), r"\operatorname*{arg\,max}".into()),
            ])
        );
    }
}
