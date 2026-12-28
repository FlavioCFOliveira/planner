//! Photo processing: format detection by content, decoding limits, first frame of animated
//! input, centre square crop, resize to 256 × 256 and lossless WebP encoding with `image`
//! (architecture.md, User photo storage; FR-IDN-006). The bytes produced are stored through
//! `IPhotoStore` by the Identity unit; nothing here performs I/O.

use std::io::Cursor;

use image::codecs::png::PngDecoder;
use image::codecs::webp::{WebPDecoder, WebPEncoder};
use image::error::ImageError;
use image::imageops::FilterType;
use image::{
    AnimationDecoder, DynamicImage, ExtendedColorType, Frames, ImageDecoder, ImageFormat,
    ImageReader, Limits,
};
use planner_business_contracts::error::{BusinessError, Code, ErrorKind, FieldCode};

use crate::internal::input::invalid_field;
use crate::internal::refusal::internal;

/// The largest accepted file, 2 MiB (architecture.md, User photo storage; FR-IDN-006).
pub const MAX_FILE_BYTES: usize = planner_business_contracts::dto::MAX_PHOTO_BYTES;

/// The largest accepted width and height, in pixels (architecture.md, User photo storage).
const MAX_DIMENSION: u32 = 8_192;

/// The largest decoder allocation, 256 MiB (architecture.md, User photo storage).
const MAX_ALLOC: u64 = 256 * 1024 * 1024;

/// The side of the stored square photo, in pixels.
const SIDE: u32 = 256;

/// The decoding limits: 8,192 × 8,192 pixels and 256 MiB. `Limits` is `#[non_exhaustive]`, so
/// it is built from its default and then set.
fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC);
    limits
}

/// `VALIDATION_FAILED` on `photo`: the file is not a PNG, JPEG or WebP image that decodes
/// (architecture.md, User photo storage).
fn not_an_image() -> BusinessError {
    invalid_field("photo", FieldCode::Malformed, "FR-IDN-006")
}

/// The refusal of a decoding error: `IMAGE_TOO_LARGE` over the limits (status 400 by code,
/// LA33), otherwise `VALIDATION_FAILED`.
fn decode_refusal(error: &ImageError) -> BusinessError {
    match error {
        ImageError::Limits(_) => BusinessError::new(
            ErrorKind::Validation,
            Code::ImageTooLarge,
            "The image exceeds the decoding limits.",
        )
        .with_requirement("FR-IDN-006"),
        _ => not_an_image(),
    }
}

/// The first frame of animated input (architecture.md, User photo storage).
fn first_frame(mut frames: Frames<'_>) -> Result<DynamicImage, BusinessError> {
    match frames.next() {
        Some(Ok(frame)) => Ok(DynamicImage::ImageRgba8(frame.into_buffer())),
        Some(Err(error)) => Err(decode_refusal(&error)),
        None => Err(not_an_image()),
    }
}

/// Decodes `content` by its content type, under the limits.
fn decode(content: &[u8]) -> Result<DynamicImage, BusinessError> {
    let reader = ImageReader::new(Cursor::new(content))
        .with_guessed_format()
        .map_err(|_| not_an_image())?;
    match reader.format() {
        Some(ImageFormat::Png) => {
            let decoder = PngDecoder::with_limits(Cursor::new(content), limits())
                .map_err(|e| decode_refusal(&e))?;
            if decoder.is_apng().map_err(|e| decode_refusal(&e))? {
                first_frame(
                    decoder
                        .apng()
                        .map_err(|e| decode_refusal(&e))?
                        .into_frames(),
                )
            } else {
                DynamicImage::from_decoder(decoder).map_err(|e| decode_refusal(&e))
            }
        }
        Some(ImageFormat::WebP) => {
            let mut decoder =
                WebPDecoder::new(Cursor::new(content)).map_err(|e| decode_refusal(&e))?;
            decoder
                .set_limits(limits())
                .map_err(|e| decode_refusal(&e))?;
            if decoder.has_animation() {
                first_frame(decoder.into_frames())
            } else {
                DynamicImage::from_decoder(decoder).map_err(|e| decode_refusal(&e))
            }
        }
        Some(ImageFormat::Jpeg) => {
            let mut reader = reader;
            reader.limits(limits());
            reader.decode().map_err(|e| decode_refusal(&e))
        }
        _ => Err(not_an_image()),
    }
}

/// The stored photo of the uploaded `content`: the decoded image cropped to its centred square,
/// resized to 256 × 256 and encoded as lossless WebP (VP8L). Re-encoding from pixels writes no
/// input metadata. A file over 2 MiB is refused with `VALIDATION_FAILED` `TOO_LONG` before
/// decoding (FR-IDN-006).
pub fn process(content: &[u8]) -> Result<Vec<u8>, BusinessError> {
    if content.len() > MAX_FILE_BYTES {
        return Err(invalid_field("photo", FieldCode::TooLong, "FR-IDN-006"));
    }
    let image = decode(content)?;
    let side = image.width().min(image.height());
    if side == 0 {
        return Err(not_an_image());
    }
    let square = image.crop_imm(
        (image.width() - side) / 2,
        (image.height() - side) / 2,
        side,
        side,
    );
    let pixels = square
        .resize_exact(SIDE, SIDE, FilterType::Lanczos3)
        .into_rgba8();
    let mut out = Vec::new();
    WebPEncoder::new_lossless(&mut out)
        .encode(pixels.as_raw(), SIDE, SIDE, ExtendedColorType::Rgba8)
        .map_err(|e| internal(&format!("WebP encoding failed: {e}")))?;
    Ok(out)
}

/// [`process`] on a blocking thread, so the decode and encode never block the runtime.
pub async fn process_blocking(content: Vec<u8>) -> Result<Vec<u8>, BusinessError> {
    tokio::task::spawn_blocking(move || process(&content))
        .await
        .map_err(|e| internal(&format!("photo processing task failed: {e}")))?
}
