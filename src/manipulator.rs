//! Derived files: the PHP package's `FileManipulator`, image generators, image optimizers, and
//! `ResponsiveImageGenerator`.

use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;

use base64::Engine;
use image::{DynamicImage, GenericImageView, ImageFormat};
use laravel::model::update;
use serde_json::{Map, Value, json};

use crate::config;
use crate::conversion::Conversion;
use crate::events::{self, ConversionHasBeenCompleted, ConversionWillStart, ResponsiveImagesGenerated};
use crate::generators;
use crate::media::Media;
use crate::registry;

/// What the conversions of a media start from: the image of an image, a video's frame, or a PDF's
/// page. `None` when nothing can be made of the file: `ImageGeneratorFactory`.
fn base_image(media: &Media, original: &[u8], conversion: Option<&Conversion>) -> Option<Vec<u8>> {
    let mime = media.mime_type.as_deref().unwrap_or_default();
    if mime.starts_with("image/") && mime != "image/svg+xml" {
        return Some(original.to_vec());
    }
    let config = config::current();
    let temporary = temporary_dir();
    let input = temporary.join(format!("original.{}", media.extension()));
    std::fs::write(&input, original).ok()?;
    let output = temporary.join("frame.jpg");

    let succeeded = if mime.starts_with("video/") {
        // `Video`: a frame at the conversion's second, clamped to the duration.
        let seconds = conversion.map_or(0.0, Conversion::video_frame_second);
        let duration = Command::new(&config.ffprobe_path)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&input)
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .and_then(|text| text.trim().parse::<f64>().ok())
            .unwrap_or(seconds);
        let seconds = seconds.clamp(0.0, duration.max(0.0));
        Command::new(&config.ffmpeg_path)
            .args(["-y", "-loglevel", "error", "-ss", &seconds.to_string(), "-i"])
            .arg(&input)
            .args(["-frames:v", "1"])
            .arg(&output)
            .status()
            .is_ok_and(|status| status.success())
    } else if mime == "application/pdf" {
        // `Pdf`: the conversion's page, with Ghostscript, as spatie/pdf-to-image does.
        let page = conversion.map_or(1, Conversion::get_pdf_page_number).to_string();
        Command::new(&config.ghostscript_path)
            .args(["-q", "-dNOPAUSE", "-dBATCH", "-dSAFER", "-sDEVICE=jpeg", "-r144"])
            .arg(format!("-dFirstPage={page}"))
            .arg(format!("-dLastPage={page}"))
            .arg(format!("-sOutputFile={}", output.display()))
            .arg(&input)
            .status()
            .is_ok_and(|status| status.success())
    } else {
        false
    };

    let bytes = succeeded.then(|| std::fs::read(&output).ok()).flatten();
    let _ = std::fs::remove_dir_all(&temporary);
    bytes
}

/// Whether conversions can be made of the media: `canConvertMedia`.
pub(crate) fn can_convert(media: &Media) -> bool {
    let mime = media.mime_type.as_deref().unwrap_or_default();
    (mime.starts_with("image/") && mime != "image/svg+xml") || mime.starts_with("video/") || mime == "application/pdf"
}

fn temporary_dir() -> PathBuf {
    let directory = std::env::temp_dir().join(format!("media-library-{}", uuid::Uuid::new_v4().simple()));
    let _ = std::fs::create_dir_all(&directory);
    directory
}

/// Runs the configured image optimizers that are installed: spatie/image-optimizer, which picks
/// the optimizers for the file's type and skips missing binaries.
fn optimize(bytes: Vec<u8>, extension: &str) -> Vec<u8> {
    let binaries: &[&str] = match extension.to_lowercase().as_str() {
        "jpg" | "jpeg" | "pjpg" => &["jpegoptim"],
        "png" => &["pngquant", "optipng"],
        "gif" => &["gifsicle"],
        "webp" => &["cwebp"],
        "avif" => &["avifenc"],
        "svg" => &["svgo"],
        _ => &[],
    };
    let config = config::current();
    let temporary = temporary_dir();
    let path = temporary.join(format!("image.{extension}"));
    if std::fs::write(&path, &bytes).is_err() {
        return bytes;
    }
    for (binary, args) in &config.image_optimizers {
        if !binaries.contains(&binary.as_str()) {
            continue;
        }
        let args: Vec<String> = args
            .iter()
            .flat_map(|arg| arg.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
            .collect();
        let mut command = Command::new(binary);
        command.args(&args);
        match binary.as_str() {
            "pngquant" => {
                command.arg(&path).arg("--output").arg(&path);
            }
            "gifsicle" | "jpegoptim" | "optipng" => {
                command.arg(&path);
            }
            "svgo" => {
                command.arg("--input").arg(&path).arg("--output").arg(&path);
            }
            "cwebp" | "avifenc" => {
                command.arg(&path).arg("-o").arg(&path);
            }
            _ => continue,
        }
        let _ = command.status();
    }
    let optimized = std::fs::read(&path)
        .ok()
        .filter(|optimized| !optimized.is_empty())
        .unwrap_or(bytes);
    let _ = std::fs::remove_dir_all(&temporary);
    optimized
}

/// Makes the derived files of a media: `FileManipulator::createDerivedFiles`. Conversions run
/// right away, after the response (deferred), or on the queue, as each is marked; `queue_all`
/// queues them all.
pub(crate) async fn create_derived_files(
    media: Media,
    only: &[String],
    only_missing: bool,
    with_responsive_images: bool,
    queue_all: bool,
) -> laravel::Result<Media> {
    if !can_convert(&media) {
        return Ok(media);
    }
    let conversions: Vec<Conversion> = registry::conversions(&media)
        .all()
        .iter()
        .filter(|conversion| only.is_empty() || only.iter().any(|name| name == conversion.name()))
        .filter(|conversion| conversion.should_be_performed_on(&media.collection_name))
        .cloned()
        .collect();

    let (queued, now, deferred) = if queue_all {
        (conversions, Vec::new(), Vec::new())
    } else {
        let (deferred, rest): (Vec<_>, Vec<_>) = conversions.into_iter().partition(Conversion::should_be_deferred);
        let (queued, now): (Vec<_>, Vec<_>) = rest.into_iter().partition(Conversion::should_be_queued);
        (queued, now, deferred)
    };

    let media = perform_conversions(&now, media, only_missing).await?;

    if !deferred.is_empty() {
        let deferred_media = media.clone();
        laravel::task::background(async move {
            perform_conversions(&deferred, deferred_media, only_missing).await?;
            Ok(())
        })?;
    }
    if !queued.is_empty() {
        crate::jobs::dispatch_conversions(&media, queued, only_missing).await?;
    }
    if with_responsive_images
        && media
            .responsive_images
            .as_object()
            .is_some_and(|images| !images.is_empty())
    {
        crate::jobs::dispatch_responsive_images(&media).await?;
    }
    Ok(media)
}

/// Performs conversions now: `FileManipulator::performConversions`.
pub(crate) async fn perform_conversions(
    conversions: &[Conversion],
    mut media: Media,
    only_missing: bool,
) -> laravel::Result<Media> {
    if conversions.is_empty() {
        return Ok(media);
    }
    let disk = laravel::storage::disk(media.conversion_disk())?;
    let mut pending = Vec::new();
    for conversion in conversions {
        let path = format!(
            "{}/{}",
            generators::conversions_dir(&media),
            generators::conversion_file(conversion, &media.file_name)
        );
        if only_missing && disk.exists(&path).await? {
            continue;
        }
        pending.push((conversion.clone(), path));
    }
    if pending.is_empty() {
        return Ok(media);
    }

    let original_path = media.get_path_relative_to_root("")?;
    let original = laravel::storage::disk(&media.disk)?.get(&original_path).await?.to_vec();
    if original.is_empty() {
        return Ok(media);
    }

    let mut generated = media.get_generated_conversions();
    for (conversion, path) in pending {
        let Some(base) = base_image(&media, &original, Some(&conversion)) else {
            continue;
        };
        events::dispatch(ConversionWillStart {
            media: media.clone(),
            conversion: conversion.clone(),
            copied_original_file: original_path.clone(),
        })
        .await?;

        let source_name = if media
            .mime_type
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"))
        {
            media.file_name.clone()
        } else {
            format!("{}.jpg", crate::support::file_stem(&media.file_name))
        };
        let mut converted = conversion.perform(&base, &source_name)?;
        if conversion.should_be_optimized() {
            converted = optimize(converted, crate::support::extension(&path));
        }
        disk.put(&path, converted.clone()).await?;

        if conversion.should_generate_responsive_images() {
            media = generate_responsive_images(media, &converted, conversion.name(), conversion.get_quality()).await?;
        }

        generated.insert(conversion.name().to_owned(), Value::Bool(true));
        let generated_conversions = Value::Object(generated.clone());
        update!(media { generated_conversions }).await?;

        events::dispatch(ConversionHasBeenCompleted {
            media: media.clone(),
            conversion,
        })
        .await?;
    }
    Ok(media)
}

/// `FileSizeOptimizedWidthCalculator::calculateWidths`.
pub fn calculate_widths(file_size: u64, width: u32, height: u32) -> Vec<u32> {
    let mut widths = vec![width];
    if width == 0 || height == 0 {
        return widths;
    }
    let ratio = f64::from(height) / f64::from(width);
    let area = f64::from(height) * f64::from(width);
    let mut predicted = file_size as f64;
    let pixel_price = predicted / area;
    loop {
        predicted *= 0.7;
        let new_width = ((predicted / pixel_price) / ratio).sqrt().floor() as i64;
        if new_width < 20 || (predicted as i64) < 1024 * 10 {
            return widths;
        }
        widths.push(u32::try_from(new_width).unwrap_or(0));
    }
}

/// Generates the responsive images of an image, for the original (`media_library_original`)
/// or a conversion: `ResponsiveImageGenerator`.
pub(crate) async fn generate_responsive_images(
    mut media: Media,
    base: &[u8],
    conversion: &str,
    quality: Option<u8>,
) -> laravel::Result<Media> {
    let Ok(image) = image::load_from_memory(base) else {
        return Ok(media);
    };
    let format = image::guess_format(base).unwrap_or(ImageFormat::Jpeg);
    let extension = format.extensions_str().first().copied().unwrap_or("jpg");
    let disk = laravel::storage::disk(media.conversion_disk())?;
    let directory = generators::responsive_dir(&media);
    let stem = generators::responsive_file_name(&media.file_name);

    // `cleanResponsiveImages`: drop this conversion's earlier files.
    let mut responsive = media.responsive_images.as_object().cloned().unwrap_or_default();
    if let Some(old) = responsive
        .get(conversion)
        .and_then(|entry| entry["urls"].as_array())
        .cloned()
    {
        for file in old.iter().filter_map(Value::as_str) {
            disk.delete(&format!("{directory}/{file}")).await?;
        }
    }
    let mut files = Vec::new();
    let (width, height) = image.dimensions();
    for target in calculate_widths(base.len() as u64, width, height) {
        let resized = image.resize(target, u32::MAX, image::imageops::FilterType::Lanczos3);
        let bytes = encode(&resized, format, quality.unwrap_or(90))?;
        let bytes = optimize(bytes, extension);
        let file = format!("{stem}___{conversion}_{target}_{}.{extension}", resized.height());
        disk.put(&format!("{directory}/{file}"), bytes).await?;
        files.push(Value::String(file));
    }

    let mut entry = Map::new();
    entry.insert("urls".into(), Value::Array(files));
    if config::current().use_tiny_placeholders {
        // `Blurred`: 32 pixels wide, blurred, as a JPEG inside an SVG of the original's size.
        let tiny = image
            .resize(32, u32::MAX, image::imageops::FilterType::Triangle)
            .blur(5.0);
        let jpeg = encode(&tiny, ImageFormat::Jpeg, 90)?;
        let tiny_base64 = format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(jpeg)
        );
        let svg = format!(
            "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xml:space=\"preserve\" x=\"0\"\n y=\"0\" viewBox=\"0 0 {width} {height}\">\n\t<image width=\"{width}\" height=\"{height}\" xlink:href=\"{tiny_base64}\">\n\t</image>\n</svg>"
        );
        entry.insert(
            "base64svg".into(),
            json!(format!(
                "data:image/svg+xml;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(svg)
            )),
        );
    }
    responsive.insert(conversion.to_owned(), Value::Object(entry));
    let responsive_images = Value::Object(responsive);
    update!(media { responsive_images }).await?;

    if conversion == "media_library_original" {
        events::dispatch(ResponsiveImagesGenerated { media: media.clone() }).await?;
    }
    Ok(media)
}

/// Generates the original's responsive images from its file: `generateResponsiveImages($media)`.
pub(crate) async fn generate_original_responsive_images(media: Media) -> laravel::Result<Media> {
    let original = laravel::storage::disk(&media.disk)?
        .get(&media.get_path_relative_to_root("")?)
        .await?
        .to_vec();
    generate_responsive_images(media, &original, "media_library_original", None).await
}

fn encode(image: &DynamicImage, format: ImageFormat, quality: u8) -> laravel::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if format == ImageFormat::Jpeg {
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
        image
            .to_rgb8()
            .write_with_encoder(encoder)
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
    } else {
        image
            .write_to(&mut Cursor::new(&mut bytes), format)
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::calculate_widths;

    #[test]
    fn widths_shrink_like_php() {
        let widths = calculate_widths(300_000, 1000, 500);
        assert_eq!(widths[0], 1000);
        assert!(widths.windows(2).all(|pair| pair[1] < pair[0]));
        assert!(*widths.last().unwrap() >= 20);
        assert_eq!(calculate_widths(5_000, 100, 100), vec![100]);
    }
}
