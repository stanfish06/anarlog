use std::panic::{AssertUnwindSafe, catch_unwind};

use mermaid_svg::Theme;

use crate::{Svg, cache::Cache, svg};

/// Diagrams are large, so fewer are kept than formulas.
static CACHE: Cache<(bool, String), Result<Svg, String>> = Cache::new(256);

/// Mermaid source to a fixed-size SVG in the light or dark Mermaid theme. Text stays `<text>` in
/// the system sans-serif, which GPUI's SVG renderer resolves against system fonts. Parse errors and
/// panics inside the renderer come back as the message to show.
pub fn render(source: &str, dark: bool) -> Result<Svg, String> {
    CACHE.get_or_insert_with((dark, source.to_owned()), || {
        catch_unwind(AssertUnwindSafe(|| {
            let mut theme = if dark {
                Theme::dark()
            } else {
                Theme::default_theme()
            };
            // Fixed width/height instead of the browser's fluid `width="100%"` envelope.
            theme.responsive = false;
            let document = mermaid_svg::render_with(source, &theme).map_err(|e| e.to_string())?;
            svg::scaled(&document, 0.0)
        }))
        .unwrap_or_else(|_| Err("the diagram could not be laid out".into()))
    })
}
