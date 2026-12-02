//! Associate files with models in Laravel Rust: a port of
//! [spatie/laravel-medialibrary](https://github.com/spatie/laravel-medialibrary), with the same
//! `media` table, collections, conversions, paths and events.
//!
//! See the [README](https://github.com/rivervo/laravel-medialibrary) for the guide.

mod collection;
mod config;
mod conversion;
mod errors;
pub mod events;
mod file_adder;
mod has_media;
mod media;
mod provider;
mod registry;
mod support;

pub use crate::collection::{File, MediaCollection, MediaCollections};
pub use crate::config::MediaLibraryConfig;
pub use crate::conversion::{Conversion, Conversions, Fit, Manipulation};
pub use crate::errors::FileCannotBeAdded;
pub use crate::file_adder::FileAdder;
pub use crate::has_media::HasMedia;
pub use crate::media::Media;
pub use crate::provider::MediaLibraryServiceProvider;
pub use crate::support::human_readable_size;
