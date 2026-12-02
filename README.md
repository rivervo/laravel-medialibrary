# Media Library for Laravel Rust

`laravel-medialibrary` is a port of [spatie/laravel-medialibrary](https://github.com/spatie/laravel-medialibrary) to [Laravel Rust](https://crates.io/crates/laravel-rust). It associates files with models: add a photo or a document to a post, organize files in collections, and generate image conversions such as thumbnails.

> [!NOTE]
> This is a community port maintained by [Rivervo](https://github.com/rivervo). It is not an official Spatie package. It follows spatie/laravel-medialibrary **11.23.15**: the same `media` table and columns, the same paths on the disk (`{id}/{file_name}`, `{id}/conversions/{name}-{conversion}.jpg`), settings, events and error messages, with Rust naming. A database and disk shared with a PHP application hold the same rows and files. All credit for the design goes to [Spatie](https://spatie.be) and the package's contributors.

- [Installation](#installation)
- [Preparing your model](#preparing-your-model)
- [Adding files](#adding-files)
- [Retrieving media](#retrieving-media)
- [Collections](#collections)
- [Conversions](#conversions)
- [Custom properties](#custom-properties)
- [Deleting media](#deleting-media)
- [Events](#events)
- [Configuration](#configuration)
- [Testing](#testing)
- [Differences from PHP](#differences-from-php)
- [Not yet ported (planned for 0.2)](#not-yet-ported-planned-for-02)
- [License](#license)

## Installation

Add the crate to your application:

```shell
cargo add laravel-medialibrary
```

Register the service provider in `src/app.rs` with your models that have media:

```rust
use laravel_medialibrary::MediaLibraryServiceProvider;

Application::configure()
    .with_providers(|providers| {
        providers.add(MediaLibraryServiceProvider::new().model::<Post>());
    })
```

Run the migration, which creates the `media` table:

```shell
laravel migrate
```

Files go to the `public` disk by default (`MEDIA_DISK`). Make sure it's configured and served, as for PHP's `php artisan storage:link`.

## Preparing your model

Implement `HasMedia` on a model with an integer key. It brings every method of PHP's `InteractsWithMedia`:

```rust
use laravel_medialibrary::HasMedia;

impl HasMedia for Post {}
```

## Adding files

```rust
post.add_media("/tmp/photo.jpg").to_media_collection("images").await?;
```

As in PHP, the file is **moved** into the media library; call `preserving_original()` to copy it instead. Other sources:

```rust
post.add_media_from_string("some text").to_media_collection("notes").await?;      // text.txt
post.add_media_from_bytes(bytes, "report.pdf").to_media_collection("reports").await?;
post.add_media_from_base64(&data, &["image/png"])?.to_media_collection("images").await?;
post.add_media_from_url("https://example.com/photo.jpg", &[]).await?.to_media_collection("images").await?;
```

Options before `to_media_collection`:

```rust
post.add_media("/tmp/photo.jpg")
    .preserving_original()
    .using_name("Holiday")                    // the media's name; the file name without extension by default
    .using_file_name("holiday.jpg")           // the stored file's name
    .with_custom_properties(json!({ "photographer": "Taylor" }))
    .set_order(3)
    .storing_conversions_on_disk("s3")
    .to_media_collection_on_disk("images", "s3") // a collection on another disk
    .await?;
```

File names are sanitized as in PHP (control characters removed; spaces, `#`, `/` and `\` become `-`), and dangerous extensions such as `.php` are refused. Files over `max_file_size` (10 MB) are refused.

## Retrieving media

```rust
let media: Vec<Media> = post.get_media("images").await?;
let first = post.get_first_media("images").await?;
let last = post.get_last_media("images").await?;
post.has_media("images").await?;

let url = post.get_first_media_url("images", "").await?;       // the original
let thumb = post.get_first_media_url("images", "thumb").await?; // a conversion
let path = post.get_first_media_path("images", "").await?;      // the absolute path on a local disk
```

A `Media` has the same columns as PHP's model, and the same methods: `get_url(conversion)`, `get_full_url`, `get_path`, `get_path_relative_to_root`, `extension()`, `human_readable_size()`, `contents()`, `has_generated_conversion` and `get_media_conversion_names`.

## Collections

Register collections to give them rules, as `registerMediaCollections`:

```rust
use laravel_medialibrary::{HasMedia, MediaCollections};

impl HasMedia for Post {
    fn register_media_collections(collections: &mut MediaCollections) {
        collections
            .add_media_collection("avatar")
            .single_file()
            .accepts_mime_types(["image/jpeg", "image/png"])
            .use_fallback_url("/images/default-avatar.jpg", "");

        collections.add_media_collection("downloads").use_disk("s3");
        collections.add_media_collection("gallery").only_keep_latest(10);
        collections
            .add_media_collection("documents")
            .accepts_file(|file| file.mime_type == "application/pdf");
    }
}
```

`single_file` and `only_keep_latest(n)` delete older files once a new one is added. A file the collection doesn't accept is refused with PHP's `FileUnacceptableForCollection` message. An empty collection's URL and path are its fallback, or `""`.

## Conversions

Register conversions, as `registerMediaConversions`. They run on images (JPEG, PNG, GIF, WebP) when they're added:

```rust
use laravel_medialibrary::{Conversions, Fit, HasMedia, Media};

impl HasMedia for Post {
    fn register_media_conversions(_media: Option<&Media>, conversions: &mut Conversions) {
        conversions.add_media_conversion("thumb").width(368).height(232).sharpen(10.0);

        conversions
            .add_media_conversion("square")
            .fit(Fit::Crop, 300, 300)
            .format("webp")
            .perform_on_collections(["images"]);
    }
}
```

| Method | Effect |
|---|---|
| `width(w)`, `height(h)` | resize, keeping the aspect ratio |
| `fit(Fit::Contain / Max / Fill / Stretch / Crop, w, h)` | spatie/image's fits |
| `crop(w, h)` | crop around the center |
| `sharpen(amount)`, `blur(amount)`, `greyscale()` | filters |
| `format("jpg" / "png" / "gif" / "webp")`, `quality(q)` | the output; `jpg` by default, as in PHP |
| `keep_original_image_format()` | keep PNG, GIF and WebP originals in their format |
| `perform_on_collections([...])` | only for these collections |

Conversions are stored next to the original, as `{id}/conversions/{file name}-{conversion}.{extension}`, on the conversions disk, and recorded in `generated_conversions`.

## Custom properties

```rust
media.get_custom_property("photographer");
media.has_custom_property("filters.color");    // dot notation for nested properties
media.set_custom_property("filters.color", "red").forget_custom_property("draft");
media.save_custom_properties().await?;
```

## Deleting media

```rust
post.delete_media(media_id).await?;          // one of the post's media, with its files
post.clear_media_collection("images").await?; // every media of the collection
post.clear_media_collection_except("images", &[keep_id]).await?;
media.delete_with_files().await?;
post.delete_all_media().await?;              // before deleting the post
```

Deleting media removes its directory, conversions included, as PHP's media observer does.

## Events

The package dispatches PHP's events:

- `MediaHasBeenAdded`, after a file is stored;
- `ConversionWillStart` and `ConversionHasBeenCompleted`, around each conversion;
- `CollectionHasBeenCleared<M>`, after `clear_media_collection`.

```rust
use laravel_medialibrary::events::MediaHasBeenAdded;

#[listener]
pub async fn scan_upload(event: Event<MediaHasBeenAdded>) -> laravel::Result<()> {
    tracing::info!("{} added to {}", event.media.file_name, event.media.collection_name);
    Ok(())
}
```

## Configuration

The settings are those of `config/media-library.php` that 0.1 uses:

| Setting | Default | Environment variable |
|---|---|---|
| `disk_name` | `public` | `MEDIA_DISK` |
| `conversions_disk_name` | the file's disk | `MEDIA_CONVERSIONS_DISK` |
| `max_file_size` | 10 MB | |
| `disallowed_extensions` | PHP's list (`php`, `phtml`, `phar`, `cgi`, `asp`, `jsp`...) | |
| `allowed_extensions` | any | |
| `prefix` | none | `MEDIA_PREFIX` |

Change them in your application's `with_config` callback:

```rust
use laravel_medialibrary::MediaLibraryConfig;

Application::configure()
    .with_config(|config, _| {
        config.section_mut::<MediaLibraryConfig>().max_file_size = 50 * 1024 * 1024;
    })
```

## Testing

Fake the disk with the framework's `storage::fake("public")` and assert on its files:

```rust
let disk = laravel::storage::fake("public")?;

let media = post.add_media_from_string("hello").to_media_collection("notes").await?;

disk.assert_exists(&format!("{}/text.txt", media.id)).await;
```

This package's own tests run against SQLite and a fake disk:

```shell
cargo test --all-features
```

## Differences from PHP

- **Conversions run right away**, when the file is added. PHP queues them by default (`queue_conversions_by_default`); `queued()` and `non_queued()` are kept on `Conversion` but have no effect in 0.1.
- **Images are converted with the `image` crate**, not GD or Imagick, so results can differ slightly in quality and size.
- **Collections and conversions are registered by associated functions**, `register_media_collections` and `register_media_conversions`, as PHP's methods without `$this`.
- **Deleting a model doesn't delete its media by itself**; call `delete_all_media()` first, since Laravel Rust has no `deleting` model hook for a package to attach to.
- **MIME types come from the file's contents** (the `infer` crate), then its extension, rather than PHP's `finfo`.

## Not yet ported (planned for 0.2)

- **Queued conversions**, through the framework's queue, and `regenerate` commands (`media-library:regenerate`, `clean`, `clear`).
- **Responsive images**, **image optimizers** (external binaries), and **video and PDF thumbnails**.
- **Downloads and ZIP streaming** (`MediaStream`), **temporary URLs**, and **temporary uploads**.
- **Adding from requests** (`addMediaFromRequest`), from another disk (`addMediaFromDisk`), and copying or moving media between models.
- **Custom path generators, URL generators and file namers**, and `version_urls`.

## License

Media Library for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). spatie/laravel-medialibrary is © Spatie.
