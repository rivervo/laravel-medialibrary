//! The `media` table's model: `Spatie\MediaLibrary\MediaCollections\Models\Media`.

use std::path::PathBuf;

use laravel::model::{model, update};
use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::config;
use crate::conversion::Conversion;
use crate::generators;
use crate::registry;
use crate::support;

/// A file associated with a model: a row of the `media` table, with the same columns as PHP's.
#[model(table = "media")]
pub struct Media {
    pub id: i64,
    /// The owner's morph type, such as `posts`.
    pub model_type: String,
    /// The owner's key.
    pub model_id: i64,
    pub uuid: Option<String>,
    pub collection_name: String,
    /// The name, without extension, as given by `using_name`.
    pub name: String,
    /// The stored file's name.
    pub file_name: String,
    pub mime_type: Option<String>,
    /// The disk the file is on.
    pub disk: String,
    /// The disk the conversions are on.
    pub conversions_disk: Option<String>,
    /// The size in bytes.
    pub size: i64,
    pub manipulations: Value,
    pub custom_properties: Value,
    /// The conversions that were generated: `{"thumb": true}`.
    pub generated_conversions: Value,
    pub responsive_images: Value,
    pub order_column: Option<i64>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl Media {
    /// The conversion named `conversion`, from the conversions the owner's model registers.
    ///
    /// # Errors
    ///
    /// Fails when the model registers no such conversion: `InvalidConversion`.
    pub fn conversion(&self, conversion: &str) -> laravel::Result<Conversion> {
        registry::conversions(self)
            .get_by_name(conversion)
            .cloned()
            .ok_or_else(|| laravel::Error::msg(format!("There is no conversion named `{conversion}`")))
    }

    /// The disk a conversion is on: the conversions disk, or the file's disk.
    pub(crate) fn conversion_disk(&self) -> &str {
        self.conversions_disk.as_deref().unwrap_or(&self.disk)
    }

    /// The path of the file, or of a conversion, relative to its disk's root:
    /// `getPathRelativeToRoot($conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails for a conversion the owner's model doesn't register.
    pub fn get_path_relative_to_root(&self, conversion: &str) -> laravel::Result<String> {
        if conversion.is_empty() {
            return Ok(format!("{}/{}", generators::media_dir(self), self.file_name));
        }
        let file = generators::conversion_file(&self.conversion(conversion)?, &self.file_name);
        Ok(format!("{}/{file}", generators::conversions_dir(self)))
    }

    /// The absolute path of the file, or of a conversion, on a local disk: `getPath`. On other
    /// disks, the path relative to the root.
    ///
    /// # Errors
    ///
    /// Fails for a conversion the owner's model doesn't register.
    pub fn get_path(&self, conversion: &str) -> laravel::Result<String> {
        let relative = self.get_path_relative_to_root(conversion)?;
        let disk = if conversion.is_empty() {
            &self.disk
        } else {
            self.conversion_disk()
        };
        Ok(match local_root(disk) {
            Some(root) => root.join(&relative).to_string_lossy().into_owned(),
            None => relative,
        })
    }

    /// The URL of the file, or of a conversion: `getUrl($conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the disk has no public URL, or for an unknown conversion.
    pub async fn get_url(&self, conversion: &str) -> laravel::Result<String> {
        let relative = self.get_path_relative_to_root(conversion)?;
        let disk = if conversion.is_empty() {
            self.disk.clone()
        } else {
            self.conversion_disk().to_owned()
        };
        let url = match generators::custom_url(self, &relative) {
            Some(url) => url,
            None => laravel::storage::disk(&disk)?.url(&relative).await?,
        };
        Ok(self.versioned(url))
    }

    /// `?v={updated_at}` when `version_urls` is on.
    fn versioned(&self, url: String) -> String {
        if !config::current().version_urls {
            return url;
        }
        match &self.updated_at {
            Some(updated_at) => format!("{url}?v={}", updated_at.as_second()),
            None => url,
        }
    }

    /// A URL that works until `expiration`, `temporary_url_default_lifetime` minutes from now by
    /// default: `getTemporaryUrl($expiration, $conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the disk can't make temporary URLs, or for an unknown conversion.
    pub async fn get_temporary_url(
        &self,
        expiration: Option<std::time::Duration>,
        conversion: &str,
    ) -> laravel::Result<String> {
        let relative = self.get_path_relative_to_root(conversion)?;
        let disk = if conversion.is_empty() {
            self.disk.clone()
        } else {
            self.conversion_disk().to_owned()
        };
        let lifetime = expiration
            .unwrap_or_else(|| std::time::Duration::from_secs(config::current().temporary_url_default_lifetime * 60));
        laravel::storage::disk(&disk)?.temporary_url(&relative, lifetime).await
    }

    /// The responsive images of the original, or of a conversion, as `(file name, width,
    /// height)`: what `responsiveImages()` lists.
    #[must_use]
    pub fn responsive_images_for(&self, conversion: &str) -> Vec<(String, u32, u32)> {
        let generated_for = if conversion.is_empty() {
            "media_library_original"
        } else {
            conversion
        };
        self.responsive_images[generated_for]["urls"]
            .as_array()
            .map(|urls| {
                urls.iter()
                    .filter_map(Value::as_str)
                    .filter_map(|file| {
                        responsive_properties(file)
                            .filter(|(name, _, _)| name == generated_for)
                            .map(|(_, width, height)| (file.to_owned(), width, height))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether responsive images were generated: `hasResponsiveImages($conversionName)`.
    #[must_use]
    pub fn has_responsive_images(&self, conversion: &str) -> bool {
        !self.responsive_images_for(conversion).is_empty()
    }

    /// The URLs of the responsive images: `getResponsiveImageUrls($conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the disk has no public URL.
    pub async fn get_responsive_image_urls(&self, conversion: &str) -> laravel::Result<Vec<String>> {
        let disk = if conversion.is_empty() {
            self.disk.clone()
        } else {
            self.conversion_disk().to_owned()
        };
        let directory = generators::responsive_dir(self);
        let mut urls = Vec::new();
        for (file, _, _) in self.responsive_images_for(conversion) {
            let relative = format!("{directory}/{file}");
            let url = match generators::custom_url(self, &relative) {
                Some(url) => url,
                None => laravel::storage::disk(&disk)?.url(&relative).await?,
            };
            urls.push(self.versioned(url));
        }
        Ok(urls)
    }

    /// The `srcset` of the responsive images, with the blurred placeholder as `32w` when there is
    /// one: `getSrcset($conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the disk has no public URL.
    pub async fn get_srcset(&self, conversion: &str) -> laravel::Result<String> {
        let widths: Vec<u32> = self
            .responsive_images_for(conversion)
            .iter()
            .map(|(_, width, _)| *width)
            .collect();
        let urls = self.get_responsive_image_urls(conversion).await?;
        let mut srcset: Vec<String> = urls
            .iter()
            .zip(widths)
            .map(|(url, width)| format!("{url} {width}w"))
            .collect();
        let generated_for = if conversion.is_empty() {
            "media_library_original"
        } else {
            conversion
        };
        if config::current().use_tiny_placeholders
            && let Some(svg) = self.responsive_images[generated_for]["base64svg"].as_str()
        {
            srcset.push(format!("{svg} 32w"));
        }
        Ok(srcset.join(", "))
    }

    /// A response that downloads the file, or a conversion: `toResponse($request, $conversion)`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read.
    pub async fn to_response(&self, conversion: &str) -> laravel::Result<laravel::http::Response> {
        self.build_response("attachment", conversion).await
    }

    /// A response that shows the file in the browser: `toInlineResponse($request, $conversion)`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read.
    pub async fn to_inline_response(&self, conversion: &str) -> laravel::Result<laravel::http::Response> {
        self.build_response("inline", conversion).await
    }

    async fn build_response(&self, disposition: &str, conversion: &str) -> laravel::Result<laravel::http::Response> {
        use laravel::http::{IntoResponse, StatusCode};
        use laravel::str::Str;

        let relative = self.get_path_relative_to_root(conversion)?;
        let disk_name = if conversion.is_empty() {
            self.disk.clone()
        } else {
            self.conversion_disk().to_owned()
        };
        let bytes = laravel::storage::disk(&disk_name)?.get(&relative).await?.to_vec();
        let mime = if conversion.is_empty() {
            self.mime_type
                .clone()
                .unwrap_or_else(|| "application/octet-stream".to_owned())
        } else {
            support::mime_type(&bytes, &relative)
        };
        let filename = self.file_name.ascii().replace('"', "'");
        let headers = [
            ("cache-control", "must-revalidate, post-check=0, pre-check=0".to_owned()),
            ("content-type", mime),
            ("content-length", bytes.len().to_string()),
            ("content-disposition", format!("{disposition}; filename=\"{filename}\"")),
            ("pragma", "public".to_owned()),
        ];
        let mut response = (StatusCode::OK, bytes).into_response();
        for (name, value) in headers {
            if let Ok(value) = value.parse() {
                response.headers_mut().insert(name, value);
            }
        }
        Ok(response)
    }

    /// Copies the media to another model: `copy($model, $collectionName, $diskName, $fileName)`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read or added.
    pub async fn copy<M: crate::has_media::HasMedia + Sync>(
        &self,
        model: &M,
        collection: &str,
        disk: &str,
        file_name: &str,
    ) -> laravel::Result<Media> {
        let bytes = self.contents().await?;
        let mut adder = model
            .add_media_from_bytes(bytes, &self.file_name)
            .using_name(self.name.clone())
            .with_custom_properties(self.custom_properties.clone());
        if let Some(order) = self.order_column {
            adder = adder.set_order(order);
        }
        if !file_name.is_empty() {
            adder = adder.using_file_name(file_name);
        }
        adder.to_media_collection_on_disk(collection, disk).await
    }

    /// Moves the media to another model, deleting this one: `move($model, ...)`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be copied or this media deleted.
    pub async fn move_to<M: crate::has_media::HasMedia + Sync>(
        self,
        model: &M,
        collection: &str,
        disk: &str,
        file_name: &str,
    ) -> laravel::Result<Media> {
        let copy = self.copy(model, collection, disk, file_name).await?;
        self.delete_with_files().await?;
        Ok(copy)
    }

    /// The absolute URL: `getFullUrl($conversionName)`. The same as [`get_url`](Self::get_url),
    /// whose URLs are already absolute.
    ///
    /// # Errors
    ///
    /// The same as [`get_url`](Self::get_url).
    pub async fn get_full_url(&self, conversion: &str) -> laravel::Result<String> {
        self.get_url(conversion).await
    }

    /// The file's contents.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read.
    pub async fn contents(&self) -> laravel::Result<Vec<u8>> {
        let path = self.get_path_relative_to_root("")?;
        Ok(laravel::storage::disk(&self.disk)?.get(&path).await?.to_vec())
    }

    /// The file's extension: `extension` attribute.
    #[must_use]
    pub fn extension(&self) -> &str {
        support::extension(&self.file_name)
    }

    /// The size, human readable, such as `1.5 MB`: `human_readable_size` attribute.
    #[must_use]
    pub fn human_readable_size(&self) -> String {
        support::human_readable_size(u64::try_from(self.size).unwrap_or_default())
    }

    /// Whether the custom property exists, with dot notation for nested ones:
    /// `hasCustomProperty`.
    #[must_use]
    pub fn has_custom_property(&self, name: &str) -> bool {
        self.get_custom_property(name).is_some()
    }

    /// A custom property, with dot notation for nested ones: `getCustomProperty`.
    #[must_use]
    pub fn get_custom_property(&self, name: &str) -> Option<&Value> {
        name.split('.')
            .try_fold(&self.custom_properties, |value, key| value.get(key))
    }

    /// Sets a custom property, with dot notation for nested ones: `setCustomProperty`. Save the
    /// media afterwards with [`save_custom_properties`](Self::save_custom_properties).
    pub fn set_custom_property(&mut self, name: &str, value: impl Into<Value>) -> &mut Self {
        let mut current = &mut self.custom_properties;
        let keys: Vec<&str> = name.split('.').collect();
        for (index, key) in keys.iter().enumerate() {
            if !current.is_object() {
                *current = Value::Object(Map::new());
            }
            let object = current.as_object_mut().expect("just made an object");
            if index == keys.len() - 1 {
                object.insert((*key).to_owned(), value.into());
                break;
            }
            current = object
                .entry((*key).to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
        }
        self
    }

    /// Removes a custom property: `forgetCustomProperty`.
    pub fn forget_custom_property(&mut self, name: &str) -> &mut Self {
        let (parents, last) = name
            .rsplit_once('.')
            .map_or(("", name), |(parents, last)| (parents, last));
        let parent = if parents.is_empty() {
            Some(&mut self.custom_properties)
        } else {
            parents
                .split('.')
                .try_fold(&mut self.custom_properties, |value, key| value.get_mut(key))
        };
        if let Some(Value::Object(object)) = parent {
            object.remove(last);
        }
        self
    }

    /// Writes the custom properties to the database.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    pub async fn save_custom_properties(&mut self) -> laravel::Result<()> {
        let custom_properties = self.custom_properties.clone();
        self.custom_properties = Value::Null;
        update!(self { custom_properties }).await?;
        Ok(())
    }

    /// The conversions that were generated, by name: `getGeneratedConversions`.
    #[must_use]
    pub fn get_generated_conversions(&self) -> Map<String, Value> {
        self.generated_conversions.as_object().cloned().unwrap_or_default()
    }

    /// Whether the conversion was generated: `hasGeneratedConversion`.
    #[must_use]
    pub fn has_generated_conversion(&self, conversion: &str) -> bool {
        self.generated_conversions
            .get(conversion)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// The names of the conversions the owner's model registers for this media:
    /// `getMediaConversionNames`.
    #[must_use]
    pub fn get_media_conversion_names(&self) -> Vec<String> {
        registry::conversions(self)
            .all()
            .iter()
            .filter(|conversion| conversion.should_be_performed_on(&self.collection_name))
            .map(|conversion| conversion.name().to_owned())
            .collect()
    }

    /// Deletes the media with its file and conversions, as deleting a `Media` model does in PHP
    /// (its observer removes the files).
    ///
    /// # Errors
    ///
    /// Fails when the files or the row can't be deleted.
    pub async fn delete_with_files(self) -> laravel::Result<()> {
        // `DefaultFileRemover`: the original's directory, and the conversions' and responsive
        // images' directories on the conversions disk.
        let base = generators::media_dir(&self);
        laravel::storage::disk(&self.disk)?.delete_directory(&base).await?;
        let conversions = laravel::storage::disk(self.conversion_disk())?;
        for directory in [
            base.clone(),
            generators::conversions_dir(&self),
            generators::responsive_dir(&self),
        ] {
            conversions.delete_directory(&directory).await?;
        }
        self.delete().await?;
        Ok(())
    }
}

/// The conversion, width and height of a responsive image's name, `{name}___{conversion}_{width}_{height}.{ext}`:
/// `ResponsiveImage::generatedFor`, `width` and `height`.
pub(crate) fn responsive_properties(file_name: &str) -> Option<(String, u32, u32)> {
    let after = &file_name[file_name.rfind("___")? + 3..];
    let properties = after.split('.').next()?;
    let mut parts: Vec<&str> = properties.split('_').collect();
    let height = parts.pop()?.parse().ok()?;
    let width = parts.pop()?.parse().ok()?;
    Some((parts.join("_"), width, height))
}

/// The root of a local disk, for absolute paths.
fn local_root(disk: &str) -> Option<PathBuf> {
    use laravel::config::filesystems::{DiskConfig, Filesystems};

    laravel::context::Context::current()?;
    let config = laravel::config();
    match config.get::<Filesystems>()?.disks.get(disk)? {
        DiskConfig::Local(local) => Some(local.root.clone()),
        _ => None,
    }
}
