//! `FileAdder`: adds a file to a model's media collection.

use std::path::PathBuf;

use laravel::model::{create, update};
use serde_json::{Map, Value};

use crate::collection::{File, MediaCollection, MediaCollections};
use crate::config::{self, MediaLibraryConfig};
use crate::conversion::Conversions;
use crate::errors::FileCannotBeAdded;
use crate::events::{self, ConversionHasBeenCompleted, ConversionWillStart, MediaHasBeenAdded};
use crate::has_media::HasMedia;
use crate::media::Media;
use crate::registry;
use crate::support;

/// Where the file comes from.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    Path(PathBuf),
    Bytes(Vec<u8>, String),
}

/// Adds a file to a model: `FileAdder`, which `add_media` and its siblings return.
///
/// ```ignore
/// post.add_media("/tmp/photo.jpg")
///     .using_name("Holiday")
///     .with_custom_properties(json!({ "photographer": "Taylor" }))
///     .to_media_collection("images")
///     .await?;
/// ```
#[must_use = "a file is only added by `to_media_collection`"]
pub struct FileAdder {
    model_type: &'static str,
    model_id: i64,
    collections: MediaCollections,
    conversions: fn(&Media) -> Conversions,
    source: Source,
    preserve_original: bool,
    media_name: String,
    file_name: String,
    custom_properties: Map<String, Value>,
    order: Option<i64>,
    conversions_disk: Option<String>,
}

impl FileAdder {
    pub(crate) fn new<M: HasMedia>(model: &M, source: Source) -> Self {
        registry::register::<M>();
        let file_name = match &source {
            Source::Path(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Source::Bytes(_, name) => name.clone(),
        };
        Self {
            model_type: M::media_morph_type(),
            model_id: model.media_key(),
            collections: M::media_collections(),
            conversions: crate::has_media::conversions_for::<M>,
            media_name: support::file_stem(&file_name).to_owned(),
            file_name,
            source,
            preserve_original: false,
            custom_properties: Map::new(),
            order: None,
            conversions_disk: None,
        }
    }

    /// Keeps the original file instead of moving it: `preservingOriginal`.
    pub fn preserving_original(mut self) -> Self {
        self.preserve_original = true;
        self
    }

    /// The media's name, its file name without extension by default: `usingName`.
    pub fn using_name(mut self, name: impl Into<String>) -> Self {
        self.media_name = name.into();
        self
    }

    /// The stored file's name: `usingFileName`.
    pub fn using_file_name(mut self, file_name: &str) -> Self {
        file_name.clone_into(&mut self.file_name);
        self
    }

    /// The media's custom properties: `withCustomProperties`.
    pub fn with_custom_properties(mut self, properties: Value) -> Self {
        if let Value::Object(properties) = properties {
            self.custom_properties = properties;
        }
        self
    }

    /// The media's `order_column`: `setOrder`. The next number of the model's media by default.
    pub fn set_order(mut self, order: i64) -> Self {
        self.order = Some(order);
        self
    }

    /// Stores the conversions on another disk: `storingConversionsOnDisk`.
    pub fn storing_conversions_on_disk(mut self, disk: impl Into<String>) -> Self {
        self.conversions_disk = Some(disk.into());
        self
    }

    /// Adds the file to a collection, on its disk: `toMediaCollection($collectionName)`.
    ///
    /// # Errors
    ///
    /// Fails with a [`FileCannotBeAdded`] error, or when the file can't be stored.
    pub async fn to_media_collection(self, collection: &str) -> laravel::Result<Media> {
        self.to_media_collection_on_disk(collection, "").await
    }

    /// Adds the file to a collection on `disk`: `toMediaCollection($collectionName, $diskName)`.
    ///
    /// # Errors
    ///
    /// Fails with a [`FileCannotBeAdded`] error, or when the file can't be stored.
    pub async fn to_media_collection_on_disk(self, collection_name: &str, disk: &str) -> laravel::Result<Media> {
        let config = config::current();

        let sanitized = support::sanitize_file_name(&self.file_name, &config)?;
        let stem = support::file_stem(&sanitized);
        let extension = support::extension(&sanitized);
        let file_name = if extension.is_empty() {
            stem.to_owned()
        } else {
            format!("{stem}.{extension}")
        };

        let (bytes, shown_path) = match &self.source {
            Source::Path(path) => {
                if !path.is_file() {
                    return Err(FileCannotBeAdded::FileDoesNotExist(path.display().to_string()).into());
                }
                (std::fs::read(path)?, path.display().to_string())
            }
            Source::Bytes(bytes, name) => (bytes.clone(), name.clone()),
        };

        let size = bytes.len() as u64;
        if size > config.max_file_size {
            return Err(FileCannotBeAdded::FileIsTooBig {
                path: shown_path,
                size: support::human_readable_size(size),
                max: support::human_readable_size(config.max_file_size),
            }
            .into());
        }

        let collection = self.collections.get(collection_name).cloned();
        let disk = determine_disk(disk, collection.as_ref(), &config);
        laravel::storage::disk(&disk).map_err(|_| FileCannotBeAdded::DiskDoesNotExist(disk.clone()))?;
        let conversions_disk = self
            .conversions_disk
            .clone()
            .or_else(|| {
                collection
                    .as_ref()
                    .and_then(|collection| collection.conversions_disk_name.clone())
            })
            .or_else(|| config.conversions_disk_name.clone())
            .unwrap_or_else(|| disk.clone());
        laravel::storage::disk(&conversions_disk)
            .map_err(|_| FileCannotBeAdded::DiskDoesNotExist(conversions_disk.clone()))?;

        let mime_type = support::mime_type(&bytes, &file_name);
        if let Some(collection) = &collection {
            let file = File {
                name: file_name.clone(),
                size,
                mime_type: mime_type.clone(),
            };
            if !collection.accepts(&file) {
                return Err(FileCannotBeAdded::FileUnacceptableForCollection {
                    file: file.to_string(),
                    collection: collection.name.clone(),
                    model_type: self.model_type.to_owned(),
                    model_id: self.model_id,
                }
                .into());
            }
        }

        // `IsSorted::setHighestOrderNumber`: the model's highest order + 1.
        let order_column = match self.order {
            Some(order) => order,
            None => {
                let highest: Option<i64> = Media::query()
                    .filter(Media::model_type.eq(self.model_type))
                    .filter(Media::model_id.eq(self.model_id))
                    .max(Media::order_column)
                    .await?;
                highest.unwrap_or(0) + 1
            }
        };

        let empty = || Value::Array(Vec::new());
        let media = create!(Media {
            model_type: self.model_type,
            model_id: self.model_id,
            uuid: Some(uuid::Uuid::new_v4().to_string()),
            collection_name: collection_name,
            name: self.media_name.clone(),
            file_name: file_name.clone(),
            mime_type: Some(mime_type.clone()),
            disk: disk.clone(),
            conversions_disk: Some(conversions_disk),
            size: i64::try_from(size).unwrap_or(i64::MAX),
            manipulations: empty(),
            custom_properties: (Value::Object(self.custom_properties.clone())),
            generated_conversions: empty(),
            responsive_images: empty(),
            order_column: Some(order_column),
        })
        .await?;

        let path = format!("{}/{file_name}", support::base_path(media.id, &config));
        if let Err(error) = laravel::storage::disk(&disk)?.put(&path, bytes.clone()).await {
            media.delete().await?;
            return Err(error);
        }

        if !self.preserve_original
            && let Source::Path(original) = &self.source
            && original.exists()
        {
            std::fs::remove_file(original)?;
        }

        events::dispatch(MediaHasBeenAdded { media: media.clone() }).await?;

        let media = perform_conversions(media, &bytes, self.conversions).await?;

        if let Some(limit) = collection
            .as_ref()
            .and_then(|collection| collection.collection_size_limit)
        {
            keep_latest(&media, limit).await?;
        }

        Ok(media)
    }
}

/// `determineDiskName`: the given disk, the collection's, or `disk_name`.
fn determine_disk(disk: &str, collection: Option<&MediaCollection>, config: &MediaLibraryConfig) -> String {
    if !disk.is_empty() {
        return disk.to_owned();
    }
    collection
        .and_then(|collection| collection.disk_name.clone())
        .unwrap_or_else(|| config.disk_name.clone())
}

/// `FileManipulator::createDerivedFiles`: performs the conversions of an image, right away.
async fn perform_conversions(
    mut media: Media,
    original: &[u8],
    conversions: fn(&Media) -> Conversions,
) -> laravel::Result<Media> {
    let is_image = media
        .mime_type
        .as_deref()
        .is_some_and(|mime| mime.starts_with("image/") && mime != "image/svg+xml");
    if !is_image {
        return Ok(media);
    }

    let config = config::current();
    let applicable: Vec<_> = conversions(&media)
        .all()
        .iter()
        .filter(|conversion| conversion.should_be_performed_on(&media.collection_name))
        .cloned()
        .collect();
    if applicable.is_empty() {
        return Ok(media);
    }

    let conversions_disk = media.conversions_disk.clone().unwrap_or_else(|| media.disk.clone());
    let disk = laravel::storage::disk(&conversions_disk)?;
    let original_path = format!("{}/{}", support::base_path(media.id, &config), media.file_name);
    let mut generated = media.get_generated_conversions();

    for conversion in applicable {
        events::dispatch(ConversionWillStart {
            media: media.clone(),
            conversion: conversion.clone(),
            copied_original_file: original_path.clone(),
        })
        .await?;

        let converted = conversion.perform(original, &media.file_name)?;
        let path = format!(
            "{}/conversions/{}",
            support::base_path(media.id, &config),
            conversion.conversion_file(&media.file_name)
        );
        disk.put(&path, converted).await?;
        generated.insert(conversion.name().to_owned(), Value::Bool(true));

        events::dispatch(ConversionHasBeenCompleted {
            media: media.clone(),
            conversion,
        })
        .await?;
    }

    let generated_conversions = Value::Object(generated);
    update!(media { generated_conversions }).await?;
    Ok(media)
}

/// `processMediaItem`'s collection size limit: keeps the newest `limit` media, this one
/// included.
async fn keep_latest(media: &Media, limit: usize) -> laravel::Result<()> {
    let mut others = Media::query()
        .filter(Media::model_type.eq(media.model_type.clone()))
        .filter(Media::model_id.eq(media.model_id))
        .filter(Media::collection_name.eq(media.collection_name.clone()))
        .filter(Media::id.ne(media.id))
        .order_by(Media::id.desc())
        .get()
        .await?;

    if others.len() < limit {
        return Ok(());
    }
    for old in others.split_off(limit - 1) {
        old.delete_with_files().await?;
    }
    Ok(())
}
