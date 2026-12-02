//! Media collections: `Spatie\MediaLibrary\MediaCollections\MediaCollection`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// The properties of a file being added, which `accepts_file` checks:
/// `Spatie\MediaLibrary\MediaCollections\File`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The file's name.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Its MIME type.
    pub mime_type: String,
}

impl fmt::Display for File {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "name: {}, size: {}, mime: {}",
            self.name, self.size, self.mime_type
        )
    }
}

type AcceptsFile = Arc<dyn Fn(&File) -> bool + Send + Sync>;

/// A collection of a model's media, with its rules: `MediaCollection`.
///
/// ```ignore
/// collections.add_media_collection("avatar").single_file().accepts_mime_types(["image/jpeg", "image/png"]);
/// ```
#[derive(Clone)]
pub struct MediaCollection {
    /// The collection's name.
    pub name: String,
    pub(crate) disk_name: Option<String>,
    pub(crate) conversions_disk_name: Option<String>,
    pub(crate) accepts_file: Option<AcceptsFile>,
    pub(crate) accepts_mime_types: Vec<String>,
    pub(crate) collection_size_limit: Option<usize>,
    pub(crate) fallback_urls: BTreeMap<String, String>,
    pub(crate) fallback_paths: BTreeMap<String, String>,
    pub(crate) responsive_images: bool,
}

impl fmt::Debug for MediaCollection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MediaCollection")
            .field("name", &self.name)
            .field("disk_name", &self.disk_name)
            .field("collection_size_limit", &self.collection_size_limit)
            .finish_non_exhaustive()
    }
}

impl MediaCollection {
    /// A collection without rules: `MediaCollection::create($name)`.
    #[must_use]
    pub fn create(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            disk_name: None,
            conversions_disk_name: None,
            accepts_file: None,
            accepts_mime_types: Vec::new(),
            collection_size_limit: None,
            fallback_urls: BTreeMap::new(),
            fallback_paths: BTreeMap::new(),
            responsive_images: false,
        }
    }

    /// Stores the collection's files on `disk`: `useDisk`.
    pub fn use_disk(&mut self, disk: impl Into<String>) -> &mut Self {
        self.disk_name = Some(disk.into());
        self
    }

    /// Stores the collection's conversions on `disk`: `storeConversionsOnDisk`.
    pub fn store_conversions_on_disk(&mut self, disk: impl Into<String>) -> &mut Self {
        self.conversions_disk_name = Some(disk.into());
        self
    }

    /// Accepts only files `accepts` returns `true` for: `acceptsFile`.
    pub fn accepts_file(&mut self, accepts: impl Fn(&File) -> bool + Send + Sync + 'static) -> &mut Self {
        self.accepts_file = Some(Arc::new(accepts));
        self
    }

    /// Accepts only files of these MIME types: `acceptsMimeTypes`.
    pub fn accepts_mime_types<S: Into<String>>(&mut self, mime_types: impl IntoIterator<Item = S>) -> &mut Self {
        self.accepts_mime_types = mime_types.into_iter().map(Into::into).collect();
        self
    }

    /// Keeps only the latest file: `singleFile`.
    pub fn single_file(&mut self) -> &mut Self {
        self.only_keep_latest(1)
    }

    /// Keeps only the latest `count` files: `onlyKeepLatest`.
    pub fn only_keep_latest(&mut self, count: usize) -> &mut Self {
        self.collection_size_limit = Some(count.max(1));
        self
    }

    /// Generates responsive images of the collection's images: `withResponsiveImages()`.
    pub fn with_responsive_images(&mut self) -> &mut Self {
        self.responsive_images = true;
        self
    }

    /// Generates responsive images when `condition` holds: `withResponsiveImagesIf()`.
    pub fn with_responsive_images_if(&mut self, condition: bool) -> &mut Self {
        self.responsive_images = condition;
        self
    }

    /// The URL of an empty collection, for a conversion or `""` for the original:
    /// `useFallbackUrl($url, $conversionName)`.
    pub fn use_fallback_url(&mut self, url: impl Into<String>, conversion: &str) -> &mut Self {
        self.fallback_urls.insert(fallback_key(conversion), url.into());
        self
    }

    /// The path of an empty collection: `useFallbackPath($path, $conversionName)`.
    pub fn use_fallback_path(&mut self, path: impl Into<String>, conversion: &str) -> &mut Self {
        self.fallback_paths.insert(fallback_key(conversion), path.into());
        self
    }

    /// Whether the collection accepts `file`: `acceptsFile` and `acceptsMimeTypes`.
    #[must_use]
    pub fn accepts(&self, file: &File) -> bool {
        if let Some(accepts) = &self.accepts_file
            && !accepts(file)
        {
            return false;
        }
        self.accepts_mime_types.is_empty() || self.accepts_mime_types.contains(&file.mime_type)
    }

    /// The fallback URL for a conversion, or the original's: `getFallbackMediaUrl`.
    #[must_use]
    pub fn fallback_url(&self, conversion: &str) -> Option<&str> {
        self.fallback_urls
            .get(&fallback_key(conversion))
            .or_else(|| self.fallback_urls.get("default"))
            .map(String::as_str)
    }

    /// The fallback path for a conversion, or the original's: `getFallbackMediaPath`.
    #[must_use]
    pub fn fallback_path(&self, conversion: &str) -> Option<&str> {
        self.fallback_paths
            .get(&fallback_key(conversion))
            .or_else(|| self.fallback_paths.get("default"))
            .map(String::as_str)
    }
}

/// PHP keys the original's fallback as `default`.
fn fallback_key(conversion: &str) -> String {
    if conversion.is_empty() {
        "default".to_owned()
    } else {
        conversion.to_owned()
    }
}

/// The collections a model registers: what PHP's `addMediaCollection` adds to.
#[derive(Debug, Clone, Default)]
pub struct MediaCollections(Vec<MediaCollection>);

impl MediaCollections {
    /// Adds a collection and returns it to configure: `addMediaCollection($name)`.
    pub fn add_media_collection(&mut self, name: impl Into<String>) -> &mut MediaCollection {
        self.0.push(MediaCollection::create(name));
        self.0.last_mut().expect("just pushed")
    }

    /// The collection named `name`: `getMediaCollection`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&MediaCollection> {
        self.0.iter().find(|collection| collection.name == name)
    }

    /// The collections, in the order they were added.
    #[must_use]
    pub fn all(&self) -> &[MediaCollection] {
        &self.0
    }
}
