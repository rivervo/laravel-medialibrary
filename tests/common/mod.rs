#![allow(dead_code)]

use std::io::Cursor;

use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel_medialibrary::{Conversions, Fit, HasMedia, Media, MediaCollections, MediaLibraryServiceProvider};

#[model]
pub struct Post {
    pub id: i64,
    pub title: String,
}

impl HasMedia for Post {
    fn register_media_collections(collections: &mut MediaCollections) {
        collections
            .add_media_collection("avatar")
            .single_file()
            .use_fallback_url("/default.jpg", "");
        collections.add_media_collection("gallery").only_keep_latest(2);
        collections
            .add_media_collection("images")
            .accepts_mime_types(["image/png", "image/jpeg"]);
        collections
            .add_media_collection("documents")
            .accepts_file(|file| file.name.ends_with(".txt"));
    }

    fn register_media_conversions(_media: Option<&Media>, conversions: &mut Conversions) {
        conversions.add_media_conversion("thumb").width(50);
        conversions
            .add_media_conversion("square")
            .fit(Fit::Crop, 20, 20)
            .format("png")
            .perform_on_collections(["images"]);
    }
}

pub fn configure() -> ApplicationBuilder {
    configure_with(MediaLibraryServiceProvider::new())
}

laravel::db::migrations!(fn migrations = "tests/database/migrations");

/// The test application with `provider`, which gets the `Post` model.
pub fn configure_with(provider: MediaLibraryServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DATABASE_URL", "sqlite::memory:"), ("APP_URL", "https://example.test")])
        .with_providers(move |providers| {
            providers.add(provider.model::<Post>());
        })
        .with_migrations(migrations())
        .refresh_database()
}

pub fn create() -> Application {
    configure().create()
}

pub async fn post() -> Post {
    create!(Post { title: "Hello" }).await.expect("a post")
}

/// A PNG image of `width` × `height`.
pub fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::new(width, height));
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// A temporary file with `contents`, in its own directory.
pub fn temp_file(name: &str, contents: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("medialibrary-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, contents).unwrap();
    path
}
