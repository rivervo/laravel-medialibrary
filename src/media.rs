//! The `media` table's model: `Spatie\MediaLibrary\MediaCollections\Models\Media`.

use std::path::PathBuf;

use laravel::model::{model, update};
use laravel::time::Timestamp;
use serde_json::{Map, Value};

use crate::config;
use crate::conversion::Conversion;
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
    /// The directory of the file on its disk: `DefaultPathGenerator::getPath`, without the
    /// trailing slash.
    fn base_path(&self) -> String {
        support::base_path(self.id, &config::current())
    }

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
    fn conversion_disk(&self) -> &str {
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
            return Ok(format!("{}/{}", self.base_path(), self.file_name));
        }
        let file = self.conversion(conversion)?.conversion_file(&self.file_name);
        Ok(format!("{}/conversions/{file}", self.base_path()))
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
        laravel::storage::disk(&disk)?.url(&relative).await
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
        let base = self.base_path();
        let disk = laravel::storage::disk(&self.disk)?;
        disk.delete_directory(&base).await?;
        if self.conversion_disk() != self.disk {
            laravel::storage::disk(self.conversion_disk())?
                .delete_directory(&base)
                .await?;
        }
        self.delete().await?;
        Ok(())
    }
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
