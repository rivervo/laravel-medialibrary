//! The service provider: `MediaLibraryServiceProvider`.

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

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
}

impl Default for MediaLibraryServiceProvider {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            registers_migrations: true,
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

    /// Doesn't register the `media` migration, for an application that creates the table itself.
    #[must_use]
    pub fn ignore_migrations(mut self) -> Self {
        self.registers_migrations = false;
        self
    }
}

impl ServiceProvider for MediaLibraryServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        for register in &self.models {
            register();
        }
        if self.registers_migrations {
            app.migrations().add(laravel::db::migrations!("database/migrations"));
        }
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
