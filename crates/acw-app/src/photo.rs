//! The photo of a print that went wrong (F-907; architecture, "A print that
//! went wrong").
//!
//! A phone's photo is up to 12 MB large and says where and when it was taken.
//! The project keeps neither: the core turns the photo upright, makes it
//! smaller and writes it anew as a JPEG with nothing but the picture (NF-13).
//! It lies in `references/`, which git leaves out unless the user says that a
//! file may be passed on, and nobody says so of a photo.
//!
//! The model gets it only after the user's click
//! ([`crate::workbench::Workbench::chat_ask_print`]).

use std::io::Cursor;
use std::path::Path;

use acw_core::reference::{Format, MAX_PIXELS};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use serde::Serialize;

use crate::imports;
use crate::workbench::Failure;

/// The extensions the file dialog offers.
pub const EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// What the photo is called in the conversation. What it was called on the
/// user's disk stays there.
pub const NAME: &str = "print.jpg";

/// The longest side of the kept photo, in pixels. The models read a picture
/// at about this size, and a layer line still shows.
const LONGEST: u32 = 1568;

/// How good the JPEG is, of 100.
const QUALITY: u8 = 85;

/// The most memory a photo may take while it is read, in bytes: 100 million
/// pixels in three colours, and their half again.
const MEMORY: u64 = 512 * 1024 * 1024;

/// A photo that waits for the user to save the print's record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Taken {
    /// Its name in the project: the SHA-256 of its bytes and what it is.
    pub file: String,
    pub size_px: [u32; 2],
}

/// Reads the photo at `path` and puts a clean copy where the files of the
/// project at `root` wait.
pub fn take(root: &Path, path: &Path) -> Result<Taken, Failure> {
    let (_, bytes) = imports::read(path)?;
    let (clean, size_px) = clean(&bytes)?;
    let file = acw_store::references::stage(root, Format::Jpg, &clean)?;
    Ok(Taken { file, size_px })
}

/// The picture in `bytes` upright, no longer than [`LONGEST`], as a JPEG that
/// says nothing of where it is from, with its size.
fn clean(bytes: &[u8]) -> Result<(Vec<u8>, [u32; 2]), Failure> {
    let kind = || Failure::new("photo_kind", "the file is no JPEG, PNG or WebP photo");
    // By its first bytes, whatever it is called.
    let format = imports::format_of("", bytes).map_err(|_| kind())?;
    if !format.is_image() {
        return Err(kind());
    }
    // How large it says it is, before anything is unpacked.
    imports::image(bytes)?;
    let broken = |err: image::ImageError| Failure::new("import_broken", err.to_string());
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| Failure::new("import_broken", err.to_string()))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PIXELS);
    limits.max_image_height = Some(MAX_PIXELS);
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let turned = decoder.orientation().map_err(broken)?;
    let mut photo = DynamicImage::from_decoder(decoder).map_err(broken)?;
    if photo.width().max(photo.height()) > LONGEST {
        photo = photo.resize(LONGEST, LONGEST, FilterType::Triangle);
    }
    photo.apply_orientation(turned);
    let photo = photo.into_rgb8();
    let size = [photo.width(), photo.height()];
    let mut clean = Vec::new();
    JpegEncoder::new_with_quality(&mut clean, QUALITY)
        .encode_image(&photo)
        .map_err(broken)?;
    Ok((clean, size))
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgb, RgbImage};

    use super::*;

    /// A photo `wide` by `high`, red on its left half and blue on its right.
    fn picture(wide: u32, high: u32, format: ImageFormat) -> Vec<u8> {
        let photo = RgbImage::from_fn(wide, high, |x, _| {
            Rgb(if x < wide / 2 {
                [220, 20, 20]
            } else {
                [20, 20, 220]
            })
        });
        let mut bytes = Vec::new();
        photo
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    /// The same as a phone held on its side writes it: turned by a quarter to
    /// the right, and taken at a place.
    fn from_a_phone(jpeg: &[u8]) -> Vec<u8> {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01".to_vec();
        exif.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0");
        exif.extend(b"GPS 52.52 13.40");
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe1];
        bytes.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
        bytes.extend(exif);
        bytes.extend(&jpeg[2..]);
        bytes
    }

    fn read_back(bytes: &[u8]) -> RgbImage {
        image::load_from_memory(bytes).unwrap().into_rgb8()
    }

    #[test]
    fn a_photo_is_kept_upright_and_smaller_and_says_nothing_of_where_it_is_from() {
        let phone = from_a_phone(&picture(2000, 1000, ImageFormat::Jpeg));
        assert!(phone.windows(3).any(|w| w == b"GPS"));
        let (kept, size) = clean(&phone).unwrap();
        assert_eq!(size, [784, 1568]);
        assert!(!kept.windows(3).any(|w| w == b"GPS"));
        assert!(!kept.windows(4).any(|w| w == b"Exif"));
        let kept = read_back(&kept);
        assert_eq!([kept.width(), kept.height()], size);
        // The left half is on top once it is turned.
        let red = kept.get_pixel(400, 100);
        let blue = kept.get_pixel(400, 1450);
        assert!(red[0] > 150 && red[2] < 90, "{red:?}");
        assert!(blue[2] > 150 && blue[0] < 90, "{blue:?}");
    }

    #[test]
    fn a_small_photo_keeps_its_size_whatever_format_it_comes_in() {
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let (kept, size) = clean(&picture(320, 240, format)).unwrap();
            assert_eq!(size, [320, 240], "{format:?}");
            assert!(kept.starts_with(&[0xff, 0xd8, 0xff]), "{format:?}");
        }
    }

    #[test]
    fn what_is_no_photo_says_why() {
        let code = |bytes: &[u8]| clean(bytes).unwrap_err().code;
        assert_eq!(code(b"ftypheic"), "photo_kind");
        assert_eq!(code(b"ISO-10303-21;"), "photo_kind");
        let whole = picture(64, 64, ImageFormat::Png);
        assert_eq!(code(&whole[..whole.len() / 2]), "import_broken");
        // One that says it is a hundred thousand pixels wide is not unpacked.
        let mut wide = whole;
        wide[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        assert_eq!(code(&wide), "import_pixels");
    }

    #[test]
    fn a_photo_waits_until_its_record_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("IMG_0042.jpg");
        std::fs::write(&photo, picture(64, 48, ImageFormat::Jpeg)).unwrap();
        let taken = take(dir.path(), &photo).unwrap();
        assert_eq!(taken.size_px, [64, 48]);
        assert!(!taken.file.contains("IMG"));
        let waits = acw_store::references::waiting(dir.path()).join(&taken.file);
        assert!(waits.is_file());
        assert!(!acw_store::references::folder(dir.path()).exists());
    }
}
