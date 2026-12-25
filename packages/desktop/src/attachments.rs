//! Files attached to a draft: images, prepared as `packages/web/src/lib/image-resize.ts` does, and
//! text files, sent as `<file>` blocks ahead of the typed text.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Cursor, Read as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui_kit::{ImageFormat, RenderImage, SharedString};
use image::codecs::jpeg::JpegEncoder;
use image::error::{LimitError, LimitErrorKind};
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder as _, ImageError, ImageReader, Limits, Rgb, RgbImage};
use pi_code_client::api;
use pi_code_client::user_message::format_file_block;

use crate::slash::split_skill_command;

/// Longest side of an image sent, in pixels.
const MAX_EDGE: u32 = 2048;
/// Larger images are encoded again even when their size and format would do.
const KEEP_MAX_BYTES: usize = 1536 * 1024;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const JPEG_QUALITY: u8 = 85;
const MAX_TEXT_BYTES: usize = 512 * 1024;
/// An image of more isn't decoded: 256 MB of pixels.
const MAX_PIXELS: u64 = 64 << 20;
/// Shortest side of a thumbnail, in pixels: twice its size on screen.
const THUMBNAIL_EDGE: u32 = 128;

#[derive(Clone)]
pub struct Attachment {
    pub key: u64,
    pub name: SharedString,
    pub content: Content,
}

#[derive(Clone)]
pub enum Content {
    Image { image: api::Image, thumbnail: Arc<RenderImage> },
    Text(String),
}

/// A file to attach.
pub enum Source {
    Path(PathBuf),
    Pasted(gpui_kit::Image),
}

/// The type a browser would give the image, from its extension.
fn image_type(extension: &str) -> Option<&'static str> {
    Some(match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "ico" => "image/x-icon",
        "pnm" => "image/x-portable-anymap",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        _ => return None,
    })
}

impl Attachment {
    fn new(name: &str, content: Content) -> Self {
        static NEXT_KEY: AtomicU64 = AtomicU64::new(0);
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        Self { key, name: name.to_owned().into(), content }
    }

    pub fn is_image(&self) -> bool {
        matches!(self.content, Content::Image { .. })
    }

    /// Reads and prepares a file; takes a while for a large image. The error is for the user.
    pub fn prepare(source: Source, supports_images: bool) -> Result<Self, String> {
        let (name, mime_type) = match &source {
            Source::Path(path) => (
                path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
                path.extension().and_then(OsStr::to_str).and_then(image_type),
            ),
            Source::Pasted(image) => {
                let extension = match image.format {
                    ImageFormat::Jpeg => "jpg",
                    ImageFormat::Webp => "webp",
                    ImageFormat::Gif => "gif",
                    ImageFormat::Svg => "svg",
                    ImageFormat::Bmp => "bmp",
                    ImageFormat::Tiff => "tiff",
                    ImageFormat::Ico => "ico",
                    ImageFormat::Pnm => "pnm",
                    ImageFormat::Png => "png",
                };
                (format!("image.{extension}"), image_type(extension))
            }
        };
        if mime_type.is_some() && !supports_images {
            return Err(format!("The current model doesn't accept images ({name})"));
        }
        // One byte more tells that a text is too large.
        let limit = if mime_type.is_some() { u64::MAX } else { MAX_TEXT_BYTES as u64 + 1 };
        let bytes = match source {
            Source::Path(path) => {
                let mut bytes = Vec::new();
                File::open(path)
                    .and_then(|file| file.take(limit).read_to_end(&mut bytes))
                    .map_err(|_| format!("Couldn't read {name}"))?;
                bytes
            }
            Source::Pasted(image) => image.bytes,
        };
        let content = match mime_type {
            Some(mime_type) => prepare_image(&name, mime_type, bytes)?,
            None => Content::Text(prepare_text(&name, bytes)?),
        };
        Ok(Self::new(&name, content))
    }
}

fn prepare_text(name: &str, bytes: Vec<u8>) -> Result<String, String> {
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(format!("{name} is too large (over 512 KB)"));
    }
    let text = String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'));
    let text = text.ok_or_else(|| format!("{name} isn't a text file"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if text.is_empty() { Err(format!("{name} is empty")) } else { Ok(text.to_owned()) }
}

/// Small images of the formats models take go as they are; others as a JPEG that fits `MAX_EDGE`.
fn prepare_image(name: &str, mime_type: &str, bytes: Vec<u8>) -> Result<Content, String> {
    let _alone = one_at_a_time();
    let decoded = decode(&bytes).map_err(|_| format!("Couldn't read {name}"))?;
    let thumbnail = thumbnail(&decoded);
    let fits = decoded.width().max(decoded.height()) <= MAX_EDGE;
    let as_is = ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&mime_type)
        && fits
        && bytes.len() <= KEEP_MAX_BYTES;
    let (bytes, mime_type) = if as_is {
        (bytes, mime_type)
    } else {
        let resized = if fits { decoded } else { decoded.resize(MAX_EDGE, MAX_EDGE, FilterType::CatmullRom) };
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .encode_image(&on_white(resized))
            .map_err(|_| format!("Couldn't read {name}"))?;
        if jpeg.len() > MAX_IMAGE_BYTES {
            return Err(format!("{name} is too large (over 5 MB)"));
        }
        (jpeg, "image/jpeg")
    };
    let image = api::Image { data: BASE64_STANDARD.encode(bytes), mime_type: mime_type.into() };
    Ok(Content::Image { image, thumbnail })
}

/// To be held while an image is decoded and made smaller: whole, one takes hundreds of megabytes.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(|error| error.into_inner())
}

/// The width and height of an image that is upright, without decoding it. None when it can't be shown.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let is_turned = matches!(
        decoder.orientation().ok()?,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let (width, height) = decoder.dimensions();
    has_pixels(width, height).then_some(if is_turned { (height, width) } else { (width, height) })
}

/// Whether an image has as many pixels as it may, and any.
fn has_pixels(width: u32, height: u32) -> bool {
    (1..=MAX_PIXELS).contains(&(u64::from(width) * u64::from(height)))
}

/// Decodes an image upright, as its orientation says. Fails for one of more than `MAX_PIXELS`.
pub fn decode(bytes: &[u8]) -> image::ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let (width, height) = decoder.dimensions();
    if !has_pixels(width, height) {
        return Err(ImageError::Limits(LimitError::from_kind(LimitErrorKind::DimensionError)));
    }
    let mut limits = Limits::default();
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// JPEG has no transparency.
fn on_white(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let image = image.into_rgba8();
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, alpha] = image.get_pixel(x, y).0.map(u32::from);
        Rgb([r, g, b].map(|channel| ((channel * alpha + 255 * (255 - alpha)) / 255) as u8))
    })
}

fn thumbnail(image: &DynamicImage) -> Arc<RenderImage> {
    render_image(cover(image, THUMBNAIL_EDGE, THUMBNAIL_EDGE))
}

/// The middle of the image in this size. It is cut before it is resized: covering the place with all of a
/// very thin one would make it many times as large.
pub fn cover(image: &DynamicImage, width: u32, height: u32) -> DynamicImage {
    let (whole_width, whole_height) = (f64::from(image.width()), f64::from(image.height()));
    let scale = (whole_width / f64::from(width)).min(whole_height / f64::from(height));
    let part = |edge: u32, whole: u32| ((f64::from(edge) * scale).round() as u32).clamp(1, whole);
    let (part_width, part_height) = (part(width, image.width()), part(height, image.height()));
    let (x, y) = ((image.width() - part_width) / 2, (image.height() - part_height) / 2);
    image.crop_imm(x, y, part_width, part_height).resize_exact(width, height, FilterType::Triangle)
}

/// The image as gpui draws it.
pub fn render_image(image: DynamicImage) -> Arc<RenderImage> {
    let mut pixels = image.into_rgba8();
    // gpui draws BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

/// The message to send for the typed text and the attached files, and its images. The files come
/// first, except after a skill command, which pi only expands at the start.
pub fn compose_prompt(typed: &str, attachments: &[Attachment]) -> (String, Vec<api::Image>) {
    let mut images = Vec::new();
    let mut files = String::new();
    for attachment in attachments {
        match &attachment.content {
            Content::Image { image, .. } => images.push(image.clone()),
            Content::Text(text) => files.push_str(&format_file_block(&attachment.name, text)),
        }
    }
    let message = match split_skill_command(typed) {
        Some((skill, args)) if files.is_empty() && args.is_empty() => skill.to_owned(),
        Some((skill, args)) => format!("{skill} {files}{args}"),
        None => files + typed,
    };
    (message, images)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat as Format, Rgba, RgbaImage};

    fn encoded(width: u32, height: u32, format: Format) -> Vec<u8> {
        let mut bytes = Vec::new();
        let image = DynamicImage::from(RgbaImage::from_pixel(width, height, Rgba([255, 0, 0, 0])));
        let image = if format == Format::Jpeg { image.into_rgb8().into() } else { image };
        image.write_to(&mut Cursor::new(&mut bytes), format).unwrap();
        bytes
    }

    fn sent(name: &str, bytes: Vec<u8>) -> api::Image {
        let mime_type = image_type(name.rsplit_once('.').unwrap().1).unwrap();
        match prepare_image(name, mime_type, bytes) {
            Ok(Content::Image { image, .. }) => image,
            Ok(Content::Text(_)) => panic!("not an image"),
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn small_images_go_as_they_are() {
        for (name, format) in [("a.png", Format::Png), ("a.JPG", Format::Jpeg), ("a.gif", Format::Gif)] {
            let bytes = encoded(40, 20, format);
            let image = sent(name, bytes.clone());
            assert_eq!(image.data, BASE64_STANDARD.encode(bytes));
            assert_eq!(image.mime_type, format.to_mime_type());
        }
    }

    #[test]
    fn large_and_odd_images_are_sent_as_jpeg() {
        for (name, format, size, expected) in [
            ("wide.png", Format::Png, (4096, 1000), (2048, 500)),
            ("tall.png", Format::Png, (3, 3000), (2, 2048)),
            ("small.bmp", Format::Bmp, (40, 20), (40, 20)),
        ] {
            let image = sent(name, encoded(size.0, size.1, format));
            assert_eq!(image.mime_type, "image/jpeg");
            let decoded = decode(&BASE64_STANDARD.decode(image.data).unwrap()).unwrap();
            assert_eq!((decoded.width(), decoded.height()), expected, "{name}");
            // The transparent pixels turned white.
            assert!(decoded.to_rgb8().get_pixel(0, 0).0.iter().all(|c| *c > 250));
        }
    }

    #[test]
    fn an_image_without_pixels_or_with_too_many_is_refused() {
        // Its header says this size.
        let gif = |width: u16, height: u16| {
            let mut bytes = encoded(3, 2, Format::Gif);
            bytes[6..10].copy_from_slice(&[width.to_le_bytes(), height.to_le_bytes()].concat());
            bytes
        };
        assert_eq!(image_size(&gif(3, 2)), Some((3, 2)));
        for (width, height) in [(0, 5), (5, 0), (0, 0), (u16::MAX, u16::MAX)] {
            assert_eq!(image_size(&gif(width, height)), None, "{width}x{height}");
            assert!(decode(&gif(width, height)).is_err());
        }
    }

    #[test]
    fn a_thin_image_covers_its_place_from_its_middle() {
        let mut image = RgbaImage::from_pixel(1, 60_000, Rgba([255, 0, 0, 255]));
        (29_900..30_100).for_each(|y| image.put_pixel(0, y, Rgba([0, 0, 255, 255])));
        let start = std::time::Instant::now();
        let covered = cover(&image.into(), 160, 160).into_rgba8();
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        assert_eq!((covered.dimensions(), covered.get_pixel(80, 80).0), ((160, 160), [0, 0, 255, 255]));
        let wide = cover(&RgbaImage::new(300, 100).into(), 80, 80);
        assert_eq!((wide.width(), wide.height()), (80, 80));
    }

    #[test]
    fn unreadable_files_are_refused() {
        let error = prepare_image("a.png", "image/png", b"nope".into()).err().unwrap();
        assert_eq!(error, "Couldn't read a.png");
        let text = |bytes: &[u8]| prepare_text("a", bytes.to_vec());
        assert_eq!(text(b"\xef\xbb\xbfhi").unwrap(), "hi");
        assert_eq!(text(b"").unwrap_err(), "a is empty");
        assert_eq!(text(b"a\0b").unwrap_err(), "a isn't a text file");
        assert_eq!(text(b"\xff\xfe").unwrap_err(), "a isn't a text file");
        assert_eq!(text(&vec![b'a'; MAX_TEXT_BYTES + 1]).unwrap_err(), "a is too large (over 512 KB)");
        assert!(text(&vec![b'a'; MAX_TEXT_BYTES]).is_ok());

        let prepare = |path: &str, images| Attachment::prepare(Source::Path(path.into()), images).err();
        assert_eq!(prepare("/no/a.txt", true).unwrap(), "Couldn't read a.txt");
        assert_eq!(prepare("/", true).unwrap(), "Couldn't read /");
        assert_eq!(prepare("/no/a.png", false).unwrap(), "The current model doesn't accept images (a.png)");
    }

    #[test]
    fn files_go_ahead_of_the_text_but_after_a_skill() {
        let bytes = encoded(4, 4, Format::Png);
        let files = [
            Attachment::new("a.ts", Content::Text("x".into())),
            Attachment::new("a.png", prepare_image("a.png", "image/png", bytes).unwrap()),
        ];
        let block = "<file name=\"a.ts\" length=\"1\">\nx\n</file>\n";
        let (message, images) = compose_prompt("look", &files);
        assert_eq!((message, images.len()), (format!("{block}look"), 1));
        assert_eq!(compose_prompt("/skill:review look", &files).0, format!("/skill:review {block}look"));
        assert_eq!(compose_prompt("/skill:review", &[]).0, "/skill:review");
        assert_eq!(compose_prompt("/commit now", &files).0, format!("{block}/commit now"));
    }
}
