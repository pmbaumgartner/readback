//! Pele in QuickJS: Mermaid source in, SVG and size out. The only code that knows Pele,
//! whose bytecode `readback_pele` holds.
use super::{Rendered, raster};
use anyhow::{Context as _, Result, anyhow, bail};
use egui::vec2;
use readback_pele::PELE;
use resvg::usvg::{
    fontdb::{Family, Query, Style},
    roxmltree,
};
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Module, Object, Runtime};
use skrifa::{FontRef, MetadataProvider, instance::Size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

/// The bounds on one render. Pele's own limits (source and output size, edges) stay at
/// their defaults.
const MEMORY_LIMIT: usize = 64 << 20;
const STACK_LIMIT: usize = 512 << 10;
const TIME_LIMIT: Duration = Duration::from_secs(2);

/// The measurer's style flags, as Pele passes them.
const BOLD: i32 = 1;
const ITALIC: i32 = 2;
const MONO: i32 = 4;
const SUB: i32 = 8;
const SUP: i32 = 16;
/// Sub- and superscripts are drawn `font-size: smaller`.
const SMALLER: f32 = 1.2;
/// The width of a character no face has, as a share of the size.
const MISSING: f32 = 0.5;

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

/// A runtime with Pele's module loaded, and its time bound.
struct Engine {
    context: Context,
    /// When the running render must stop; `None` between renders.
    deadline: Rc<Cell<Option<Instant>>>,
    /// Whether the interrupt handler stopped the last render.
    interrupted: Rc<Cell<bool>>,
}

/// How a render ended.
enum Outcome {
    Drawn(Rendered),
    /// Pele refused the diagram, with its message. The engine is fine.
    Refused(String),
    /// A bound was hit or the engine broke; it may be half updated.
    Broke(anyhow::Error),
}

impl Engine {
    fn new() -> Result<Self> {
        let runtime = Runtime::new().context("Could not start QuickJS")?;
        runtime.set_memory_limit(MEMORY_LIMIT);
        runtime.set_max_stack_size(STACK_LIMIT);
        runtime.set_loader(PELE, PELE);
        let deadline = Rc::new(Cell::new(None::<Instant>));
        let interrupted = Rc::new(Cell::new(false));
        let (d, i) = (deadline.clone(), interrupted.clone());
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let stop = d.get().is_some_and(|at| Instant::now() >= at);
            if stop {
                i.set(true);
            }
            stop
        })));
        let context = Context::full(&runtime).context("Could not start QuickJS")?;
        // Load Pele now, so the time bound covers only renders.
        context
            .with(|ctx| {
                Module::import(&ctx, "pele")
                    .and_then(|p| p.finish::<Object>())
                    .catch(&ctx)
                    .map(drop)
                    .map_err(|e| anyhow!("{e}"))
            })
            .context("Could not load Pele")?;
        Ok(Self {
            context,
            deadline,
            interrupted,
        })
    }

    fn run(&self, source: &str, max_width: f32, font_size: f32, now: f64) -> Outcome {
        self.interrupted.set(false);
        self.deadline.set(Some(Instant::now() + TIME_LIMIT));
        let outcome = self.context.with(|ctx| {
            match call(&ctx, source, max_width, font_size, now).catch(&ctx) {
                Ok((svg, width, height, kind)) => {
                    describe(svg, width, height, &kind).map_or_else(Outcome::Broke, Outcome::Drawn)
                }
                Err(_) if self.interrupted.get() => {
                    Outcome::Broke(anyhow!("it took longer than {} s", TIME_LIMIT.as_secs()))
                }
                Err(CaughtError::Exception(e))
                    if e.get::<_, String>("name").is_ok_and(|n| n == "PeleError") =>
                {
                    Outcome::Refused(readable(&e.message().unwrap_or_default()))
                }
                Err(CaughtError::Exception(e)) => {
                    Outcome::Broke(anyhow!("{}", e.message().unwrap_or_default()))
                }
                Err(e) => Outcome::Broke(anyhow!("{e}")),
            }
        });
        self.deadline.set(None);
        outcome
    }
}

/// Pele's message without its parser's list of expected tokens, which names the grammar's
/// terminals ('SQE', 'TAGSTART') rather than anything an author wrote.
fn readable(message: &str) -> String {
    let lines: Vec<&str> = message
        .lines()
        .filter(|line| !line.starts_with("Expecting "))
        .collect();
    lines.join("\n").trim_end().to_owned()
}

/// Pele's `render`, with the options Readback gives every diagram. Authors cannot
/// supply options; frontmatter `config` is Pele's to interpret.
fn call<'js>(
    ctx: &Ctx<'js>,
    source: &str,
    max_width: f32,
    font_size: f32,
    now: f64,
) -> rquickjs::Result<(String, f64, f64, String)> {
    let pele: Object = Module::import(ctx, "pele")?.finish()?;
    let render: Function = pele.get("render")?;
    let measurer = Object::new(ctx.clone())?;
    measurer.set(
        "width",
        Function::new(ctx.clone(), |text: String, size: f64, style: i32| {
            f64::from(width(&text, size as f32, style))
        })?,
    )?;
    let options = Object::new(ctx.clone())?;
    options.set("fontFamily", "sans-serif")?;
    options.set("fontFamilyMono", "monospace")?;
    options.set("fontSize", f64::from(font_size))?;
    options.set("responsive", false)?;
    options.set("maxWidth", f64::from(max_width))?;
    options.set("links", false)?;
    options.set("images", false)?;
    options.set("now", now)?;
    options.set("measurer", measurer)?;
    let result: Object = render.call((source, options))?;
    Ok((
        result.get("svg")?,
        result.get("width")?,
        result.get("height")?,
        result.get("type")?,
    ))
}

/// Draws `source` with Pele at a width and text size, `now` being the start of the
/// day in milliseconds since the epoch. A render that hits a bound drops the engine,
/// so the next one starts afresh.
pub(super) fn render(source: &str, max_width: f32, font_size: f32, now: f64) -> Result<Rendered> {
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let engine = match slot.take() {
            Some(engine) => engine,
            None => Engine::new()?,
        };
        match engine.run(source, max_width, font_size, now) {
            Outcome::Drawn(rendered) => {
                *slot = Some(engine);
                Ok(rendered)
            }
            Outcome::Refused(message) => {
                *slot = Some(engine);
                bail!("{message}")
            }
            Outcome::Broke(e) => Err(e),
        }
    })
}

/// The diagram's name and description from its root `<title>` and `<desc>`.
fn describe(svg: String, width: f64, height: f64, kind: &str) -> Result<Rendered> {
    let doc = roxmltree::Document::parse(&svg).context("Pele wrote malformed SVG")?;
    let text = |tag: &str| {
        doc.root_element()
            .children()
            .find(|n| n.has_tag_name(tag))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let name = text("title").unwrap_or_else(|| format!("Mermaid diagram ({kind})"));
    let description = text("desc");
    drop(doc);
    Ok(Rendered {
        svg,
        size: vec2(width as f32, height as f32),
        name,
        description,
    })
}

/// The width of `text` in the face resvg will draw it with: Source Sans upright or
/// italic at the regular or bold weight, or Companion Mono. A character the face lacks
/// counts as half an em.
fn width(text: &str, size: f32, style: i32) -> f32 {
    let size = if style & (SUB | SUP) == 0 {
        size
    } else {
        size / SMALLER
    };
    let weight = if style & BOLD == 0 {
        crate::theme::weight::REGULAR
    } else {
        crate::theme::weight::BOLD
    };
    let family = if style & MONO == 0 {
        Family::SansSerif
    } else {
        Family::Monospace
    };
    let query = Query {
        families: &[family],
        weight: resvg::usvg::fontdb::Weight(weight),
        style: if style & ITALIC == 0 {
            Style::Normal
        } else {
            Style::Italic
        },
        ..Query::default()
    };
    let missing = || text.chars().count() as f32 * MISSING * size;
    let fonts = raster::fonts();
    let Some(id) = fonts.query(&query) else {
        return missing();
    };
    fonts
        .with_face_data(id, |data, index| {
            let font = FontRef::from_index(data, index).ok()?;
            let location = font.axes().location([("wght", f32::from(weight))]);
            let charmap = font.charmap();
            let metrics = font.glyph_metrics(Size::new(size), &location);
            Some(
                text.chars()
                    .map(|c| {
                        charmap
                            .map(c)
                            .and_then(|glyph| metrics.advance_width(glyph))
                            .unwrap_or(MISSING * size)
                    })
                    .sum(),
            )
        })
        .flatten()
        .unwrap_or_else(missing)
}
