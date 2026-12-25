//! Reading a capture's files into what a model takes: text and pictures.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage, imageops};
use std::fs;
use std::io::Cursor;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::process::Command;

/// The longer side of a picture, in pixels: enough to read a page by.
const PICTURE_SIDE: u32 = 1280;
/// The first pages of a document say what it is.
const PAGES: usize = 3;
/// How much text is read of one file, in characters.
const TEXT: usize = 12_000;

/// What a file holds.
#[derive(Default)]
pub struct Material {
    /// `None` for a file that can't be read.
    pub text: Option<String>,
    /// As PNG.
    pub pictures: Vec<Vec<u8>>,
}

/// Reads a file. One that is of no kind read here, or is broken, holds nothing.
pub fn read(file: &Path) -> Material {
    // The readers are given any file a person drops, and a bug in one must not stop the files that wait behind it.
    panic::catch_unwind(AssertUnwindSafe(|| read_kind(file))).unwrap_or_default()
}

fn read_kind(file: &Path) -> Material {
    let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let pictures = match extension.as_str() {
        "pdf" => read_pages(file),
        "heic" | "heif" => read_heic(file),
        "bmp" | "gif" | "jpeg" | "jpg" | "png" | "tif" | "tiff" | "webp" => read_picture(file),
        "docx" => return of_text(typed_graph_contents::read_docx(file)),
        _ => return of_text(fs::read_to_string(file).ok()),
    };
    Material {
        text: None,
        pictures: pictures.unwrap_or_default(),
    }
}

fn of_text(text: Option<String>) -> Material {
    let text = text.map(|text| match text.char_indices().nth(TEXT) {
        Some((end, _)) => format!("{}\n(the rest is left out)", &text[..end]),
        None => text,
    });
    Material {
        text,
        pictures: Vec::new(),
    }
}

/// The first pages of a PDF as pictures, whether it holds text or scans.
fn read_pages(file: &Path) -> Option<Vec<Vec<u8>>> {
    let pdf = Pdf::new(fs::read(file).ok()?).ok()?;
    let (cache, interpreter) = (RenderCache::new(), InterpreterSettings::default());
    let pages = pdf.pages().iter().take(PAGES).filter_map(|page| {
        let (width, height) = page.render_dimensions();
        #[expect(clippy::cast_precision_loss, reason = "the side is a small number")]
        let scale = PICTURE_SIDE as f32 / width.max(height);
        let settings = PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        };
        hayro::render(page, &cache, &interpreter, &RenderSettings::default(), &settings)
            .into_png()
            .ok()
    });
    Some(pages.collect())
}

fn read_picture(file: &Path) -> Option<Vec<Vec<u8>>> {
    let reader = ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    // A phone stores a photo as the sensor lay, and how it was held beside it.
    let orientation = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(orientation);
    if picture.width().max(picture.height()) > PICTURE_SIDE {
        picture = picture.thumbnail(PICTURE_SIDE, PICTURE_SIDE);
    }
    // What is transparent is stored as black, which would hide a drawing in black.
    let mut page = RgbaImage::from_pixel(picture.width(), picture.height(), Rgba([255; 4]));
    imageops::overlay(&mut page, &picture.to_rgba8(), 0, 0);
    let mut png = Cursor::new(Vec::new());
    DynamicImage::from(page)
        .to_rgb8()
        .write_to(&mut png, ImageFormat::Png)
        .ok()?;
    Some(vec![png.into_inner()])
}

/// A photo as an iPhone takes it, by the converter that comes with macOS. Elsewhere it can't be read.
fn read_heic(file: &Path) -> Option<Vec<Vec<u8>>> {
    let folder = tempfile::tempdir().ok()?;
    let converted = folder.path().join("photo.jpg");
    let output = Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg"])
        .arg(file)
        .arg("--out")
        .arg(&converted)
        .output()
        .ok()?;
    output.status.success().then(|| read_picture(&converted)).flatten()
}
