use std::panic::{AssertUnwindSafe, catch_unwind};

use ratex_layout::{LayoutOptions, layout, to_display_list, validate_layout};
use ratex_parser::{macro_expander::MacroDefinition, parser::Parser};
use ratex_svg::{SvgOptions, render_to_svg};
use ratex_types::{color::Color, math_style::MathStyle};

use crate::{Svg, cache::Cache, svg};

/// Pixels per em for formulas: KaTeX draws math at 1.21em of the surrounding text, and the
/// preview's body text is 15px.
pub const EM_PX: f32 = 18.0;

type Key = (bool, u32, String, String);
static CACHE: Cache<Key, Result<Svg, String>> = Cache::new(4000);

/// Renders TeX to a self-contained SVG (glyphs as outlines, so no KaTeX fonts are needed where it
/// is drawn). `signature` identifies `macros` in the cache key. Errors, including panics inside
/// RaTeX, come back as the message to show in place of the formula.
pub fn render(
    tex: &str,
    display: bool,
    macros: &crate::tex::Macros,
    signature: &str,
    color: u32,
) -> Result<Svg, String> {
    let key = (display, color, signature.to_owned(), tex.to_owned());
    CACHE.get_or_insert_with(key, || {
        catch_unwind(AssertUnwindSafe(|| {
            render_uncached(tex, display, macros, color)
        }))
        .unwrap_or_else(|_| Err("the formula could not be laid out".into()))
    })
}

fn render_uncached(
    tex: &str,
    display: bool,
    macros: &crate::tex::Macros,
    color: u32,
) -> Result<Svg, String> {
    let mut parser = Parser::new(tex);
    for (name, body) in macros {
        parser
            .gullet
            .set_macro(name.clone(), MacroDefinition::Text(body.clone()));
    }
    let ast = parser.parse().map_err(|error| error.message)?;
    let style = if display {
        MathStyle::Display
    } else {
        MathStyle::Text
    };
    let [r, g, b] = [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32 / 255.0);
    let options = LayoutOptions::default()
        .with_style(style)
        .with_color(Color::rgb(r, g, b));
    let tree = layout(&ast, &options);
    validate_layout(&tree)?;
    let list = to_display_list(&tree);
    let em = f64::from(EM_PX);
    let document = render_to_svg(
        &list,
        &SvgOptions {
            font_size: em,
            padding: 0.0,
            // RaTeX's default stroke is 1.5 units at 40 units per em.
            stroke_width: 1.5 * em / 40.0,
            embed_glyphs: true,
            font_dir: String::new(),
        },
    );
    svg::scaled(&document, list.depth as f32 * EM_PX)
}
