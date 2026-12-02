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

    /// The queue connection of queued conversions: `queue_connection_name`, from
    /// `QUEUE_CONNECTION`. The application's default when `None`.
    #[env("QUEUE_CONNECTION")]
    pub queue_connection_name: Option<String>,

    /// The queue of queued conversions: `queue_name`, from `MEDIA_QUEUE`. The default queue when
    /// empty.
    #[env("MEDIA_QUEUE", default = "")]
    pub queue_name: String,

    /// Whether conversions are queued unless marked `non_queued`: `queue_conversions_by_default`,
    /// from `QUEUE_CONVERSIONS_BY_DEFAULT`. `true`.
    #[env("QUEUE_CONVERSIONS_BY_DEFAULT", default = true)]
    pub queue_conversions_by_default: bool,

    /// The image optimizers and their arguments: `image_optimizers`. Each runs when its binary
    /// is installed, as spatie/image-optimizer skips missing ones.
    #[section(default = default_optimizers())]
    pub image_optimizers: Vec<(String, Vec<String>)>,

    /// The `ffmpeg` binary, for video thumbnails: `ffmpeg_path`, from `FFMPEG_PATH`.
    #[env("FFMPEG_PATH", default = "/usr/bin/ffmpeg")]
    pub ffmpeg_path: String,

    /// The `ffprobe` binary: `ffprobe_path`, from `FFPROBE_PATH`.
    #[env("FFPROBE_PATH", default = "/usr/bin/ffprobe")]
    pub ffprobe_path: String,

    /// The Ghostscript binary, for PDF thumbnails (spatie/pdf-to-image's Ghostscript backend).
    #[env("GHOSTSCRIPT_PATH", default = "gs")]
    pub ghostscript_path: String,

    /// Whether responsive images get a blurred placeholder: `responsive_images.use_tiny_placeholders`.
    #[section(default = true)]
    pub use_tiny_placeholders: bool,

    /// Whether URLs get `?v={updated_at}`: `version_urls`.
    #[section(default = false)]
    pub version_urls: bool,

    /// The default lifetime of temporary URLs, in minutes: `temporary_url_default_lifetime`,
    /// from `MEDIA_TEMPORARY_URL_DEFAULT_LIFETIME`.
    #[env("MEDIA_TEMPORARY_URL_DEFAULT_LIFETIME", default = 5)]
    pub temporary_url_default_lifetime: u64,

    /// Custom path generators, URL generators and file namers.
    #[section(default = crate::generators::Generators::default())]
    pub generators: crate::generators::Generators,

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

/// PHP's `image_optimizers` defaults.
fn default_optimizers() -> Vec<(String, Vec<String>)> {
    let entry = |binary: &str, args: &[&str]| (binary.to_owned(), args.iter().map(|arg| (*arg).to_owned()).collect());
    vec![
        entry("jpegoptim", &["-m85", "--force", "--strip-all", "--all-progressive"]),
        entry("pngquant", &["--force"]),
        entry("optipng", &["-i0", "-o2", "-quiet"]),
        entry("svgo", &["--disable=cleanupIDs"]),
        entry("gifsicle", &["-b", "-O3"]),
        entry("cwebp", &["-m 6", "-pass 10", "-mt", "-q 90"]),
        entry(
            "avifenc",
            &[
                "-a cq-level=23",
                "-j all",
                "--min 0",
                "--max 63",
                "--minalpha 0",
                "--maxalpha 63",
                "-a end-usage=q",
                "-a tune=ssim",
            ],
        ),
    ]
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
