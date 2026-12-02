//! Adding, reading, converting and deleting media, ported from the PHP package's tests where
//! they map.

mod common;

use common::{Post, png, post, temp_file};
use laravel::event;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_medialibrary::events::{
    CollectionHasBeenCleared, ConversionHasBeenCompleted, ConversionWillStart, MediaHasBeenAdded,
};
use laravel_medialibrary::{HasMedia, Media};
use serde_json::json;

#[laravel::test(app = common::create)]
async fn it_can_add_a_file_to_the_default_disk(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let post = post().await;
    let path = temp_file("test.txt", b"hello");

    let media = post.add_media(&path).to_media_collection("default").await?;

    assert_eq!(media.collection_name, "default");
    assert_eq!(media.name, "test");
    assert_eq!(media.file_name, "test.txt");
    assert_eq!(media.mime_type.as_deref(), Some("text/plain"));
    assert_eq!(media.disk, "public");
    assert_eq!(media.size, 5);
    assert_eq!(media.model_type, Post::media_morph_type());
    assert_eq!(media.order_column, Some(1));
    assert!(media.uuid.is_some());
    disk.assert_contents(&format!("{}/test.txt", media.id), b"hello").await;
    // The original is moved, as in PHP.
    assert!(!path.exists());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_preserve_the_original_and_name_the_media(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let post = post().await;
    let path = temp_file("test.txt", b"hello");

    let media = post
        .add_media(&path)
        .preserving_original()
        .using_name("custom name")
        .using_file_name("other file#1.txt")
        .with_custom_properties(json!({ "author": { "name": "Taylor" } }))
        .to_media_collection("default")
        .await?;

    assert!(path.exists());
    assert_eq!(media.name, "custom name");
    assert_eq!(media.file_name, "other-file-1.txt");
    assert_eq!(media.get_custom_property("author.name"), Some(&json!("Taylor")));
    disk.assert_exists(&format!("{}/other-file-1.txt", media.id)).await;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_add_media_from_a_string_and_base64(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    let text = post
        .add_media_from_string("some text")
        .to_media_collection("default")
        .await?;
    assert_eq!(text.file_name, "text.txt");

    let image = base64_png();
    let media = post
        .add_media_from_base64(&image, &["image/png"])?
        .to_media_collection("default")
        .await?;
    assert_eq!(media.mime_type.as_deref(), Some("image/png"));

    let uri = format!("data:image/png;base64,{image}");
    post.add_media_from_base64(&uri, &[])?
        .to_media_collection("default")
        .await?;

    let error = post.add_media_from_base64("not base64!", &[]).err().expect("an error");
    assert_eq!(error.to_string(), "Invalid base64 data provided");
    assert!(post.add_media_from_base64(&image, &["image/jpeg"]).is_err());
    Ok(())
}

fn base64_png() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(png(10, 10))
}

#[laravel::test(app = common::create)]
async fn it_refuses_missing_too_big_and_dangerous_files(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    let error = post
        .add_media("/does/not/exist.jpg")
        .to_media_collection("default")
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "File `/does/not/exist.jpg` does not exist");

    let error = post
        .add_media_from_bytes(b"<?php".to_vec(), "shell.php")
        .to_media_collection("default")
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "The file name `shell.php` was sanitized to `shell.php`. The extension `php` is not allowed because it poses a security risk."
    );

    let error = post
        .add_media_from_bytes(vec![0; 11 * 1024 * 1024], "big.bin")
        .to_media_collection("default")
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "File `big.bin` has a size of 11 MB which is greater than the maximum allowed 10 MB"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn collections_accept_only_their_files(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    let error = post
        .add_media_from_string("text")
        .to_media_collection("images")
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!(
            "The file with properties `name: text.txt, size: 4, mime: text/plain` was not accepted into the collection named `images` of model `{}` with id `{}`",
            Post::media_morph_type(),
            post.id
        )
    );

    post.add_media_from_string("text")
        .to_media_collection("documents")
        .await?;
    assert!(
        post.add_media_from_bytes(png(2, 2), "a.png")
            .to_media_collection("documents")
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_get_media_urls_and_paths(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    assert_eq!(post.get_first_media_url("avatar", "").await?, "/default.jpg");
    assert_eq!(post.get_first_media_url("default", "").await?, "");

    let media = post
        .add_media_from_bytes(png(100, 50), "photo.png")
        .to_media_collection("avatar")
        .await?;

    let url = post.get_first_media_url("avatar", "").await?;
    assert!(url.ends_with(&format!("/{}/photo.png", media.id)), "{url}");
    let thumb = post.get_first_media_url("avatar", "thumb").await?;
    assert!(
        thumb.ends_with(&format!("/{}/conversions/photo-thumb.jpg", media.id)),
        "{thumb}"
    );
    assert_eq!(
        media.get_path_relative_to_root("thumb")?,
        format!("{}/conversions/photo-thumb.jpg", media.id)
    );
    assert!(
        post.get_first_media_path("avatar", "")
            .await?
            .ends_with(&format!("{}/photo.png", media.id))
    );
    assert!(media.get_url("missing").await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_performs_conversions_on_images(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let post = post().await;

    let media = post
        .add_media_from_bytes(png(100, 50), "photo.png")
        .to_media_collection("images")
        .await?;
    let media = Media::find(media.id).await?.expect("the media");

    assert!(media.has_generated_conversion("thumb"));
    assert!(media.has_generated_conversion("square"));
    assert_eq!(media.get_media_conversion_names(), ["thumb", "square"]);

    let thumb = disk_image(&disk, &format!("{}/conversions/photo-thumb.jpg", media.id)).await;
    assert_eq!((thumb.width(), thumb.height()), (50, 25));
    let square = disk_image(&disk, &format!("{}/conversions/photo-square.png", media.id)).await;
    assert_eq!((square.width(), square.height()), (20, 20));

    // `square` is only performed on `images`.
    let other = post
        .add_media_from_bytes(png(10, 10), "b.png")
        .to_media_collection("default")
        .await?;
    let other = Media::find(other.id).await?.expect("the media");
    assert!(other.has_generated_conversion("thumb"));
    assert!(!other.has_generated_conversion("square"));

    // Not an image: no conversions.
    let text = post.add_media_from_string("x").to_media_collection("default").await?;
    assert!(
        !Media::find(text.id)
            .await?
            .expect("the media")
            .has_generated_conversion("thumb")
    );
    Ok(())
}

async fn disk_image(disk: &laravel::storage::FakeDisk, path: &str) -> image::DynamicImage {
    let bytes = disk.get(path).await.expect("the converted file");
    image::load_from_memory(&bytes).expect("an image")
}

#[laravel::test(app = common::create)]
async fn single_file_collections_keep_only_the_latest(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let post = post().await;

    let first = post
        .add_media_from_bytes(png(2, 2), "a.png")
        .to_media_collection("avatar")
        .await?;
    let second = post
        .add_media_from_bytes(png(2, 2), "b.png")
        .to_media_collection("avatar")
        .await?;

    let media = post.get_media("avatar").await?;
    assert_eq!(media.iter().map(|media| media.id).collect::<Vec<_>>(), [second.id]);
    disk.assert_missing(&format!("{}/a.png", first.id)).await;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn only_keep_latest_keeps_the_newest(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    let mut ids = Vec::new();
    for name in ["a.txt", "b.txt", "c.txt"] {
        ids.push(
            post.add_media_from_bytes(b"x".to_vec(), name)
                .to_media_collection("gallery")
                .await?
                .id,
        );
    }

    let kept: Vec<i64> = post.get_media("gallery").await?.iter().map(|media| media.id).collect();
    assert_eq!(kept, [ids[1], ids[2]]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn media_are_ordered_and_can_be_queried(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;

    let a = post.add_media_from_string("a").to_media_collection("default").await?;
    let b = post.add_media_from_string("b").to_media_collection("default").await?;

    assert_eq!(b.order_column, Some(2));
    assert!(post.has_media("default").await?);
    assert!(!post.has_media("other").await?);
    assert_eq!(post.get_first_media("default").await?.map(|media| media.id), Some(a.id));
    assert_eq!(post.get_last_media("default").await?.map(|media| media.id), Some(b.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_can_clear_a_collection_and_delete_media(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let events = event::fake();
    let post = post().await;

    let a = post
        .add_media_from_bytes(png(10, 10), "a.png")
        .to_media_collection("default")
        .await?;
    let b = post.add_media_from_string("b").to_media_collection("default").await?;

    post.delete_media(b.id).await?;
    disk.assert_missing(&format!("{}/text.txt", b.id)).await;

    post.clear_media_collection("default").await?;
    assert!(!post.has_media("default").await?);
    disk.assert_missing(&format!("{}/a.png", a.id)).await;
    disk.assert_missing(&format!("{}/conversions/a-thumb.jpg", a.id)).await;

    events.assert_dispatched_where::<CollectionHasBeenCleared<Post>>(|event| event.collection_name == "default");
    assert!(post.delete_media(a.id).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn it_dispatches_the_events(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let events = event::fake();
    let post = post().await;

    post.add_media_from_bytes(png(10, 10), "a.png")
        .to_media_collection("images")
        .await?;

    events.assert_dispatched::<MediaHasBeenAdded>();
    events.assert_dispatched_times::<ConversionWillStart>(2);
    events.assert_dispatched_where::<ConversionHasBeenCompleted>(|event| event.conversion.name() == "square");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn custom_properties_can_be_changed(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let post = post().await;
    let mut media = post.add_media_from_string("a").to_media_collection("default").await?;

    media
        .set_custom_property("filters.color", "red")
        .forget_custom_property("missing");
    media.save_custom_properties().await?;

    let fresh = Media::find(media.id).await?.expect("the media");
    assert_eq!(fresh.get_custom_property("filters.color"), Some(&json!("red")));
    assert!(fresh.has_custom_property("filters"));
    assert_eq!(fresh.human_readable_size(), "1 B");
    Ok(())
}

fn with_small_max_file_size() -> Application {
    common::configure()
        .with_config(|config, _| {
            config
                .section_mut::<laravel_medialibrary::MediaLibraryConfig>()
                .max_file_size = 1024;
        })
        .create()
}

#[laravel::test(app = with_small_max_file_size)]
async fn downloads_bigger_than_the_maximum_file_size_are_refused(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let _http = laravel::http::client::fake()
        .with(
            "example.test/small/*",
            laravel::http::client::response().body(png(2, 2)),
        )
        .with(
            "example.test/huge/*",
            laravel::http::client::response().body(vec![b'a'; 64 * 1024]),
        );
    let post = post().await;

    let media = post
        .add_media_from_url("https://example.test/small/photo.png", &[])
        .await?
        .to_media_collection("default")
        .await?;
    assert_eq!(media.file_name, "photo.png");

    let error = match post.add_media_from_url("https://example.test/huge/file.txt", &[]).await {
        Ok(_) => panic!("a download over the maximum file size is refused"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("greater than the maximum allowed 1 KB"), "{error}");
    assert_eq!(Media::query().count().await?, 1);
    Ok(())
}
