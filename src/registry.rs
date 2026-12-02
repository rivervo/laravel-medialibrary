//! What each model registers, by morph type, so a `Media` row finds its owner's conversions.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use crate::conversion::Conversions;
use crate::has_media::HasMedia;
use crate::media::Media;

type ConversionsFn = fn(&Media) -> Conversions;
type ExistsFn = fn(i64) -> std::pin::Pin<Box<dyn std::future::Future<Output = laravel::Result<bool>> + Send>>;

static REGISTRY: Mutex<Option<HashMap<&'static str, ConversionsFn>>> = Mutex::new(None);
static OWNERS: Mutex<Option<HashMap<&'static str, ExistsFn>>> = Mutex::new(None);

/// Registers `M`'s conversions under its morph type.
pub(crate) fn register<M: HasMedia>() {
    let mut registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    registry
        .get_or_insert_with(HashMap::new)
        .insert(M::media_morph_type(), crate::has_media::conversions_for::<M>);
    OWNERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(M::media_morph_type(), |id| {
            Box::pin(async move { laravel::model::__query::<M>().filter(M::META.key.eq(id)).exists().await })
        });
}

/// Whether the media's owner still exists, for `media-library:clean --delete-orphaned`. A model
/// type that isn't registered counts as existing, so its media are kept.
pub(crate) async fn owner_exists(media: &Media) -> laravel::Result<bool> {
    let exists = OWNERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|owners| owners.get(media.model_type.as_str()).copied());
    match exists {
        Some(exists) => exists(media.model_id).await,
        None => Ok(true),
    }
}

/// The conversions the owner of `media` registers for it.
pub(crate) fn conversions(media: &Media) -> Conversions {
    let registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    registry
        .as_ref()
        .and_then(|registry| registry.get(media.model_type.as_str()))
        .map(|conversions| conversions(media))
        .unwrap_or_default()
}
