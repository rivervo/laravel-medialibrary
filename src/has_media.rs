//! `HasMedia`: the PHP package's `HasMedia` interface and `InteractsWithMedia` trait.

use std::future::Future;
use std::path::Path;

use base64::Engine;
use laravel::model::Model;

use crate::collection::MediaCollections;
use crate::conversion::Conversions;
use crate::errors::FileCannotBeAdded;
use crate::events::{self, CollectionHasBeenCleared};
use crate::file_adder::{FileAdder, Source};
use crate::media::Media;
use crate::registry;

/// A model that has media: `HasMedia` with `InteractsWithMedia`.
///
/// Implement it on a model with an integer key; register collections and conversions by
/// overriding the two `register_*` functions:
///
/// ```ignore
/// use laravel_medialibrary::{Conversions, HasMedia, Media, MediaCollections};
///
/// impl HasMedia for Post {
///     fn register_media_collections(collections: &mut MediaCollections) {
///         collections.add_media_collection("cover").single_file();
///     }
///
///     fn register_media_conversions(_media: Option<&Media>, conversions: &mut Conversions) {
///         conversions.add_media_conversion("thumb").width(368).height(232);
///     }
/// }
///
/// post.add_media("/tmp/photo.jpg").to_media_collection("cover").await?;
/// let url = post.get_first_media_url("cover", "thumb").await?;
/// ```
pub trait HasMedia: Model<Key = i64> {
    /// Registers the model's collections: `registerMediaCollections`.
    fn register_media_collections(_collections: &mut MediaCollections) {}

    /// Registers the model's conversions: `registerMediaConversions(?Media $media)`.
    fn register_media_conversions(_media: Option<&Media>, _conversions: &mut Conversions) {}

    /// The type stored in `media.model_type`: the model's morph type, as `getMorphClass()`.
    fn media_morph_type() -> &'static str {
        Self::META.morph
    }

    /// The model's key, stored in `media.model_id`.
    fn media_key(&self) -> i64 {
        *Self::META.key.get(self)
    }

    /// The model's collections.
    fn media_collections() -> MediaCollections {
        let mut collections = MediaCollections::default();
        Self::register_media_collections(&mut collections);
        collections
    }

    /// Adds a file from a path: `addMedia($path)`. The file is moved, unless
    /// [`preserving_original`](FileAdder::preserving_original).
    fn add_media(&self, path: impl AsRef<Path>) -> FileAdder {
        FileAdder::new::<Self>(self, Source::Path(path.as_ref().to_path_buf()))
    }

    /// Adds a file with `text` as its contents, named `text.txt`: `addMediaFromString`.
    fn add_media_from_string(&self, text: impl Into<Vec<u8>>) -> FileAdder {
        FileAdder::new::<Self>(self, Source::Bytes(text.into(), "text.txt".to_owned())).using_file_name("text.txt")
    }

    /// Adds a file from bytes, named `file_name`: `addMediaFromStream`.
    fn add_media_from_bytes(&self, bytes: impl Into<Vec<u8>>, file_name: &str) -> FileAdder {
        FileAdder::new::<Self>(self, Source::Bytes(bytes.into(), file_name.to_owned())).using_file_name(file_name)
    }

    /// Adds an uploaded file: `addMediaFromRequest('avatar')`, with the upload from your
    /// validated input. Its name is the name the browser sent.
    fn add_media_from_upload(&self, upload: &laravel::http::UploadedFile) -> FileAdder {
        FileAdder::new::<Self>(self, Source::Path(upload.path().to_path_buf()))
            .using_name(crate::support::file_stem(upload.client_name()).to_owned())
            .using_file_name(upload.client_name())
            .preserving_original()
    }

    /// Adds a file from a disk: `addMediaFromDisk($key, $disk)`.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be read: `File \`{key}\` does not exist`.
    fn add_media_from_disk(
        &self,
        key: &str,
        disk: Option<&str>,
    ) -> impl Future<Output = laravel::Result<FileAdder>> + Send
    where
        Self: Sync,
    {
        let key = key.to_owned();
        let disk = disk.map(str::to_owned);
        async move {
            let storage = match &disk {
                Some(disk) => laravel::storage::disk(disk)?,
                None => laravel::storage::disk(&crate::config::current().disk_name)?,
            };
            let bytes = storage
                .get(&key)
                .await
                .map_err(|_| FileCannotBeAdded::FileDoesNotExist(key.clone()))?;
            let file_name = key.rsplit('/').next().unwrap_or(&key).to_owned();
            Ok(
                FileAdder::new::<Self>(self, Source::Bytes(bytes.to_vec(), file_name.clone()))
                    .using_file_name(&file_name),
            )
        }
    }

    /// Adds a file from base64 data, or a `data:` URI: `addMediaFromBase64`. With
    /// `allowed_mime_types`, other types are refused.
    ///
    /// # Errors
    ///
    /// Fails with [`FileCannotBeAdded::InvalidBase64Data`] for invalid data.
    fn add_media_from_base64(&self, data: &str, allowed_mime_types: &[&str]) -> Result<FileAdder, laravel::Error> {
        let mut data = data;
        if data.contains(";base64") {
            data = data.split_once(',').map_or(data, |(_, rest)| rest);
        }
        let engine = base64::engine::general_purpose::STANDARD;
        let bytes = engine.decode(data).map_err(|_| FileCannotBeAdded::InvalidBase64Data)?;
        if engine.encode(&bytes) != data {
            return Err(FileCannotBeAdded::InvalidBase64Data.into());
        }
        guard_mime_type(&bytes, "", allowed_mime_types)?;

        let name = format!("media-library{}", &uuid::Uuid::new_v4().simple().to_string()[..6]);
        Ok(FileAdder::new::<Self>(self, Source::Bytes(bytes, name)))
    }

    /// Downloads a file and adds it: `addMediaFromUrl`. The name is the URL's last segment, with
    /// an extension from the MIME type when it has none.
    ///
    /// # Errors
    ///
    /// Fails when the URL isn't `http://` or `https://`, can't be reached, or has a type that
    /// isn't allowed.
    fn add_media_from_url(
        &self,
        url: &str,
        allowed_mime_types: &[&str],
    ) -> impl Future<Output = laravel::Result<FileAdder>> + Send
    where
        Self: Sync,
    {
        let url = url.to_owned();
        let allowed: Vec<String> = allowed_mime_types.iter().map(|mime| (*mime).to_owned()).collect();
        async move {
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(FileCannotBeAdded::InvalidUrl(url).into());
            }
            let response = laravel::http::client::get(&url)
                .stream()
                .await
                .map_err(|_| FileCannotBeAdded::UnreachableUrl(url.clone()))?;
            if !response.successful() {
                return Err(FileCannotBeAdded::UnreachableUrl(url).into());
            }
            // The download stops once it's bigger than `max_file_size`, which `to_media_collection`
            // would refuse anyway, so a huge or endless response can't fill the memory.
            let max = crate::config::current().max_file_size;
            let mut bytes = Vec::new();
            let mut chunks = response.chunks();
            while let Some(chunk) = futures_util::StreamExt::next(&mut chunks).await {
                let chunk = chunk.map_err(|_| FileCannotBeAdded::UnreachableUrl(url.clone()))?;
                bytes.extend_from_slice(&chunk);
                if bytes.len() as u64 > max {
                    return Err(FileCannotBeAdded::FileIsTooBig {
                        path: url,
                        size: format!("more than {}", crate::support::human_readable_size(max)),
                        max: crate::support::human_readable_size(max),
                    }
                    .into());
                }
            }
            let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
            guard_mime_type(&bytes, "", &allowed)?;

            let path = url.split(['?', '#']).next().unwrap_or_default();
            let path = path.splitn(4, '/').nth(3).unwrap_or_default();
            let mut file_name = percent_decode(path.rsplit('/').next().unwrap_or_default());
            if file_name.is_empty() {
                file_name = "file".to_owned();
            }
            if !file_name.contains('.') {
                let mime = crate::support::mime_type(&bytes, "");
                let extension = mime.split('/').nth(1).unwrap_or("bin").to_owned();
                file_name = format!("{file_name}.{extension}");
            }
            let name = crate::support::file_stem(&file_name).to_owned();

            Ok(FileAdder::new::<Self>(self, Source::Bytes(bytes, file_name.clone()))
                .using_name(name)
                .using_file_name(&file_name))
        }
    }

    /// The media of a collection, in order: `getMedia($collectionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    fn get_media(&self, collection: &str) -> impl Future<Output = laravel::Result<Vec<Media>>> + Send {
        registry::register::<Self>();
        let query = Media::query()
            .filter(Media::model_type.eq(Self::media_morph_type()))
            .filter(Media::model_id.eq(self.media_key()))
            .filter(Media::collection_name.eq(collection.to_owned()))
            .order_by(Media::order_column.asc())
            .order_by(Media::id.asc());
        async move { query.get().await }
    }

    /// Whether the collection has media: `hasMedia($collectionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    fn has_media(&self, collection: &str) -> impl Future<Output = laravel::Result<bool>> + Send {
        let media = self.get_media(collection);
        async move { Ok(!media.await?.is_empty()) }
    }

    /// The first media of a collection: `getFirstMedia`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    fn get_first_media(&self, collection: &str) -> impl Future<Output = laravel::Result<Option<Media>>> + Send {
        let media = self.get_media(collection);
        async move { Ok(media.await?.into_iter().next()) }
    }

    /// The last media of a collection: `getLastMedia`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    fn get_last_media(&self, collection: &str) -> impl Future<Output = laravel::Result<Option<Media>>> + Send {
        let media = self.get_media(collection);
        async move { Ok(media.await?.into_iter().last()) }
    }

    /// The URL of the first media, or of its conversion, or the collection's fallback URL, or
    /// `""`: `getFirstMediaUrl($collectionName, $conversionName)`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails or the disk has no public URL.
    fn get_first_media_url(
        &self,
        collection: &str,
        conversion: &str,
    ) -> impl Future<Output = laravel::Result<String>> + Send {
        let media = self.get_first_media(collection);
        let fallback = Self::get_fallback_media_url(collection, conversion);
        let conversion = conversion.to_owned();
        async move {
            match media.await? {
                Some(media) => media.get_url(&conversion).await,
                None => Ok(fallback),
            }
        }
    }

    /// The path of the first media, or of its conversion, or the fallback path, or `""`:
    /// `getFirstMediaPath`.
    ///
    /// # Errors
    ///
    /// Fails when the query fails.
    fn get_first_media_path(
        &self,
        collection: &str,
        conversion: &str,
    ) -> impl Future<Output = laravel::Result<String>> + Send {
        let media = self.get_first_media(collection);
        let fallback = Self::get_fallback_media_path(collection, conversion);
        let conversion = conversion.to_owned();
        async move {
            match media.await? {
                Some(media) => media.get_path(&conversion),
                None => Ok(fallback),
            }
        }
    }

    /// The collection's fallback URL: `getFallbackMediaUrl`.
    fn get_fallback_media_url(collection: &str, conversion: &str) -> String {
        Self::media_collections()
            .get(collection)
            .and_then(|collection| collection.fallback_url(conversion))
            .unwrap_or_default()
            .to_owned()
    }

    /// The collection's fallback path: `getFallbackMediaPath`.
    fn get_fallback_media_path(collection: &str, conversion: &str) -> String {
        Self::media_collections()
            .get(collection)
            .and_then(|collection| collection.fallback_path(conversion))
            .unwrap_or_default()
            .to_owned()
    }

    /// Deletes every media of a collection, with its files, and dispatches
    /// [`CollectionHasBeenCleared`]: `clearMediaCollection`.
    ///
    /// # Errors
    ///
    /// Fails when the files or rows can't be deleted, or a listener fails.
    fn clear_media_collection(&self, collection: &str) -> impl Future<Output = laravel::Result<()>> + Send
    where
        Self: Clone,
    {
        self.clear_media_collection_except(collection, &[])
    }

    /// Deletes every media of a collection except `keep`: `clearMediaCollectionExcept`.
    ///
    /// # Errors
    ///
    /// Fails when the files or rows can't be deleted, or a listener fails.
    fn clear_media_collection_except(
        &self,
        collection: &str,
        keep: &[i64],
    ) -> impl Future<Output = laravel::Result<()>> + Send
    where
        Self: Clone,
    {
        let media = self.get_media(collection);
        let model = self.clone();
        let collection = collection.to_owned();
        let keep = keep.to_vec();
        async move {
            for item in media.await? {
                if !keep.contains(&item.id) {
                    item.delete_with_files().await?;
                }
            }
            if keep.is_empty() {
                events::dispatch(CollectionHasBeenCleared {
                    model,
                    collection_name: collection,
                })
                .await?;
            }
            Ok(())
        }
    }

    /// Deletes one of the model's media, with its files: `deleteMedia($mediaId)`.
    ///
    /// # Errors
    ///
    /// Fails when the media isn't the model's (`MediaCannotBeDeleted`), or can't be deleted.
    fn delete_media(&self, media_id: i64) -> impl Future<Output = laravel::Result<()>> + Send {
        let query = Media::query()
            .filter(Media::id.eq(media_id))
            .filter(Media::model_type.eq(Self::media_morph_type()))
            .filter(Media::model_id.eq(self.media_key()));
        let key = self.media_key();
        async move {
            let Some(media) = query.first().await? else {
                return Err(laravel::Error::msg(format!(
                    "Media with id `{media_id}` cannot be deleted because it does not exist or does not belong to model {} with id {key}",
                    Self::media_morph_type()
                )));
            };
            media.delete_with_files().await
        }
    }

    /// Deletes all of the model's media with their files, as deleting a PHP model with media
    /// does. Call it before deleting the model.
    ///
    /// # Errors
    ///
    /// Fails when the files or rows can't be deleted.
    fn delete_all_media(&self) -> impl Future<Output = laravel::Result<()>> + Send {
        let query = Media::query()
            .filter(Media::model_type.eq(Self::media_morph_type()))
            .filter(Media::model_id.eq(self.media_key()));
        async move {
            for media in query.get().await? {
                media.delete_with_files().await?;
            }
            Ok(())
        }
    }
}

/// The conversions `M` registers for `media`, for the registry.
pub(crate) fn conversions_for<M: HasMedia>(media: &Media) -> Conversions {
    let mut conversions = Conversions::default();
    M::register_media_conversions(Some(media), &mut conversions);
    conversions
}

/// `guardAgainstInvalidMimeType`.
fn guard_mime_type(bytes: &[u8], file_name: &str, allowed: &[&str]) -> laravel::Result<()> {
    if allowed.is_empty() {
        return Ok(());
    }
    let mime = crate::support::mime_type(bytes, file_name);
    if allowed.contains(&mime.as_str()) {
        return Ok(());
    }
    Err(laravel::Error::msg(format!(
        "File has a mime type of {mime}, while only {} are allowed",
        allowed.join(", ")
    )))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""), 16)
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(if bytes[index] == b'+' { b' ' } else { bytes[index] });
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
