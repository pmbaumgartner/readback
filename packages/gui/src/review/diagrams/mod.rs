//! Mermaid diagrams, drawn by Pele: `render` turns source into SVG and a size during
//! layout, and `texture` turns that into pixels at paint, each behind a cache.
mod colors;
mod engine;
mod raster;

use crate::theme::Palette;
use anyhow::Context as _;
use egui::{Context, Id, TextureHandle, TextureOptions, Theme, Vec2};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

/// The renders kept, and the bytes of textures kept, before the least recently used go.
const RENDERS: usize = 256;
const TEXTURE_BYTES: usize = 128 << 20;
const DAY_MS: u64 = 86_400_000;

/// A diagram as Pele drew it.
#[derive(Debug)]
pub(crate) struct Rendered {
    /// As Pele wrote it, variables unresolved.
    svg: String,
    size: Vec2,
    /// The diagram's accTitle, or "Mermaid diagram (flowchart)".
    name: String,
    /// The diagram's accDescr.
    description: Option<String>,
}

impl Rendered {
    /// Its natural size in points.
    pub(crate) fn size(&self) -> Vec2 {
        self.size
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

type Drawn = Result<Arc<Rendered>, Arc<anyhow::Error>>;

#[derive(Hash, PartialEq, Eq)]
struct RenderKey {
    source: String,
    max_width: u32,
    font_size: u32,
    day: u64,
}

/// A diagram (by its address, which the entry keeps alive), a scheme and a pixel size.
#[derive(Hash, PartialEq, Eq)]
struct TextureKey {
    diagram: usize,
    theme: Theme,
    pixels: [usize; 2],
}

struct Texture {
    handle: TextureHandle,
    _diagram: Arc<Rendered>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Caches {
    renders: HashMap<RenderKey, (Drawn, u64)>,
    textures: HashMap<TextureKey, Texture>,
    texture_bytes: usize,
    /// Advances on every lookup, to order entries by use.
    clock: u64,
}

impl Caches {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
}

/// Both caches, one per `Context`.
fn caches(ctx: &Context) -> Arc<Mutex<Caches>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Caches>>>(Id::NULL.with("review-diagrams"))
            .clone()
    })
}

/// The day, so a diagram that depends on today (a Gantt chart's today line) is drawn
/// again tomorrow, and the start of it in milliseconds since the epoch.
fn today() -> (u64, f64) {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let day = u64::try_from(ms).unwrap_or(u64::MAX) / DAY_MS;
    (day, (day * DAY_MS) as f64)
}

/// Mermaid `source` drawn by Pele for a column `max_width` wide at `font_size`. A
/// failure is kept like a success, so a broken diagram is tried once.
pub(crate) fn render(ctx: &Context, source: &str, max_width: f32, font_size: f32) -> Drawn {
    let (day, now) = today();
    let key = RenderKey {
        source: source.to_owned(),
        max_width: max_width.to_bits(),
        font_size: font_size.to_bits(),
        day,
    };
    let caches = caches(ctx);
    {
        let mut c = caches.lock();
        let used = c.tick();
        if let Some((drawn, stamp)) = c.renders.get_mut(&key) {
            *stamp = used;
            return drawn.clone();
        }
    }
    let drawn = engine::render(source, max_width, font_size, now)
        .context("Could not draw this diagram")
        .map(Arc::new)
        .map_err(Arc::new);
    let mut c = caches.lock();
    let used = c.tick();
    c.renders.insert(key, (drawn.clone(), used));
    if c.renders.len() > RENDERS
        && let Some(oldest) = c.renders.values().map(|(_, stamp)| *stamp).min()
    {
        c.renders.retain(|_, (_, stamp)| *stamp != oldest);
    }
    drawn
}

/// A diagram's pixels in a scheme, `pixels` across and down: the size it is drawn at.
/// A side over the GPU's limit scales both down, so a very tall diagram is drawn at a
/// lower resolution rather than refused.
pub(crate) fn texture(
    ctx: &Context,
    rendered: &Arc<Rendered>,
    theme: Theme,
    pixels: [usize; 2],
) -> anyhow::Result<TextureHandle> {
    let pixels = fit(pixels, ctx.input(|i| i.max_texture_side));
    let key = TextureKey {
        diagram: Arc::as_ptr(rendered) as usize,
        theme,
        pixels,
    };
    let caches = caches(ctx);
    {
        let mut c = caches.lock();
        let used = c.tick();
        if let Some(texture) = c.textures.get_mut(&key) {
            texture.used = used;
            return Ok(texture.handle.clone());
        }
    }
    let svg = colors::inline_vars(&rendered.svg, Palette::of(theme));
    let image = raster::rasterize(&svg, pixels).context("Could not draw this diagram")?;
    let handle = ctx.load_texture("review-diagram", image, TextureOptions::LINEAR);
    let bytes = pixels[0] * pixels[1] * 4;
    let mut c = caches.lock();
    let used = c.tick();
    c.texture_bytes += bytes;
    c.textures.insert(
        key,
        Texture {
            handle: handle.clone(),
            _diagram: rendered.clone(),
            bytes,
            used,
        },
    );
    // Dropping a handle frees its texture.
    while c.texture_bytes > TEXTURE_BYTES && c.textures.len() > 1 {
        let Some(oldest) = c.textures.values().map(|t| t.used).min() else {
            break;
        };
        let mut freed = 0;
        c.textures.retain(|_, t| {
            let keep = t.used != oldest;
            if !keep {
                freed += t.bytes;
            }
            keep
        });
        c.texture_bytes -= freed;
    }
    Ok(handle)
}

/// `pixels` scaled down, keeping their aspect, so neither side passes `max`.
fn fit([width, height]: [usize; 2], max: usize) -> [usize; 2] {
    let (width, height) = (width.max(1), height.max(1));
    let longest = width.max(height);
    if longest <= max {
        return [width, height];
    }
    let scale = max as f64 / longest as f64;
    let side = |v: usize| ((v as f64 * scale).floor() as usize).clamp(1, max);
    [side(width), side(height)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flowchart_renders_and_rasterizes_and_a_broken_one_fails() {
        let ctx = Context::default();
        let source = "flowchart LR\n  A[Mermaid text] --> B[SVG]";
        let rendered = render(&ctx, source, 640.0, 15.0).unwrap();
        assert!(rendered.svg.starts_with("<svg"));
        assert!(rendered.size().x > 0.0 && rendered.size().y > 0.0);
        assert_eq!(rendered.name(), "Mermaid diagram (flowchart)");
        assert_eq!(rendered.description(), None);
        assert!(render(&ctx, "flowchart LR\n  A --> ", 640.0, 15.0).is_err());

        let texture = texture(&ctx, &rendered, Theme::Dark, [300, 120]).unwrap();
        assert_eq!(texture.size(), [300, 120]);
    }

    #[test]
    fn fit_keeps_the_aspect_within_the_limit() {
        assert_eq!(fit([300, 120], 2048), [300, 120]);
        assert_eq!(fit([1000, 8000], 2048), [256, 2048]);
        assert_eq!(fit([0, 10], 2048), [1, 10]);
    }
}
