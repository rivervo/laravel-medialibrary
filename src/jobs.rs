//! The queued jobs: `PerformConversionsJob` and `GenerateResponsiveImagesJob`.

use laravel::queue::{Queueable, job};
use serde::{Deserialize, Serialize};

use crate::config;
use crate::conversion::Conversion;
use crate::manipulator;
use crate::media::Media;

/// Performs conversions of a media on a queue worker: `PerformConversionsJob`. Like PHP's, which
/// deletes itself when the media is gone, it does nothing for a deleted media.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct PerformConversions {
    pub(crate) media_id: i64,
    pub(crate) conversions: Vec<Conversion>,
    pub(crate) only_missing: bool,
}

impl PerformConversions {
    /// The media's key.
    #[must_use]
    pub fn media_id(&self) -> i64 {
        self.media_id
    }

    /// The names of the conversions it performs.
    #[must_use]
    pub fn conversion_names(&self) -> Vec<String> {
        self.conversions
            .iter()
            .map(|conversion| conversion.name().to_owned())
            .collect()
    }
}

#[job]
impl PerformConversions {
    async fn handle(self) -> laravel::Result<()> {
        if let Some(media) = Media::find(self.media_id).await? {
            manipulator::perform_conversions(&self.conversions, media, self.only_missing).await?;
        }
        Ok(())
    }
}

/// Generates the original's responsive images on a queue worker: `GenerateResponsiveImagesJob`.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct GenerateResponsiveImages {
    pub(crate) media_id: i64,
}

#[job]
impl GenerateResponsiveImages {
    async fn handle(self) -> laravel::Result<()> {
        if let Some(media) = Media::find(self.media_id).await? {
            manipulator::generate_original_responsive_images(media).await?;
        }
        Ok(())
    }
}

/// Dispatches conversions on `queue_connection_name` and `queue_name`.
pub(crate) async fn dispatch_conversions(
    media: &Media,
    conversions: Vec<Conversion>,
    only_missing: bool,
) -> laravel::Result<()> {
    let config = config::current();
    let mut pending = PerformConversions {
        media_id: media.id,
        conversions,
        only_missing,
    }
    .dispatch();
    if let Some(connection) = &config.queue_connection_name {
        pending = pending.on_connection(connection.as_str());
    }
    if !config.queue_name.is_empty() {
        pending = pending.on_queue(config.queue_name.as_str());
    }
    pending.await?;
    Ok(())
}

/// Dispatches the generation of the original's responsive images.
pub(crate) async fn dispatch_responsive_images(media: &Media) -> laravel::Result<()> {
    let config = config::current();
    let mut pending = GenerateResponsiveImages { media_id: media.id }.dispatch();
    if let Some(connection) = &config.queue_connection_name {
        pending = pending.on_connection(connection.as_str());
    }
    if !config.queue_name.is_empty() {
        pending = pending.on_queue(config.queue_name.as_str());
    }
    pending.await?;
    Ok(())
}
