use std::ops::Range;
use std::sync::{Arc, LazyLock};

use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;
use two_face::theme::EmbeddedThemeName;

use crate::{CodeStyle, cache::Cache};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
static LIGHT: LazyLock<Theme> = LazyLock::new(|| {
    two_face::theme::extra()
        .get(EmbeddedThemeName::InspiredGithub)
        .clone()
});
static DARK: LazyLock<Theme> = LazyLock::new(|| {
    two_face::theme::extra()
        .get(EmbeddedThemeName::OneHalfDark)
        .clone()
});

pub type Spans = Arc<[(Range<usize>, CodeStyle)]>;
static CACHE: Cache<(bool, String, String), Spans> = Cache::new(4000);

/// Byte ranges of `code` with their theme colors. Unknown or missing languages get no spans, so the
/// block renders in the preview's plain code color.
pub fn highlight(code: &str, lang: &str, dark: bool) -> Spans {
    CACHE.get_or_insert_with((dark, lang.to_owned(), code.to_owned()), || {
        spans(code, lang, dark).unwrap_or_else(|| Arc::from([]))
    })
}

fn spans(code: &str, lang: &str, dark: bool) -> Option<Spans> {
    if lang.is_empty() {
        return None;
    }
    let syntax = SYNTAXES.find_syntax_by_token(lang)?;
    let theme = if dark { &*DARK } else { &*LIGHT };
    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut out = Vec::new();
    let mut offset = 0;
    for line in LinesWithEndings::from(code) {
        for (style, text) in highlighter.highlight_line(line, &SYNTAXES).ok()? {
            let color = style.foreground;
            out.push((
                offset..offset + text.len(),
                CodeStyle {
                    color: (u32::from(color.r) << 16)
                        | (u32::from(color.g) << 8)
                        | u32::from(color.b),
                    bold: style.font_style.contains(FontStyle::BOLD),
                    italic: style.font_style.contains(FontStyle::ITALIC),
                },
            ));
            offset += text.len();
        }
    }
    Some(Arc::from(out))
}
