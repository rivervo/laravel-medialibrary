//! What each model registers, by morph type, so a `Media` row finds its owner's conversions.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use crate::conversion::Conversions;
use crate::has_media::HasMedia;
use crate::media::Media;

type ConversionsFn = fn(&Media) -> Conversions;

static REGISTRY: Mutex<Option<HashMap<&'static str, ConversionsFn>>> = Mutex::new(None);

/// Registers `M`'s conversions under its morph type.
pub(crate) fn register<M: HasMedia>() {
    let mut registry = REGISTRY.lock().unwrap_or_else(PoisonError::into_inner);
    registry
        .get_or_insert_with(HashMap::new)
        .insert(M::media_morph_type(), crate::has_media::conversions_for::<M>);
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
