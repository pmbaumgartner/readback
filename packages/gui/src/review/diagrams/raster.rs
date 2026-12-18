//! A diagram's SVG drawn to pixels with resvg and the app's own fonts.
use anyhow::{Context as _, Result};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{self, ImageHrefResolver, fontdb},
};
use std::sync::{Arc, LazyLock};

/// Every face the app draws text with, prose's fallbacks included, so a label falls
/// back as prose does. `sans-serif` is Source Sans and `monospace` Companion Mono,
/// under the family names their files carry. No system fonts.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut db = fontdb::Database::new();
    for data in crate::theme::font_definitions().font_data.into_values() {
        db.load_font_source(fontdb::Source::Binary(data.font.clone()));
    }
    db.set_sans_serif_family("SourceSans3VF");
    db.set_monospace_family("Companion Mono Unison");
    Arc::new(db)
});

pub(super) fn fonts() -> &'static Arc<fontdb::Database> {
    &FONTS
}

/// Draws an SVG whose variables are already inlined at `[width, height]` pixels,
/// stretched to fill them.
pub(super) fn rasterize(svg: &str, [width, height]: [usize; 2]) -> Result<egui::ColorImage> {
    let options = usvg::Options {
        fontdb: FONTS.clone(),
        font_family: "sans-serif".to_owned(),
        // Pele writes no images; should one appear, it loads nothing.
        image_href_resolver: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).context("Could not read the diagram's SVG")?;
    let mut pixmap = Pixmap::new(
        u32::try_from(width).context("The diagram is too wide")?,
        u32::try_from(height).context("The diagram is too tall")?,
    )
    .context("Could not allocate the diagram's pixels")?;
    let size = tree.size();
    let transform =
        Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Ok(egui::ColorImage::from_rgba_premultiplied(
        [width, height],
        pixmap.data(),
    ))
}
