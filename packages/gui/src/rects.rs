//! Rectangles over runs of characters in a galley, for backgrounds drawn under text.
use crate::theme::NEWLINE_SELECTION;
use egui::{
    Color32, Galley, Rect,
    epaint::text::{Glyph, PlacedRow},
    pos2,
};
use std::sync::Arc;

/// Each row of a galley with its glyphs among chars [a, b), and whether [a, b) takes the
/// line break that ends it.
fn rows(galley: &Galley, a: usize, b: usize) -> impl Iterator<Item = (&PlacedRow, &[Glyph], bool)> {
    let mut start = 0;
    galley.rows.iter().map(move |row| {
        let end = start + row.glyphs.len();
        let (ra, rb) = (a.max(start), b.min(end));
        let glyphs = if ra < rb {
            &row.glyphs[ra - start..rb - start]
        } else {
            &[]
        };
        let newline = row.ends_with_newline && a <= end && b > end;
        start = end + usize::from(row.ends_with_newline);
        (row, glyphs, newline)
    })
}

/// Rects covering the glyph boxes (ascent to descent, not the line box) of chars [a, b),
/// like a CSS inline background.
pub(crate) fn ink(galley: &Galley, a: usize, b: usize) -> Vec<Rect> {
    ink_by_row(galley, a, b)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

/// `ink`'s rects with the index of the row each is on.
pub(crate) fn ink_by_row(galley: &Galley, a: usize, b: usize) -> Vec<(usize, Rect)> {
    rows(galley, a, b)
        .enumerate()
        .filter_map(|(i, (row, glyphs, _))| {
            let (g0, g1) = (glyphs.first()?, glyphs.last()?);
            let top = glyphs
                .iter()
                .map(|g| g.pos.y - g.font_ascent)
                .fold(f32::INFINITY, f32::min);
            let bottom = glyphs
                .iter()
                .map(|g| g.pos.y - g.font_ascent + g.font_height)
                .fold(f32::NEG_INFINITY, f32::max);
            Some((
                i,
                Rect::from_min_max(
                    pos2(row.pos.x + g0.pos.x, row.pos.y + top),
                    pos2(row.pos.x + g1.pos.x + g1.advance_width, row.pos.y + bottom),
                ),
            ))
        })
        .collect()
}

/// Rects of chars [a, b) of a galley, one per row, relative to the galley.
pub(crate) fn chars(galley: &Galley, a: usize, b: usize) -> Vec<Rect> {
    chars_by_row(galley, a, b, false)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

/// `chars`'s rects with the index of the row each is on; with `newline`, the line break
/// after the galley's last char is in the range too.
pub(crate) fn chars_by_row(
    galley: &Galley,
    a: usize,
    b: usize,
    newline: bool,
) -> Vec<(usize, Rect)> {
    let mut rects: Vec<(usize, Rect)> = rows(galley, a, b)
        .enumerate()
        .filter_map(|(i, (row, glyphs, newline))| {
            let r = row.rect();
            if let (Some(g0), Some(g1)) = (glyphs.first(), glyphs.last()) {
                Some(Rect::from_min_max(
                    pos2(row.pos.x + g0.pos.x, r.min.y),
                    pos2(row.pos.x + g1.pos.x + g1.advance_width, r.max.y),
                ))
            } else if newline {
                // A selected line break: show a sliver so empty lines read as selected.
                let x = row.pos.x + row.glyphs.last().map_or(0.0, |g| g.pos.x + g.advance_width);
                Some(Rect::from_min_max(
                    pos2(x, r.min.y),
                    pos2(x + NEWLINE_SELECTION, r.max.y),
                ))
            } else {
                None
            }
            .map(|r| (i, r))
        })
        .collect();
    if newline && let Some((last, row)) = galley.rows.iter().enumerate().next_back() {
        let r = row.rect();
        let sliver = Rect::from_min_max(
            pos2(r.max.x, r.min.y),
            pos2(r.max.x + NEWLINE_SELECTION, r.max.y),
        );
        match rects.last_mut() {
            Some((i, rect)) if *i == last => *rect = rect.union(sliver),
            _ => rects.push((last, sliver)),
        }
    }
    rects
}

/// Fill `rects` (row index and rect in the galley, as `chars_by_row` and `ink_by_row`
/// give them) inside the galley, under its glyphs; a later fill goes over an earlier one.
/// Each is widened to whole pixels, so a fill covers an earlier one on the same chars.
pub(crate) fn fill_under_glyphs(galley: &mut Arc<Galley>, rects: &[(usize, Rect)], color: Color32) {
    if rects.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    let ppp = galley.pixels_per_point;
    for &(i, rect) in rects {
        let Some(placed) = galley.rows.get_mut(i) else {
            continue;
        };
        let local = rect.translate(-placed.pos.to_vec2());
        let local = Rect::from_min_max(
            pos2((local.min.x * ppp).floor(), (local.min.y * ppp).floor()) / ppp,
            pos2((local.max.x * ppp).ceil(), (local.max.y * ppp).ceil()) / ppp,
        );
        let visuals = &mut Arc::make_mut(&mut placed.row).visuals;
        let before = visuals.mesh.indices.len();
        visuals.mesh.add_colored_rect(local, color);
        let added = visuals.mesh.indices.len() - before;
        // Move the new triangles from the end to just before the first glyph's.
        visuals.mesh.indices[visuals.glyph_index_start..].rotate_right(added);
        visuals.glyph_index_start += added;
        visuals.mesh_bounds = visuals.mesh_bounds.union(local);
        galley.mesh_bounds = galley
            .mesh_bounds
            .union(local.translate(placed.pos.to_vec2()));
    }
}
