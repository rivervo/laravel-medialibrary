//! The service provider: `MediaLibraryServiceProvider`.

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use std::sync::Arc;

use crate::generators::{FileNamer, Generators, PathGenerator, UrlGenerator};
use crate::has_media::HasMedia;
use crate::registry;

/// Registers the configuration, the `media` migration, and your models with media:
///
/// ```ignore
/// use laravel_medialibrary::MediaLibraryServiceProvider;
///
/// Application::configure()
///     .with_providers(|providers| {
///         providers.add(MediaLibraryServiceProvider::new().model::<Post>());
///     })
/// ```
///
/// Listing a model lets a `Media` row loaded on its own find the model's conversions, for
/// `get_url("thumb")`. Models register themselves too, the first time they add or read media.
#[derive(Clone)]
pub struct MediaLibraryServiceProvider {
    models: Vec<fn()>,
    registers_migrations: bool,
    generators: Generators,
}

impl Default for MediaLibraryServiceProvider {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            registers_migrations: true,
            generators: Generators::default(),
        }
    }
}

impl MediaLibraryServiceProvider {
    /// Creates the provider.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a model with media.
    #[must_use]
    pub fn model<M: HasMedia>(mut self) -> Self {
        self.models.push(registry::register::<M>);
        self
    }

    /// Uses a path generator of your own: `path_generator`.
    #[must_use]
    pub fn path_generator(mut self, generator: impl PathGenerator) -> Self {
        self.generators.path = Some(Arc::new(generator));
        self
    }

    /// Uses a path generator of your own for one model's media: `custom_path_generators`.
    #[must_use]
    pub fn custom_path_generator<M: HasMedia>(mut self, generator: impl PathGenerator) -> Self {
        self.generators
            .custom_paths
            .push((M::media_morph_type().to_owned(), Arc::new(generator)));
        self
    }

    /// Uses a URL generator of your own: `url_generator`.
    #[must_use]
    pub fn url_generator(mut self, generator: impl UrlGenerator) -> Self {
        self.generators.url = Some(Arc::new(generator));
        self
    }

    /// Uses a file namer of your own: `file_namer`.
    #[must_use]
    pub fn file_namer(mut self, namer: impl FileNamer) -> Self {
        self.generators.namer = Some(Arc::new(namer));
        self
    }

    /// Doesn't register the `media` migration, for an application that creates the table itself.
    #[must_use]
    pub fn ignore_migrations(mut self) -> Self {
        self.registers_migrations = false;
        self
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");

impl ServiceProvider for MediaLibraryServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        config.section_mut::<crate::config::MediaLibraryConfig>().generators = self.generators.clone();
    }

    fn register(&self, app: &mut Registrar) {
        for register in &self.models {
            register();
        }
        if self.registers_migrations {
            app.migrations().add(migrations());
        }
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
