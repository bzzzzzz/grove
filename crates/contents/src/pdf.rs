//! The text of a PDF: what a page draws as glyphs. A scan holds none.

use crate::MOST_TEXT;
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::kurbo::{Affine, BezPath, Point, Rect, Shape};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::Pdf;

/// The pages in order, each its lines as they are drawn.
pub fn read(bytes: Vec<u8>) -> Option<String> {
    let pdf = Pdf::new(bytes).ok()?;
    let (cache, settings) = (InterpreterCache::new(), InterpreterSettings::default());
    let mut writer = Writer::default();
    for page in pdf.pages().iter() {
        let (width, height) = page.render_dimensions();
        let area = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        let mut context = Context::new(Affine::IDENTITY, area, &cache, pdf.xref(), settings.clone());
        interpret_page(page, &mut context, &mut writer);
        writer.end_page();
        if writer.text.len() > MOST_TEXT {
            break;
        }
    }
    Some(writer.text)
}

#[derive(Default)]
struct Writer {
    text: String,
    /// Where the last glyph ended.
    last: Option<Point>,
    /// Where the last run began, and with what: some draw a text twice, to make it bold.
    run: Option<(Point, u32)>,
}

impl Writer {
    fn end_page(&mut self) {
        self.text.push('\n');
        self.last = None;
        self.run = None;
    }

    fn push(&mut self, glyph: &Glyph, place: Affine) {
        // In an em of a thousand units.
        let start = place * Point::ZERO;
        let em = (place * Point::new(1000.0, 0.0) - start).hypot();
        if em <= 0.0 || !em.is_finite() {
            return;
        }
        let width = match glyph {
            Glyph::Outline(glyph) => glyph
                .advance_width()
                .map_or_else(|| glyph.outline().bounding_box().x1, f64::from),
            Glyph::Type3(_) => 500.0,
        };
        let end = place * Point::new(width, 0.0);
        if let Some(last) = self.last {
            // Along the line and across it, whichever way the line runs.
            let along = (place * Point::new(1000.0, 0.0) - start) / em;
            let gap = start - last;
            let (ahead, aside) = (gap.dot(along), gap.cross(along).abs());
            if aside > em * 0.5 || ahead < -em * 2.0 {
                self.end_line(aside < em * 3.0);
            } else if ahead > em * 0.18 && !self.text.ends_with([' ', '\n']) {
                self.text.push(' ');
            }
        }
        self.last = Some(end);
        match glyph.as_unicode() {
            Some(BfString::Char(c)) if !c.is_control() => self.text.push(c),
            Some(BfString::String(text)) => self.text.extend(text.chars().filter(|c| !c.is_control())),
            _ => {}
        }
    }

    /// Ends the line. A word split at the end of it goes on in the next, when that is right below.
    fn end_line(&mut self, is_next: bool) {
        let kept = self.text.trim_end_matches(' ').len();
        self.text.truncate(kept);
        let is_split = self
            .text
            .strip_suffix(['-', '\u{AD}'])
            .is_some_and(|before| before.ends_with(char::is_alphabetic));
        if is_split && is_next {
            self.text.pop();
        } else if !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}

impl<'a> Device<'a> for Writer {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let Some(first) = run.glyphs().first() else {
            return;
        };
        let start = props.transform * first.transform() * Point::ZERO;
        let is_again = self
            .run
            .is_some_and(|(before, code)| code == first.char_code() && (before - start).hypot() < 0.5);
        if is_again || self.text.len() > MOST_TEXT {
            return;
        }
        self.run = Some((start, first.char_code()));
        for glyph in run.glyphs() {
            self.push(glyph, props.transform * glyph.transform());
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
