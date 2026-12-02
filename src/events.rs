//! The package's events: `MediaHasBeenAddedEvent`, `CollectionHasBeenClearedEvent`,
//! `ConversionWillStartEvent` and `ConversionHasBeenCompletedEvent`.

use laravel::event::Event;

use crate::conversion::Conversion;
use crate::media::Media;

/// A file was added to a model: `MediaHasBeenAddedEvent`.
#[derive(Debug, Clone, Event)]
pub struct MediaHasBeenAdded {
    /// The new media.
    pub media: Media,
}

/// A collection was cleared: `CollectionHasBeenClearedEvent`. A listener names the model's type:
/// `Event<CollectionHasBeenCleared<Post>>`.
#[derive(Debug, Clone, Event)]
pub struct CollectionHasBeenCleared<M> {
    /// The model.
    pub model: M,
    /// The collection.
    pub collection_name: String,
}

/// The original's responsive images were generated: `ResponsiveImagesGeneratedEvent`.
#[derive(Debug, Clone, Event)]
pub struct ResponsiveImagesGenerated {
    /// The media.
    pub media: Media,
}

/// A conversion is about to run: `ConversionWillStartEvent`.
#[derive(Debug, Clone, Event)]
pub struct ConversionWillStart {
    /// The media being converted.
    pub media: Media,
    /// The conversion.
    pub conversion: Conversion,
    /// The path of the original file on its disk.
    pub copied_original_file: String,
}

/// A conversion finished: `ConversionHasBeenCompletedEvent`.
#[derive(Debug, Clone, Event)]
pub struct ConversionHasBeenCompleted {
    /// The converted media.
    pub media: Media,
    /// The conversion.
    pub conversion: Conversion,
}

/// Dispatches inside an application; outside one there are no listeners.
pub(crate) async fn dispatch<E: Send + Sync + 'static>(event: E) -> laravel::Result<()> {
    if laravel::context::Context::current().is_none() {
        return Ok(());
    }
    laravel::event::dispatch(event).await
}
