//! Load standalone local images and paint a portable two-pixels-per-cell preview.
//! `graphics` can cover it with the full-resolution picture.
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage, imageops::FilterType};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use readback_backend::files;
use std::{
    collections::HashMap,
    io::Cursor,
    path::{Component, Path, PathBuf},
    rc::Rc,
};

/// Enough for a full-width pane on a high-density display.
const MAX_WIDTH: u32 = 1920;
const MAX_HEIGHT: u32 = 1920;

/// A decoded image. A reloaded file gets a new one, so its old pixels can't be shown.
pub(super) struct Source {
    pub image: DynamicImage,
    pub opaque: bool,
}

impl Source {
    fn new(image: DynamicImage) -> Self {
        let opaque = !image.color().has_alpha() || image.to_rgba8().pixels().all(|p| p[3] == 255);
        Self { image, opaque }
    }
}

pub(super) struct Assets {
    dir: PathBuf,
    cache: HashMap<String, Option<Rc<Source>>>,
    previews: HashMap<String, Picture>,
    width: usize,
}

impl Assets {
    pub(super) fn new(document: &Path) -> Self {
        Self {
            dir: document.parent().unwrap_or(document).to_owned(),
            cache: HashMap::new(),
            previews: HashMap::new(),
            width: 0,
        }
    }

    fn load(dir: &Path, url: &str) -> Option<DynamicImage> {
        let relative = Path::new(url);
        if url.contains(':')
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return None;
        }
        let path = dir.join(relative).canonicalize().ok()?;
        if !path.starts_with(dir)
            || !path.is_file()
            || path.metadata().ok()?.len() > files::MAX_ASSET_BYTES
        {
            return None;
        }
        let asset = files::read_asset(&path).ok()?;
        let format = match asset.mime_type.as_str() {
            "image/png" => ImageFormat::Png,
            "image/jpeg" => ImageFormat::Jpeg,
            _ => return None,
        };
        let mut decoder = ImageReader::with_format(Cursor::new(asset.bytes), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(48 * 1024 * 1024);
        decoder.limits(limits);
        let image = decoder.decode().ok()?;
        Some(
            if image.width() > MAX_WIDTH || image.height() > MAX_HEIGHT {
                image.resize(MAX_WIDTH, MAX_HEIGHT, FilterType::Triangle)
            } else {
                image
            },
        )
    }

    pub(super) fn preview(
        &mut self,
        url: &str,
        width: usize,
        room: Option<usize>,
    ) -> Option<Picture> {
        if room.is_none() && self.width != width {
            self.previews.clear();
            self.width = width;
        }
        if room.is_none()
            && let Some(picture) = self.previews.get(url)
        {
            return Some(picture.clone());
        }
        // Bound both decode work and retained pixels per open document.
        if self.cache.len() >= 16 && !self.cache.contains_key(url) {
            return None;
        }
        let source = self
            .cache
            .entry(url.to_owned())
            .or_insert_with(|| Self::load(&self.dir, url).map(|i| Rc::new(Source::new(i))))
            .as_ref()?;
        let mut height = (width / 2).clamp(4, 48) as u32;
        if let Some(room) = room {
            // Fill the window, but stop at eight image pixels per half row.
            // Enlarging a small picture further shows no more detail.
            height = height.max((room as u32 * 2).min(source.image.height() / 8));
        }
        let pixels = source.image.thumbnail(width as u32, height).to_rgba8();
        let picture = Picture {
            pixels: Rc::new(pixels),
            source: Rc::clone(source),
        };
        if room.is_none() {
            self.previews.insert(url.to_owned(), picture.clone());
        }
        Some(picture)
    }
}

#[derive(Clone)]
pub(super) struct Picture {
    pixels: Rc<RgbaImage>,
    pub source: Rc<Source>,
}

impl Picture {
    pub(super) fn rows(&self) -> usize {
        self.pixels.height().div_ceil(2) as usize
    }

    /// The rows behind `count` cell rows in a copy `height` pixels tall, as an
    /// offset and a height.
    pub(super) fn crop(&self, first: usize, count: usize, height: u32) -> (u32, u32) {
        let at = |row: usize| (row as u64 * u64::from(height) / self.rows() as u64) as u32;
        let y = at(first);
        (y, (at(first + count) - y).max(1))
    }

    /// Leave translucent cells empty when the full picture `covers` them.
    /// Otherwise the preview would show through it.
    pub(super) fn paint(&self, buf: &mut Buffer, area: Rect, line: usize, covers: bool) {
        let paper = buf[(area.x, area.y)].bg;
        let start = self.rect(area.x, area.y, usize::from(area.width)).x;
        for col in 0..self.pixels.width() {
            let pixel = |row| {
                let Some(p) = self.pixels.get_pixel_checked(col, row) else {
                    return paper;
                };
                let Color::Rgb(r, g, b) = paper else {
                    return paper;
                };
                let alpha = u16::from(p[3]);
                let mix = |a: u8, b: u8| {
                    ((u16::from(a) * alpha + u16::from(b) * (255 - alpha)) / 255) as u8
                };
                Color::Rgb(mix(p[0], r), mix(p[1], g), mix(p[2], b))
            };
            let row = line as u32 * 2;
            let clear = |row| {
                self.pixels
                    .get_pixel_checked(col, row)
                    .is_some_and(|p| p[3] < 255)
            };
            if covers && (clear(row) || clear(row + 1)) {
                continue;
            }
            buf.set_string(
                start + col as u16,
                area.y,
                "▀",
                Style::new().fg(pixel(row)).bg(pixel(row + 1)),
            );
        }
    }

    pub(super) fn rect(&self, x: u16, y: u16, width: usize) -> Rect {
        Rect::new(
            x + (width.saturating_sub(self.pixels.width() as usize) / 2) as u16,
            y,
            self.pixels.width() as u16,
            self.rows() as u16,
        )
    }
}
