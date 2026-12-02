//! Where files go and what they're called: the PHP package's `PathGenerator`, `UrlGenerator` and
//! `FileNamer`, which the `path_generator`, `custom_path_generators`, `url_generator` and
//! `file_namer` settings swap.

use std::fmt;
use std::sync::Arc;

use crate::conversion::Conversion;
use crate::media::Media;
use crate::support;

/// The directories of a media's files: `PathGenerator`. Paths end with `/`, as PHP's do.
pub trait PathGenerator: Send + Sync + 'static {
    /// The original's directory: `getPath`. `{prefix}/{id}/` by default.
    fn get_path(&self, media: &Media) -> String {
        format!("{}/", support::base_path(media.id, &crate::config::current()))
    }

    /// The conversions' directory: `getPathForConversions`. `{id}/conversions/` by default.
    fn get_path_for_conversions(&self, media: &Media) -> String {
        format!("{}conversions/", self.get_path(media))
    }

    /// The responsive images' directory: `getPathForResponsiveImages`.
    fn get_path_for_responsive_images(&self, media: &Media) -> String {
        format!("{}responsive-images/", self.get_path(media))
    }
}

/// The default `DefaultPathGenerator`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultPathGenerator;

impl PathGenerator for DefaultPathGenerator {}

/// File names: `FileNamer`.
pub trait FileNamer: Send + Sync + 'static {
    /// The stored original's name, without extension: `originalFileName`.
    fn original_file_name(&self, file_name: &str) -> String {
        support::file_stem(file_name).to_owned()
    }

    /// A conversion's name, without extension: `conversionFileName`. `{stem}-{conversion}`.
    fn conversion_file_name(&self, file_name: &str, conversion: &Conversion) -> String {
        format!("{}-{}", support::file_stem(file_name), conversion.name())
    }

    /// The base of responsive images' names: `responsiveFileName`.
    fn responsive_file_name(&self, file_name: &str) -> String {
        support::file_stem(file_name).to_owned()
    }
}

/// The default `DefaultFileNamer`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultFileNamer;

impl FileNamer for DefaultFileNamer {}

/// URLs: `UrlGenerator`. Return `None` to use the disk's URL of the path, the default.
pub trait UrlGenerator: Send + Sync + 'static {
    /// The URL of `path`, relative to the disk's root.
    fn get_url(&self, media: &Media, path: &str) -> Option<String>;
}

/// The custom generators of the configuration section.
#[derive(Clone, Default)]
pub struct Generators {
    pub(crate) path: Option<Arc<dyn PathGenerator>>,
    pub(crate) custom_paths: Vec<(String, Arc<dyn PathGenerator>)>,
    pub(crate) url: Option<Arc<dyn UrlGenerator>>,
    pub(crate) namer: Option<Arc<dyn FileNamer>>,
}

impl fmt::Debug for Generators {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Generators")
            .field("path", &self.path.is_some())
            .field(
                "custom_paths",
                &self.custom_paths.iter().map(|(model, _)| model).collect::<Vec<_>>(),
            )
            .field("url", &self.url.is_some())
            .field("namer", &self.namer.is_some())
            .finish()
    }
}

impl Generators {
    /// The path generator of a media: its model's custom one, or the configured one.
    pub(crate) fn path_for(&self, media: &Media) -> Arc<dyn PathGenerator> {
        self.custom_paths
            .iter()
            .find(|(model, _)| *model == media.model_type)
            .map(|(_, generator)| Arc::clone(generator))
            .or_else(|| self.path.clone())
            .unwrap_or_else(|| Arc::new(DefaultPathGenerator))
    }

    pub(crate) fn namer(&self) -> Arc<dyn FileNamer> {
        self.namer.clone().unwrap_or_else(|| Arc::new(DefaultFileNamer))
    }
}

fn current() -> Generators {
    crate::config::current().generators
}

/// The original's directory, without the trailing `/`.
pub(crate) fn media_dir(media: &Media) -> String {
    current()
        .path_for(media)
        .get_path(media)
        .trim_end_matches('/')
        .to_owned()
}

/// The conversions' directory, without the trailing `/`.
pub(crate) fn conversions_dir(media: &Media) -> String {
    current()
        .path_for(media)
        .get_path_for_conversions(media)
        .trim_end_matches('/')
        .to_owned()
}

/// The responsive images' directory, without the trailing `/`.
pub(crate) fn responsive_dir(media: &Media) -> String {
    current()
        .path_for(media)
        .get_path_for_responsive_images(media)
        .trim_end_matches('/')
        .to_owned()
}

/// A conversion's file name with its extension: `Conversion::getConversionFile`.
pub(crate) fn conversion_file(conversion: &Conversion, file_name: &str) -> String {
    let base = current().namer().conversion_file_name(file_name, conversion);
    let original = support::extension(file_name);
    let extension = conversion.result_extension(original);
    let extension = if extension.is_empty() {
        original.to_owned()
    } else {
        extension
    };
    format!("{base}.{extension}")
}

/// The stored original's name: the namer's name with the sanitized extension.
pub(crate) fn original_file_name(sanitized: &str) -> String {
    let stem = current().namer().original_file_name(sanitized);
    let extension = support::extension(sanitized);
    if extension.is_empty() {
        stem
    } else {
        format!("{stem}.{extension}")
    }
}

/// The custom URL of a path, when a URL generator is configured.
pub(crate) fn custom_url(media: &Media, path: &str) -> Option<String> {
    current()
        .url
        .as_ref()
        .and_then(|generator| generator.get_url(media, path))
}

/// The base of a media's responsive image names.
pub(crate) fn responsive_file_name(file_name: &str) -> String {
    current().namer().responsive_file_name(file_name)
}
