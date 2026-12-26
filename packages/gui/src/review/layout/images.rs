//! Images in Review: loaded from paths relative to the document, up to the backend's
//! asset limit, and drawn at their natural size within the column. An image that
//! cannot be shown stands as a bordered placeholder with its alt text.
use super::{Builder, Column, Deco, inline::Style};
use crate::theme::{
    reading::{BLOCK_GAP, PLACEHOLDER_INSET, PLACEHOLDER_PAD},
    stroke,
};
use egui::{Context, Id, Rect, Stroke, Vec2, pos2, vec2};
use readback_backend::files::read_asset;
use readback_core::mdast::Node;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub(super) fn is_image(n: &Node) -> bool {
    super::alt(n).is_some()
}

/// A decoded image's loader URI and natural size.
#[derive(Clone)]
struct Loaded {
    uri: String,
    size: Vec2,
}

/// Images read so far, by path and the file's modification time and length.
type Cache = HashMap<PathBuf, ((Option<SystemTime>, u64), Option<Loaded>)>;

/// The local file an image URL names, relative to the document's folder. Remote and
/// data URLs are not loaded.
pub(super) fn resolve(url: &str, base: Option<&Path>) -> Option<PathBuf> {
    let url = url.split(['#', '?']).next().unwrap_or("");
    let path = if let Some(rest) = url
        .strip_prefix("file://localhost")
        .or_else(|| url.strip_prefix("file://"))
    {
        PathBuf::from(super::super::url::decode(rest))
    } else if url.is_empty()
        || url
            .split_once(':')
            .is_some_and(|(scheme, _)| super::super::url::is_scheme(scheme))
    {
        return None;
    } else {
        let path = PathBuf::from(super::super::url::decode(url));
        if path.is_absolute() {
            path
        } else {
            base?.join(path)
        }
    };
    path.is_absolute().then_some(path)
}

/// Read an image through the backend's asset rules and hand its bytes to egui's loaders.
fn load(ctx: &Context, path: &Path) -> Option<Loaded> {
    let meta = std::fs::metadata(path).ok()?;
    let key = (meta.modified().ok(), meta.len());
    let cache_id = Id::NULL.with("review-images");
    // get_temp clones the entire map. Borrow it only for the lookup, including cached failures.
    if let Some(hit) = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Cache>(cache_id)
            .get(path)
            .filter(|(stamp, _)| *stamp == key)
            .map(|(_, loaded)| loaded.clone())
    }) {
        return hit;
    }
    let loaded = read_asset(path).ok().and_then(|asset| {
        // The size comes from the file itself, not egui's loaders: they decode on a
        // background thread, and layout needs it now. A size that arrived later would
        // move everything below the image.
        let size = if asset.mime_type == "image/svg+xml" {
            let tree = resvg::usvg::Tree::from_data(&asset.bytes, &resvg::usvg::Options::default())
                .ok()?;
            vec2(tree.size().width(), tree.size().height())
        } else {
            let (w, h) = image::ImageReader::new(std::io::Cursor::new(&asset.bytes))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()?;
            vec2(w as f32, h as f32)
        };
        // The extension tells egui's loaders how to decode it.
        let uri = format!("bytes://review-image{}", path.display());
        ctx.forget_image(&uri);
        ctx.include_bytes(uri.clone(), asset.bytes);
        Some(Loaded { uri, size })
    });
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Cache>(cache_id)
            .insert(path.to_owned(), (key, loaded.clone()));
    });
    loaded
}

impl Builder<'_> {
    /// Lay out an image on its own line; where the line starts.
    pub(super) fn image(&mut self, n: &Node, col: Column, nav: Option<usize>) -> f32 {
        let p = self.p;
        let alt = super::alt(n).unwrap_or_default().to_owned();
        let loaded = Self::url(n)
            .and_then(|url| resolve(url, self.index.base.as_deref()))
            .and_then(|path| load(self.ctx, &path));
        self.space(self.px(BLOCK_GAP));
        let top = self.at.y;
        if let Some(Loaded { uri, size }) = loaded {
            let scale = (col.w / size.x.max(1.0)).min(1.0);
            let rect = Rect::from_min_size(pos2(col.x, self.at.y), size * scale);
            self.decos.push(Deco::Image(rect, uri, alt));
            self.at.y = rect.max.y;
        } else {
            let y0 = self.at.y;
            let s = Style {
                color: p.text_muted,
                ..self.prose(p.text_muted)
            };
            self.text_block(
                std::slice::from_ref(n),
                s,
                Column {
                    x: col.x + self.px(PLACEHOLDER_INSET),
                    w: col.w - 2.0 * self.px(PLACEHOLDER_INSET),
                },
                nav,
            );
            let pad = self.px(PLACEHOLDER_PAD);
            let r = Rect::from_min_max(pos2(col.x, y0), pos2(col.x + col.w, self.at.y + 2.0 * pad));
            if let Some(run) = self.runs.last_mut() {
                run.pos.y += pad;
            }
            self.decos.push(Deco::Outline(
                r,
                Stroke::new(stroke::HAIRLINE, p.border_muted),
            ));
            self.at.y = r.max.y;
        }
        self.at.pending = self.px(BLOCK_GAP);
        top
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[test]
    fn replacing_an_image_invalidates_both_successes_and_failures() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chart.png");
        image::RgbaImage::new(32, 16).save(&path).unwrap();
        let first = super::load(&ctx, &path).unwrap();
        assert_eq!(first.size, egui::vec2(32.0, 16.0));
        assert_eq!(super::load(&ctx, &path).unwrap().size, first.size);

        std::fs::write(&path, b"broken").unwrap();
        assert!(super::load(&ctx, &path).is_none());
        assert!(super::load(&ctx, &path).is_none());
        image::RgbaImage::new(4, 9).save(&path).unwrap();
        assert_eq!(super::load(&ctx, &path).unwrap().size, egui::vec2(4.0, 9.0));
    }

    #[test]
    fn a_file_localhost_image_resolves_to_its_absolute_path() {
        assert_eq!(
            super::resolve("file://localhost/tmp/a%20b.png", None),
            Some(PathBuf::from("/tmp/a b.png"))
        );
    }
}
