//! Full-resolution pictures through the Kitty graphics protocol. The block
//! preview stays underneath, so a terminal that drops an image still shows one.
use super::images::{Picture, Source};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, write::ZlibEncoder};
use image::imageops::FilterType;
use ratatui_core::layout::Rect;
use std::{
    io::{self, Write},
    rc::{Rc, Weak},
};

/// A run of visible picture rows. A page edge can cut off either end.
#[derive(Clone)]
struct Run {
    picture: Picture,
    first: usize,
    area: Rect,
    /// Outside the passage in focus.
    faded: bool,
}

impl PartialEq for Run {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.picture.source, &other.picture.source)
            && self.first == other.first
            && self.area == other.area
    }
}

/// A picture the terminal holds, at the size it was sent.
struct Upload {
    id: u32,
    source: Weak<Source>,
    size: (u32, u32),
}

impl Upload {
    fn is(&self, picture: &Picture) -> bool {
        std::ptr::eq(self.source.as_ptr(), Rc::as_ptr(&picture.source))
    }
}

#[derive(Default, PartialEq)]
enum Mode {
    #[default]
    Detecting,
    Enabled,
    Disabled,
}

#[derive(Default)]
pub(super) struct Graphics {
    mode: Mode,
    /// A cell's size in pixels, if the terminal reports it.
    pub cell: Option<(u32, u32)>,
    /// A translucent pixel to stretch over the pictures that should fade.
    /// Pictures are sent once, so fading must not need a second copy.
    veil: Option<[u8; 4]>,
    /// The runs in the latest frame, whether or not they are uploaded yet.
    wanted: Vec<Run>,
    /// The runs on the terminal and the uploads they show. The index is the placement ID.
    shown: Vec<(u32, Run)>,
    /// The veil the terminal holds, and where it lies.
    veiled: Option<([u8; 4], u32)>,
    veils: Vec<Rect>,
    /// A resize can move or cut placements, so send them all again.
    moved: bool,
    /// The terminal keeps this data, so scrolling only sends new positions.
    /// A larger copy of a picture follows the one it replaces.
    uploaded: Vec<Upload>,
    last_id: u32,
}

impl Graphics {
    /// Only auto-enable until the reader has made a choice. The terminal
    /// can report support late, or keep reporting it on every frame.
    pub(super) fn detected(&mut self) -> bool {
        if self.mode != Mode::Detecting {
            return false;
        }
        self.mode = Mode::Enabled;
        true
    }

    pub(super) fn toggle(&mut self) {
        self.mode = match self.mode {
            Mode::Enabled => Mode::Disabled,
            Mode::Disabled | Mode::Detecting => Mode::Enabled,
        };
    }

    pub(super) fn begin(&mut self, veil: Option<[u8; 4]>) {
        self.veil = veil;
        self.wanted.clear();
    }

    /// Make way for a panel from row `top` down, which pictures would sit on
    /// top of. Fade what still shows above it.
    pub(super) fn recede(&mut self, top: u16) {
        self.wanted.retain_mut(|run| {
            run.faded = true;
            run.area.height = run.area.height.min(top.saturating_sub(run.area.y));
            run.area.height > 0
        });
    }

    /// Record a painted row. `area` is the full width of the text column.
    pub(super) fn row(&mut self, picture: &Picture, line: usize, area: Rect, faded: bool) {
        if self.mode != Mode::Enabled || line >= picture.rows() {
            return;
        }
        if let Some(run) = self.wanted.last_mut()
            && Rc::ptr_eq(&run.picture.source, &picture.source)
            && run.first + usize::from(run.area.height) == line
            && run.area.bottom() == area.y
        {
            run.area.height += 1;
            return;
        }
        self.wanted.push(Run {
            picture: picture.clone(),
            first: line,
            area: Rect {
                height: 1,
                ..picture.rect(area.x, area.y, usize::from(area.width))
            },
            faded,
        });
    }

    fn upload_of(&self, picture: &Picture) -> Option<&Upload> {
        self.uploaded.iter().rev().find(|u| u.is(picture))
    }

    /// The pixels worth sending. The terminal can resend everything it holds
    /// when its window reconnects, so don't exceed what the cells can show.
    fn size(&self, picture: &Picture) -> (u32, u32) {
        let (w, h) = (picture.source.image.width(), picture.source.image.height());
        let Some((cell_w, cell_h)) = self.cell else {
            return (w, h);
        };
        // Resizing would blend in the hidden color of transparent pixels.
        if !picture.source.opaque {
            return (w, h);
        }
        let shown = picture.rect(0, 0, 0);
        let (shown_w, shown_h) = (
            u32::from(shown.width) * cell_w,
            u32::from(shown.height) * cell_h,
        );
        if shown_w >= w || shown_h >= h {
            (w, h)
        } else if u64::from(shown_w) * u64::from(h) >= u64::from(shown_h) * u64::from(w) {
            (shown_w, (h * shown_w).div_ceil(w))
        } else {
            ((w * shown_h).div_ceil(h), shown_h)
        }
    }

    fn sharp(&self, picture: &Picture) -> bool {
        self.upload_of(picture)
            .is_some_and(|u| u.size.0 >= self.size(picture).0)
    }

    /// Whether this frame shows the uploaded image over the picture's cells.
    pub(super) fn covers(&self, picture: &Picture) -> bool {
        self.mode == Mode::Enabled && self.upload_of(picture).is_some()
    }

    /// A visible picture isn't on the terminal, or needs a larger copy.
    pub(super) fn pending(&self) -> bool {
        self.wanted.iter().any(|run| !self.sharp(&run.picture))
    }

    /// Only the preview can stand in for a visible picture.
    pub(super) fn missing(&self) -> bool {
        self.wanted
            .iter()
            .any(|run| self.upload_of(&run.picture).is_none())
    }

    /// Send the visible pictures the terminal needs. The next frame places them.
    pub(super) fn upload(&mut self, out: &mut impl Write) -> io::Result<()> {
        for run in &self.wanted {
            if self.sharp(&run.picture) {
                continue;
            }
            let source = &run.picture.source;
            let (w, h) = self.size(&run.picture);
            let resized = ((w, h) != (source.image.width(), source.image.height()))
                .then(|| source.image.resize_exact(w, h, FilterType::Triangle));
            let image = resized.as_ref().unwrap_or(&source.image);
            // A new ID keeps the smaller copy on screen until this one arrives.
            self.last_id += 1;
            let control = format!("a=t,i={},s={w},v={h},q=2", self.last_id);
            if source.opaque {
                send(out, &format!("{control},f=24"), image.to_rgb8().as_raw())?;
            } else {
                send(out, &format!("{control},f=32"), image.to_rgba8().as_raw())?;
            }
            self.uploaded.push(Upload {
                id: self.last_id,
                source: Rc::downgrade(source),
                size: (w, h),
            });
        }
        out.flush()
    }

    /// Bring the terminal's placements in line with the latest frame.
    pub(super) fn place(&mut self, out: &mut impl Write) -> io::Result<()> {
        let next: Vec<_> = self
            .wanted
            .iter()
            .filter(|run| self.covers(&run.picture))
            .filter_map(|run| Some((self.upload_of(&run.picture)?, run)))
            .collect();
        // Placing an ID again moves it. Add before deleting to avoid a gap.
        for (i, (upload, run)) in next.iter().enumerate() {
            let same = |(id, shown): &(u32, Run)| *id == upload.id && shown == *run;
            if !self.moved && self.shown.get(i).is_some_and(same) {
                continue;
            }
            let (area, id, (width, height)) = (run.area, upload.id, upload.size);
            let (y, h) = run
                .picture
                .crop(run.first, usize::from(area.height), height);
            write!(
                out,
                "\x1b7\x1b[{};{}H\x1b_Ga=p,i={id},p={},x=0,y={y},w={width},h={h},c={},r={},z=1,C=1,q=2\x1b\\\x1b8",
                area.y + 1,
                area.x + 1,
                i + 1,
                area.width,
                area.height,
            )?;
        }
        for (i, (id, _)) in self.shown.iter().enumerate() {
            if next.get(i).is_none_or(|(upload, _)| upload.id != *id) {
                write!(out, "\x1b_Ga=d,d=i,i={id},p={},q=2\x1b\\", i + 1)?;
            }
        }
        self.shown = next
            .into_iter()
            .map(|(upload, run)| (upload.id, run.clone()))
            .collect();
        self.place_veils(out)?;
        self.moved = false;
        // Reloading or resizing the page can drop a picture for good. Walk
        // backward to keep the last copy of each one that remains.
        for i in (0..self.uploaded.len()).rev() {
            let source = &self.uploaded[i].source;
            if source.strong_count() == 0
                || self.uploaded[i + 1..]
                    .iter()
                    .any(|u| u.source.ptr_eq(source))
            {
                free(out, self.uploaded.remove(i).id)?;
            }
        }
        out.flush()
    }

    /// Lay the veil over each faded picture. The preview underneath fades with
    /// the text, so a terminal that drops the picture still looks right.
    fn place_veils(&mut self, out: &mut impl Write) -> io::Result<()> {
        let next: Vec<_> = self
            .shown
            .iter()
            .filter(|(_, run)| run.faded)
            .map(|(_, run)| run.area)
            .collect();
        // The paper's color changes with the theme.
        if let Some((_, id)) = self.veiled.take_if(|(pixel, _)| Some(*pixel) != self.veil) {
            free(out, id)?;
            self.veils.clear();
        }
        if let Some(pixel) = self.veil
            && !next.is_empty()
            && self.veiled.is_none()
        {
            self.last_id += 1;
            let control = format!("a=t,i={},s=1,v=1,q=2,f=32", self.last_id);
            send(out, &control, &pixel)?;
            self.veiled = Some((pixel, self.last_id));
        }
        let Some((_, id)) = self.veiled else {
            return Ok(());
        };
        for (i, area) in next.iter().enumerate() {
            if self.moved || self.veils.get(i) != Some(area) {
                write!(
                    out,
                    "\x1b7\x1b[{};{}H\x1b_Ga=p,i={id},p={},c={},r={},z=2,C=1,q=2\x1b\\\x1b8",
                    area.y + 1,
                    area.x + 1,
                    i + 1,
                    area.width,
                    area.height,
                )?;
            }
        }
        for i in next.len()..self.veils.len() {
            write!(out, "\x1b_Ga=d,d=i,i={id},p={},q=2\x1b\\", i + 1)?;
        }
        self.veils = next;
        Ok(())
    }

    /// Free the pictures outside the latest frame. Rex resends everything a
    /// terminal holds each time its window returns, and shows previews until then.
    pub(super) fn trim(&mut self, out: &mut impl Write) -> io::Result<()> {
        let wanted = &self.wanted;
        for upload in self
            .uploaded
            .extract_if(.., |u| !wanted.iter().any(|run| u.is(&run.picture)))
        {
            free(out, upload.id)?;
        }
        out.flush()
    }

    pub(super) fn resized(&mut self) {
        self.moved = true;
    }

    /// Delete everything the reader sent.
    pub(super) fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.shown.clear();
        self.veils.clear();
        for upload in self.uploaded.drain(..) {
            free(out, upload.id)?;
        }
        if let Some((_, id)) = self.veiled.take() {
            free(out, id)?;
        }
        out.flush()
    }
}

fn free(out: &mut impl Write, id: u32) -> io::Result<()> {
    write!(out, "\x1b_Ga=d,d=I,i={id},q=2\x1b\\")
}

/// Compressed pixels, in the protocol's 4096-byte chunks.
fn send(out: &mut impl Write, control: &str, pixels: &[u8]) -> io::Result<()> {
    let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
    zlib.write_all(pixels)?;
    let data = STANDARD.encode(zlib.finish()?);
    let mut chunks = data.as_bytes().chunks(4096).enumerate().peekable();
    while let Some((i, chunk)) = chunks.next() {
        out.write_all(b"\x1b_G")?;
        if i == 0 {
            write!(out, "{control},o=z,")?;
        }
        write!(out, "m={};", u8::from(chunks.peek().is_some()))?;
        out.write_all(chunk)?;
        out.write_all(b"\x1b\\")?;
    }
    Ok(())
}

/// Ask with the same encoding the pictures use.
pub(super) fn query(out: &mut impl Write) -> io::Result<()> {
    send(out, "a=q,i=1,s=1,v=1,f=32", &[0; 4])
}
