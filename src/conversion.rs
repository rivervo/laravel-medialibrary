//! Image conversions: `Spatie\MediaLibrary\Conversions\Conversion`, performed with the
//! [`image`](https://crates.io/crates/image) crate instead of spatie/image (GD or Imagick).

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use serde::{Deserialize, Serialize};

use crate::support;

/// How an image is fitted into a width and height: spatie/image's `Fit` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// Resized to fit within the size, keeping its aspect ratio.
    Contain,
    /// Like `Contain`, but never enlarged.
    Max,
    /// Resized to fit within the size, then padded to it with white.
    Fill,
    /// Resized to exactly the size, ignoring its aspect ratio.
    Stretch,
    /// Resized to cover the size, then cropped to it around the center.
    Crop,
}

/// One step of a conversion, in the order they were added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Manipulation {
    /// `width($width)`: resized to the width, keeping the aspect ratio.
    Width(u32),
    /// `height($height)`: resized to the height, keeping the aspect ratio.
    Height(u32),
    /// `fit(Fit::..., $width, $height)`.
    Fit(Fit, u32, u32),
    /// `crop($width, $height)`: cropped around the center.
    Crop(u32, u32),
    /// `sharpen($amount)`, 0 to 100.
    Sharpen(f32),
    /// `blur($amount)`, 0 to 100.
    Blur(f32),
    /// `greyscale()`.
    Greyscale,
}

/// A conversion of a model's images, such as a thumbnail: `Conversion`.
///
/// ```ignore
/// conversions.add_media_conversion("thumb").width(368).height(232).sharpen(10.0);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conversion {
    name: String,
    manipulations: Vec<Manipulation>,
    format: String,
    quality: Option<u8>,
    keep_original_image_format: bool,
    perform_on_collections: Vec<String>,
    queued: bool,
    deferred: bool,
    optimize: bool,
    responsive_images: bool,
    video_frame_second: f64,
    pdf_page_number: u32,
}

impl Conversion {
    /// A conversion named `name`, which converts to `jpg` unless told otherwise, as PHP's.
    #[must_use]
    pub fn create(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            manipulations: Vec::new(),
            format: "jpg".to_owned(),
            quality: None,
            keep_original_image_format: false,
            perform_on_collections: Vec::new(),
            queued: crate::config::current().queue_conversions_by_default,
            deferred: false,
            optimize: true,
            responsive_images: false,
            video_frame_second: 0.0,
            pdf_page_number: 1,
        }
    }

    /// The conversion's name: `getName`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The manipulations, in order.
    #[must_use]
    pub fn manipulations(&self) -> &[Manipulation] {
        &self.manipulations
    }

    /// Resizes to `width`, keeping the aspect ratio.
    pub fn width(&mut self, width: u32) -> &mut Self {
        self.manipulations.push(Manipulation::Width(width));
        self
    }

    /// Resizes to `height`, keeping the aspect ratio.
    pub fn height(&mut self, height: u32) -> &mut Self {
        self.manipulations.push(Manipulation::Height(height));
        self
    }

    /// Fits into `width` × `height`.
    pub fn fit(&mut self, fit: Fit, width: u32, height: u32) -> &mut Self {
        self.manipulations.push(Manipulation::Fit(fit, width, height));
        self
    }

    /// Crops to `width` × `height` around the center.
    pub fn crop(&mut self, width: u32, height: u32) -> &mut Self {
        self.manipulations.push(Manipulation::Crop(width, height));
        self
    }

    /// Sharpens, by 0 to 100.
    pub fn sharpen(&mut self, amount: f32) -> &mut Self {
        self.manipulations.push(Manipulation::Sharpen(amount));
        self
    }

    /// Blurs, by 0 to 100.
    pub fn blur(&mut self, amount: f32) -> &mut Self {
        self.manipulations.push(Manipulation::Blur(amount));
        self
    }

    /// Converts to greyscale.
    pub fn greyscale(&mut self) -> &mut Self {
        self.manipulations.push(Manipulation::Greyscale);
        self
    }

    /// The result's format: `jpg`, `png`, `gif` or `webp`. `format('webp')`.
    pub fn format(&mut self, format: impl Into<String>) -> &mut Self {
        self.format = format.into();
        self
    }

    /// The JPEG quality, 1 to 100: `quality($quality)`.
    pub fn quality(&mut self, quality: u8) -> &mut Self {
        self.quality = Some(quality.clamp(1, 100));
        self
    }

    /// Keeps the original's format for JPEG, PNG, GIF and WebP images: `keepOriginalImageFormat`.
    pub fn keep_original_image_format(&mut self) -> &mut Self {
        self.keep_original_image_format = true;
        self
    }

    /// Only converts media of these collections: `performOnCollections`.
    pub fn perform_on_collections<S: Into<String>>(&mut self, collections: impl IntoIterator<Item = S>) -> &mut Self {
        self.perform_on_collections = collections.into_iter().map(Into::into).collect();
        self
    }

    /// Performs the conversion on the queue: `queued()`.
    pub fn queued(&mut self) -> &mut Self {
        self.queued = true;
        self.deferred = false;
        self
    }

    /// Performs the conversion right away: `nonQueued()`.
    pub fn non_queued(&mut self) -> &mut Self {
        self.queued = false;
        self.deferred = false;
        self
    }

    /// Performs the conversion after the response is sent, in a background task: `deferred()`.
    pub fn deferred(&mut self) -> &mut Self {
        self.deferred = true;
        self.queued = false;
        self
    }

    /// Doesn't run the image optimizers on the result: `nonOptimized()`.
    pub fn non_optimized(&mut self) -> &mut Self {
        self.optimize = false;
        self
    }

    /// Also generates responsive images of the result: `withResponsiveImages()`.
    pub fn with_responsive_images(&mut self) -> &mut Self {
        self.responsive_images = true;
        self
    }

    /// The second of a video to take the thumbnail from: `extractVideoFrameAtSecond()`.
    pub fn extract_video_frame_at_second(&mut self, seconds: f64) -> &mut Self {
        self.video_frame_second = seconds;
        self
    }

    /// The page of a PDF to take the thumbnail from: `pdfPageNumber()`.
    pub fn pdf_page_number(&mut self, page: u32) -> &mut Self {
        self.pdf_page_number = page.max(1);
        self
    }

    /// Whether the conversion runs after the response: `shouldBeDeferred`.
    #[must_use]
    pub fn should_be_deferred(&self) -> bool {
        self.deferred
    }

    /// Whether the optimizers run on the result.
    #[must_use]
    pub fn should_be_optimized(&self) -> bool {
        self.optimize
    }

    /// Whether responsive images of the result are generated: `shouldGenerateResponsiveImages`.
    #[must_use]
    pub fn should_generate_responsive_images(&self) -> bool {
        self.responsive_images
    }

    /// The video second of the thumbnail: `getExtractVideoFrameAtSecond`.
    #[must_use]
    pub fn video_frame_second(&self) -> f64 {
        self.video_frame_second
    }

    /// The PDF page of the thumbnail: `getPdfPageNumber`.
    #[must_use]
    pub fn get_pdf_page_number(&self) -> u32 {
        self.pdf_page_number
    }

    /// The JPEG quality, when set.
    #[must_use]
    pub fn get_quality(&self) -> Option<u8> {
        self.quality
    }

    /// Whether the conversion is marked as queued: `shouldBeQueued`.
    #[must_use]
    pub fn should_be_queued(&self) -> bool {
        self.queued
    }

    /// Whether the conversion applies to a collection: `shouldBePerformedOn`. No collections, or
    /// `*`, means every collection.
    #[must_use]
    pub fn should_be_performed_on(&self, collection: &str) -> bool {
        self.perform_on_collections.is_empty()
            || self
                .perform_on_collections
                .iter()
                .any(|name| name == collection || name == "*")
    }

    /// The result's extension: `getResultExtension`.
    #[must_use]
    pub fn result_extension(&self, original_extension: &str) -> String {
        if self.keep_original_image_format
            && ["jpg", "jpeg", "pjpg", "png", "gif", "webp", "avif"]
                .contains(&original_extension.to_lowercase().as_str())
        {
            return original_extension.to_owned();
        }
        self.format.clone()
    }

    /// The converted file's name, such as `photo-thumb.jpg`: `getConversionFile`.
    #[must_use]
    pub fn conversion_file(&self, file_name: &str) -> String {
        let extension = self.result_extension(support::extension(file_name));
        format!("{}-{}.{extension}", support::file_stem(file_name), self.name)
    }

    /// Converts an image: the bytes of the result.
    pub(crate) fn perform(&self, original: &[u8], file_name: &str) -> laravel::Result<Vec<u8>> {
        let mut image = image::load_from_memory(original).map_err(|error| laravel::Error::msg(format!("{error}")))?;

        for manipulation in &self.manipulations {
            image = apply(image, manipulation);
        }

        let extension = self.result_extension(support::extension(file_name)).to_lowercase();
        let mut bytes = Vec::new();
        match extension.as_str() {
            "jpg" | "jpeg" | "pjpg" => {
                let encoder = JpegEncoder::new_with_quality(&mut bytes, self.quality.unwrap_or(90));
                image
                    .to_rgb8()
                    .write_with_encoder(encoder)
                    .map_err(|error| laravel::Error::msg(format!("{error}")))?;
            }
            other => {
                let format = ImageFormat::from_extension(other)
                    .ok_or_else(|| laravel::Error::msg(format!("Unsupported conversion format `{other}`")))?;
                image
                    .write_to(&mut Cursor::new(&mut bytes), format)
                    .map_err(|error| laravel::Error::msg(format!("{error}")))?;
            }
        }
        Ok(bytes)
    }
}

fn apply(image: DynamicImage, manipulation: &Manipulation) -> DynamicImage {
    match *manipulation {
        Manipulation::Width(width) => {
            let height = scaled(image.height(), width, image.width());
            image.resize_exact(width.max(1), height, FilterType::Lanczos3)
        }
        Manipulation::Height(height) => {
            let width = scaled(image.width(), height, image.height());
            image.resize_exact(width, height.max(1), FilterType::Lanczos3)
        }
        Manipulation::Fit(fit, width, height) => match fit {
            Fit::Contain => image.resize(width, height, FilterType::Lanczos3),
            Fit::Max if image.width() <= width && image.height() <= height => image,
            Fit::Max => image.resize(width, height, FilterType::Lanczos3),
            Fit::Stretch => image.resize_exact(width, height, FilterType::Lanczos3),
            Fit::Crop => image.resize_to_fill(width, height, FilterType::Lanczos3),
            Fit::Fill => {
                let resized = image.resize(width, height, FilterType::Lanczos3);
                let mut canvas = RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]));
                let x = i64::from((width - resized.width()) / 2);
                let y = i64::from((height - resized.height()) / 2);
                image::imageops::overlay(&mut canvas, &resized.to_rgba8(), x, y);
                DynamicImage::ImageRgba8(canvas)
            }
        },
        Manipulation::Crop(width, height) => {
            let width = width.min(image.width());
            let height = height.min(image.height());
            let x = (image.width() - width) / 2;
            let y = (image.height() - height) / 2;
            image.crop_imm(x, y, width, height)
        }
        Manipulation::Sharpen(amount) => image.unsharpen(amount.clamp(0.0, 100.0) / 20.0, 1),
        Manipulation::Blur(amount) => image.blur(amount.clamp(0.0, 100.0) / 10.0),
        Manipulation::Greyscale => image.grayscale(),
    }
}

fn scaled(side: u32, target: u32, other: u32) -> u32 {
    if other == 0 {
        return 1;
    }
    ((u64::from(side) * u64::from(target)) / u64::from(other)).max(1) as u32
}

/// The conversions a model registers: what PHP's `addMediaConversion` adds to.
#[derive(Debug, Clone, Default)]
pub struct Conversions(Vec<Conversion>);

impl Conversions {
    /// Adds a conversion and returns it to configure: `addMediaConversion($name)`.
    pub fn add_media_conversion(&mut self, name: impl Into<String>) -> &mut Conversion {
        self.0.push(Conversion::create(name));
        self.0.last_mut().expect("just pushed")
    }

    /// The conversion named `name`.
    #[must_use]
    pub fn get_by_name(&self, name: &str) -> Option<&Conversion> {
        self.0.iter().find(|conversion| conversion.name == name)
    }

    /// The conversions, in the order they were added.
    #[must_use]
    pub fn all(&self) -> &[Conversion] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_files_are_named_like_php() {
        let mut conversion = Conversion::create("thumb");
        assert_eq!(conversion.conversion_file("photo.png"), "photo-thumb.jpg");
        conversion.keep_original_image_format();
        assert_eq!(conversion.conversion_file("photo.png"), "photo-thumb.png");
        assert_eq!(
            Conversion::create("thumb").format("webp").conversion_file("a.jpg"),
            "a-thumb.webp"
        );
    }

    #[test]
    fn images_are_resized() {
        let image = DynamicImage::ImageRgba8(RgbaImage::new(400, 200));
        let mut png = Vec::new();
        image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();

        let mut conversion = Conversion::create("thumb");
        conversion.width(100);
        let jpg = conversion.perform(&png, "a.png").unwrap();
        let result = image::load_from_memory(&jpg).unwrap();
        assert_eq!((result.width(), result.height()), (100, 50));

        let mut crop = Conversion::create("square");
        crop.fit(Fit::Crop, 50, 50).format("png");
        let result = image::load_from_memory(&crop.perform(&png, "a.png").unwrap()).unwrap();
        assert_eq!((result.width(), result.height()), (50, 50));
    }
}
