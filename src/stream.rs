//! `MediaStream`: several media as one ZIP download.

use std::collections::HashMap;
use std::io::{Cursor, Write};

use laravel::http::{IntoResponse, Response, StatusCode};

use crate::media::Media;
use crate::support;

/// Several media downloaded as one ZIP file: `MediaStream`.
///
/// ```ignore
/// use laravel_medialibrary::MediaStream;
///
/// pub async fn download(post: Post) -> laravel::Result<Response> {
///     MediaStream::create("my-files.zip").add_media(post.get_media("downloads").await?).to_response().await
/// }
/// ```
#[derive(Debug, Clone)]
pub struct MediaStream {
    zip_name: String,
    media: Vec<Media>,
}

impl MediaStream {
    /// A ZIP download named `zip_name`: `MediaStream::create($zipName)`.
    #[must_use]
    pub fn create(zip_name: impl Into<String>) -> Self {
        Self {
            zip_name: zip_name.into(),
            media: Vec::new(),
        }
    }

    /// Adds media: `addMedia(...)`.
    #[must_use]
    pub fn add_media(mut self, media: impl IntoIterator<Item = Media>) -> Self {
        self.media.extend(media);
        self
    }

    /// The media: `getMediaItems()`.
    #[must_use]
    pub fn get_media_items(&self) -> &[Media] {
        &self.media
    }

    /// The names of the files in the ZIP, as PHP names them: a `zip_filename_prefix` custom
    /// property in front, and ` (1)`, ` (2)`... before the extension of repeated names.
    #[must_use]
    pub fn file_names(&self) -> Vec<String> {
        let mut counters: HashMap<String, usize> = HashMap::new();
        self.media
            .iter()
            .map(|media| {
                let prefix = media
                    .get_custom_property("zip_filename_prefix")
                    .and_then(|prefix| prefix.as_str())
                    .unwrap_or_default();
                let file_name = &media.file_name;
                let key = format!("{prefix}{file_name}");
                let count = *counters.get(&key).unwrap_or(&0);
                counters.insert(key, count + 1);
                if count == 0 {
                    return format!("{prefix}{file_name}");
                }
                format!(
                    "{prefix}{} ({count}).{}",
                    support::file_stem(file_name),
                    support::extension(file_name)
                )
            })
            .collect()
    }

    /// The ZIP's bytes.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read.
    pub async fn to_bytes(&self) -> laravel::Result<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (media, name) in self.media.iter().zip(self.file_names()) {
            let contents = media.contents().await?;
            writer
                .start_file(name, options)
                .map_err(|error| laravel::Error::msg(error.to_string()))?;
            writer.write_all(&contents)?;
        }
        let cursor = writer
            .finish()
            .map_err(|error| laravel::Error::msg(error.to_string()))?;
        Ok(cursor.into_inner())
    }

    /// The download response: `toResponse()`.
    ///
    /// # Errors
    ///
    /// Fails when a file can't be read.
    pub async fn to_response(&self) -> laravel::Result<Response> {
        let bytes = self.to_bytes().await?;
        let mut response = (StatusCode::OK, bytes).into_response();
        let headers = response.headers_mut();
        if let Ok(value) = format!("attachment; filename=\"{}\"", self.zip_name.replace('"', "'")).parse() {
            headers.insert("content-disposition", value);
        }
        if let Ok(value) = "application/octet-stream".parse() {
            headers.insert("content-type", value);
        }
        Ok(response)
    }
}
