use std::sync::{Arc, LazyLock};

use regex::Regex;

use crate::Svg;

/// SVGs are emitted at this multiple of their logical size: GPUI rasterizes an SVG image at its
/// intrinsic size, so drawing it at half size stays sharp on 2x displays.
pub const SCALE: f32 = 2.0;

/// Rewrites the root `<svg>`'s width and height to `SCALE` times its logical size, which comes
/// from the existing width/height or, failing that, the viewBox.
pub fn scaled(svg: &str, depth: f32) -> Result<Svg, String> {
    static ROOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<svg\b[^>]*>").unwrap());
    static WIDTH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\swidth="([0-9.]+)(?:px)?""#).unwrap());
    static HEIGHT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\sheight="([0-9.]+)(?:px)?""#).unwrap());
    static VIEW_BOX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\sviewBox="\s*[-0-9.]+[\s,]+[-0-9.]+[\s,]+([0-9.]+)[\s,]+([0-9.]+)\s*""#)
            .unwrap()
    });
    static SIZE_ATTR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\s(?:width|height)="[^"]*""#).unwrap());
    let root = ROOT.find(svg).ok_or("not an SVG document")?;
    let tag = root.as_str();
    let number = |re: &Regex| re.captures(tag).and_then(|m| m[1].parse::<f32>().ok());
    let view_box = VIEW_BOX
        .captures(tag)
        .and_then(|m| Some((m[1].parse::<f32>().ok()?, m[2].parse::<f32>().ok()?)));
    let (width, height) = match (number(&WIDTH), number(&HEIGHT), view_box) {
        (Some(width), Some(height), _) => (width, height),
        (_, _, Some(size)) => size,
        _ => return Err("SVG has no size".into()),
    };
    if !(width > 0.0 && height > 0.0) {
        return Err("SVG has no size".into());
    }
    let stripped = SIZE_ATTR.replace_all(tag, "");
    let open = stripped.trim_end_matches('>').trim_end_matches('/');
    let mut sized = format!(
        "{open} width=\"{}\" height=\"{}\"",
        width * SCALE,
        height * SCALE
    );
    if !open.contains("viewBox") {
        sized.push_str(&format!(" viewBox=\"0 0 {width} {height}\""));
    }
    sized.push('>');
    let data = format!("{}{sized}{}", &svg[..root.start()], &svg[root.end()..]);
    Ok(Svg {
        data: Arc::from(data.into_bytes()),
        width,
        height,
        depth,
    })
}
