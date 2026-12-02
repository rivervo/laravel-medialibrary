//! The package's settings: `config/media-library.php`.

use laravel::config::Section;

/// The settings of `config/media-library.php` that 0.1 uses, with its defaults and environment
/// variables:
///
/// ```ignore
/// use laravel_medialibrary::MediaLibraryConfig;
///
/// Application::configure()
///     .with_config(|config, _| {
///         config.section_mut::<MediaLibraryConfig>().max_file_size = 50 * 1024 * 1024;
///     })
/// ```
#[derive(Debug, Clone, Section)]
pub struct MediaLibraryConfig {
    /// The disk files are stored on: `disk_name`, from `MEDIA_DISK`. `public` by default.
    #[env("MEDIA_DISK", default = "public")]
    pub disk_name: String,

    /// The disk conversions are stored on: `conversions_disk_name`, from
    /// `MEDIA_CONVERSIONS_DISK`. `None` uses the file's disk.
    #[env("MEDIA_CONVERSIONS_DISK")]
    pub conversions_disk_name: Option<String>,

    /// The maximum file size in bytes: `max_file_size`. 10 MB by default.
    #[section(default = 1024 * 1024 * 10)]
    pub max_file_size: u64,

    /// Extensions that may never be added, in lowercase: `disallowed_extensions`. PHP's
    /// `FileAdder::$defaultDisallowedExtensions` by default.
    #[section(default = default_disallowed_extensions())]
    pub disallowed_extensions: Vec<String>,

    /// When set, only these extensions may be added: `allowed_extensions`.
    pub allowed_extensions: Option<Vec<String>>,

    /// A prefix for every file's directory, such as `media`: `prefix`, from `MEDIA_PREFIX`.
    #[env("MEDIA_PREFIX", default = "")]
    pub prefix: String,
}

/// `FileAdder::$defaultDisallowedExtensions`.
fn default_disallowed_extensions() -> Vec<String> {
    [
        "php", "php3", "php4", "php5", "php6", "php7", "php8", "phtml", "phtm", "pht", "phps", "phar", "shtml", "shtm",
        "stm", "htaccess", "htpasswd", "cgi", "pl", "asp", "aspx", "jsp", "jspx",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The section of the running application, or the defaults outside one.
pub(crate) fn current() -> MediaLibraryConfig {
    if laravel::context::Context::current().is_none() {
        return MediaLibraryConfig::default();
    }

    laravel::config()
        .get::<MediaLibraryConfig>()
        .cloned()
        .unwrap_or_default()
}
