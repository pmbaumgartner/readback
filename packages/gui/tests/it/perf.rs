//! Parsing and opening a 2 MiB document, idle and scroll
//! frames in Review and Edit, and typing in Edit; the first frame after restoring tabs; and
//! opening a document of diagrams with the diagram engine cold.
//! cargo test --release -p readback-gui --test it -- --ignored --nocapture --test-threads 1 perf::
use crate::common::FIELD_GUIDE;
use egui::{Context, Event, Pos2, RawInput, Rect, ViewportId, pos2, vec2};
use readback_backend::{
    events::Registry,
    state::{OpenTabs, Store},
};
use readback_gui::{App, open_documents::SurfaceKind};
use std::time::Instant;

/// Drives the app through a bare egui::Context as eframe does: run a pass, tessellate it.
struct Driver {
    ctx: Context,
    app: App,
    time: f64,
}

impl Driver {
    fn frame(&mut self, events: Vec<Event>) -> f64 {
        self.time += 1.0 / 60.0;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 900.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(2.0);
        let started = Instant::now();
        let app = &mut self.app;
        let out = self.ctx.run_ui(input, |ui| app.show(ui));
        let _ = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        started.elapsed().as_secs_f64() * 1000.0
    }

    fn idle_and_scroll(&mut self) -> (f64, f64, f64) {
        // Let background layout finish.
        for _ in 0..300 {
            self.frame(vec![]);
        }
        let idle = (0..20).map(|_| self.frame(vec![])).collect::<Vec<_>>();
        self.frame(vec![Event::PointerMoved(pos2(640.0, 450.0))]);
        let scroll: Vec<f64> = (0..40)
            .map(|i| {
                self.frame(vec![crate::common::wheel(if i < 20 {
                    300.0
                } else {
                    -300.0
                })])
            })
            .collect();
        (median(idle), median(scroll.clone()), p90(scroll))
    }
}

fn two_mib() -> String {
    FIELD_GUIDE.repeat(2 * 1024 * 1024 / FIELD_GUIDE.len())
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
fn p90(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[(v.len() - 1) * 9 / 10]
}

#[test]
#[ignore = "benchmark"]
fn two_mib_document() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("doc.md");
    let source = two_mib();
    std::fs::write(&path, &source).unwrap();
    let started = Instant::now();
    let parsed = readback_core::review_document(&source).items.len();
    let parse = started.elapsed().as_secs_f64() * 1000.0;
    let ctx = Context::default();
    ctx.add_font_provider(std::sync::Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    let started = Instant::now();
    let app = App::new(
        &ctx,
        dir.path().join("data"),
        Registry::new().unwrap(),
        std::slice::from_ref(&path),
    );
    let mut d = Driver {
        ctx,
        app,
        time: 0.0,
    };
    d.frame(vec![]);
    d.frame(vec![]);
    let open = started.elapsed().as_secs_f64() * 1000.0;
    let (r_idle, r_scroll, r_scroll90) = d.idle_and_scroll();

    let started = Instant::now();
    d.app
        .open_documents
        .active_mut()
        .unwrap()
        .transition(SurfaceKind::Edit)
        .unwrap();
    d.frame(vec![]);
    let enter = started.elapsed().as_secs_f64() * 1000.0;
    let (e_idle, e_scroll, e_scroll90) = d.idle_and_scroll();
    let middle = (source.len() / 2..)
        .find(|&i| source.as_bytes()[i] == b' ')
        .unwrap();
    let editor = d
        .app
        .open_documents
        .active_mut()
        .unwrap()
        .editor_mut()
        .unwrap();
    editor.set_caret(middle);
    editor.focus();
    for _ in 0..60 {
        d.frame(vec![]);
    }
    let typing: Vec<f64> = "the quick brown fox "
        .chars()
        .map(|c| d.frame(vec![Event::Text(c.to_string())]))
        .collect();

    let started = Instant::now();
    d.app
        .open_documents
        .active_mut()
        .unwrap()
        .transition(SurfaceKind::Review)
        .unwrap();
    d.frame(vec![]);
    let back = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "2 MiB: parse {parsed} items {parse:.0} ms; open in Review {open:.0} ms; Review idle {r_idle:.2}, scroll median {r_scroll:.2} p90 {r_scroll90:.2}; \
         enter Edit {enter:.0} ms; Edit idle {e_idle:.2}, scroll median {e_scroll:.2} p90 {e_scroll90:.2}; \
         keystroke median {:.2} p90 {:.2}; back to Review after an edit {back:.0} ms",
        median(typing.clone()),
        p90(typing),
    );
}

#[test]
#[ignore = "benchmark"]
fn restoring_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let source = FIELD_GUIDE.repeat(300 * 1024 / FIELD_GUIDE.len());
    let order: Vec<String> = (0..7)
        .map(|i| {
            let path = dir.path().join(format!("doc{i}.md"));
            std::fs::write(&path, &source).unwrap();
            path.canonicalize().unwrap().to_string_lossy().into_owned()
        })
        .collect();
    let data = dir.path().join("data");
    Store::new(&data)
        .update(|s| {
            s.open_tabs = OpenTabs {
                active: order.last().cloned(),
                order: order.clone(),
            };
        })
        .unwrap();
    let ctx = Context::default();
    let started = Instant::now();
    let app = App::new(&ctx, data, Registry::new().unwrap(), &[]);
    let mut d = Driver {
        ctx,
        app,
        time: 0.0,
    };
    d.frame(vec![]);
    let first = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "{} tabs of {} KiB restored: first frame {first:.0} ms",
        order.len(),
        source.len() / 1024
    );
}

#[test]
#[ignore = "benchmark"]
fn fifty_diagrams() {
    let source: String = (0..50)
        .map(|i| {
            format!(
                "Step {i}.\n\n```mermaid\nflowchart LR\n  A{i}[Draft {i}] --> B{i}{{Review {i}}}\n  B{i} -->|Comments| C{i}[Revise {i}]\n  C{i} --> B{i}\n  B{i} -->|Approves| D{i}([Ship {i}])\n```\n\n"
            )
        })
        .collect();
    // The engine is one per thread: a fresh thread starts it cold, as the app's first
    // diagram does.
    std::thread::spawn(move || {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("diagrams.md");
        std::fs::write(&path, &source).unwrap();
        let ctx = Context::default();
        ctx.add_font_provider(std::sync::Arc::new(
            egui_system_font_provider::SystemFontProvider::new(),
        ));
        let app = App::new(
            &ctx,
            dir.path().join("data"),
            Registry::new().unwrap(),
            std::slice::from_ref(&path),
        );
        let mut d = Driver {
            ctx,
            app,
            time: 0.0,
        };
        let started = Instant::now();
        let first = d.frame(vec![]);
        let second = d.frame(vec![]);
        let open = started.elapsed().as_secs_f64() * 1000.0;
        let (idle, scroll, scroll90) = d.idle_and_scroll();
        eprintln!(
            "50 diagrams, engine cold: first frame {first:.0} ms, second {second:.0} ms, open {open:.0} ms; \
             idle {idle:.2}, scroll median {scroll:.2} p90 {scroll90:.2}"
        );
    })
    .join()
    .unwrap();
}
