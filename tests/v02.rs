//! 0.2: queued and deferred conversions, responsive images, video and PDF thumbnails, the
//! commands, downloads and ZIPs, copying and moving, custom generators and version URLs.

mod common;

use common::{Post, png};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::prelude::*;
use laravel::queue;
use laravel::storage;
use laravel::testing::prelude::*;
use laravel_medialibrary::{
    Conversion, Conversions, FileNamer, HasMedia, Media, MediaCollections, MediaLibraryConfig,
    MediaLibraryServiceProvider, MediaStream, PathGenerator, PerformConversions, calculate_widths,
};

#[model]
pub struct Album {
    pub id: i64,
    pub title: String,
}

impl HasMedia for Album {
    fn register_media_collections(collections: &mut MediaCollections) {
        collections.add_media_collection("photos").with_responsive_images();
    }

    fn register_media_conversions(_media: Option<&Media>, conversions: &mut Conversions) {
        conversions
            .add_media_conversion("thumb")
            .width(40)
            .non_queued()
            .with_responsive_images();
        conversions.add_media_conversion("big").width(60).queued();
        conversions
            .add_media_conversion("preview")
            .width(20)
            .non_queued()
            .extract_video_frame_at_second(3.0)
            .pdf_page_number(2);
    }
}

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn base(provider: MediaLibraryServiceProvider) -> ApplicationBuilder {
    common::configure_with(provider.model::<Album>()).with_config(|config, _| {
        let media = config.section_mut::<MediaLibraryConfig>();
        media.ffmpeg_path = fixture("bin/ffmpeg");
        media.ffprobe_path = fixture("bin/ffprobe");
        media.ghostscript_path = fixture("bin/gs");
        media.queue_conversions_by_default = false;
    })
}

fn configure() -> ApplicationBuilder {
    base(MediaLibraryServiceProvider::new())
}

fn create() -> Application {
    configure().create()
}

async fn album() -> Album {
    create!(Album { title: "Holiday" }).await.expect("an album")
}

#[laravel::test(app = create)]
async fn queued_conversions_are_pushed_on_the_queue(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let queue = queue::fake();
    let album = album().await;

    let media = album
        .add_media_from_bytes(png(100, 50), "a.png")
        .to_media_collection("default")
        .await?;

    let media = Media::find(media.id).await?.expect("the media");
    assert!(
        media.has_generated_conversion("thumb"),
        "non-queued conversions run right away"
    );
    assert!(!media.has_generated_conversion("big"));
    queue.assert_pushed_where::<PerformConversions>(|job| {
        job.media_id() == media.id && job.conversion_names() == ["big"]
    });
    Ok(())
}

#[laravel::test(app = create)]
async fn queued_conversions_run_on_the_sync_queue(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;

    let media = album
        .add_media_from_bytes(png(100, 50), "a.png")
        .to_media_collection("default")
        .await?;

    let media = Media::find(media.id).await?.expect("the media");
    assert!(media.has_generated_conversion("big"));
    disk.assert_exists(&format!("{}/conversions/a-big.jpg", media.id)).await;
    Ok(())
}

#[laravel::test(app = create)]
async fn responsive_images_are_generated(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;

    let media = album
        .add_media_from_bytes(png(600, 300), "photo.png")
        .to_media_collection("photos")
        .await?;
    let media = Media::find(media.id).await?.expect("the media");

    assert!(media.has_responsive_images(""), "{}", media.responsive_images);
    assert!(media.has_responsive_images("thumb"));
    let original = media.responsive_images_for("");
    assert_eq!(original[0].1, 600);
    let first = &original[0].0;
    assert!(first.starts_with("photo___media_library_original_600_300."), "{first}");
    disk.assert_exists(&format!("{}/responsive-images/{first}", media.id))
        .await;

    let srcset = media.get_srcset("").await?;
    assert!(srcset.contains(" 600w"), "{srcset}");
    assert!(
        srcset.contains("data:image/svg+xml;base64,"),
        "the placeholder is in the srcset"
    );
    assert!(srcset.ends_with(" 32w"));
    Ok(())
}

#[test]
fn widths_follow_the_file_size_optimized_calculator() {
    assert_eq!(calculate_widths(5_000, 100, 100), vec![100]);
    let widths = calculate_widths(500_000, 2000, 1000);
    assert_eq!(widths[0], 2000);
    assert!(widths.len() > 3);
}

#[laravel::test(app = create)]
async fn videos_and_pdfs_get_thumbnails(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;
    let _ = std::fs::remove_file(fixture("ffmpeg-args.txt"));
    let _ = std::fs::remove_file(fixture("gs-args.txt"));

    let mp4 = [&[0, 0, 0, 0x18][..], b"ftypmp42", &[0; 16]].concat();
    let video = album
        .add_media_from_bytes(mp4, "clip.mp4")
        .to_media_collection("default")
        .await?;
    let video = Media::find(video.id).await?.expect("the media");
    assert_eq!(video.mime_type.as_deref(), Some("video/mp4"));
    assert!(video.has_generated_conversion("preview"));
    disk.assert_exists(&format!("{}/conversions/clip-preview.jpg", video.id))
        .await;
    let args = std::fs::read_to_string(fixture("ffmpeg-args.txt"))?;
    assert!(
        args.lines().any(|line| line.contains("-ss 3")),
        "the preview's frame is at 3 seconds: {args}"
    );

    let pdf = album
        .add_media_from_bytes(b"%PDF-1.4\n%%EOF\n".to_vec(), "doc.pdf")
        .to_media_collection("default")
        .await?;
    let pdf = Media::find(pdf.id).await?.expect("the media");
    assert!(pdf.has_generated_conversion("preview"));
    let args = std::fs::read_to_string(fixture("gs-args.txt"))?;
    assert!(
        args.lines().any(|line| line.contains("-dFirstPage=2")),
        "the preview is page 2: {args}"
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn the_regenerate_command_recreates_conversions(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;
    let media = album
        .add_media_from_bytes(png(100, 50), "a.png")
        .to_media_collection("default")
        .await?;
    let path = format!("{}/conversions/a-thumb.jpg", media.id);
    disk.delete(&path).await?;
    disk.assert_missing(&path).await;

    app.command("media-library:regenerate --only=thumb --only-missing")
        .await
        .assert_successful();

    disk.assert_exists(&path).await;
    Ok(())
}

#[laravel::test(app = create)]
async fn the_clean_command_removes_deprecated_and_orphaned_files(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;
    let media = album
        .add_media_from_bytes(png(100, 50), "a.png")
        .to_media_collection("default")
        .await?;
    disk.put(&format!("{}/conversions/a-old.jpg", media.id), "old").await?;
    disk.put("999/orphan.png", "orphan").await?;

    app.command("media-library:clean --dry-run").await.assert_successful();
    disk.assert_exists("999/orphan.png").await;

    app.command("media-library:clean").await.assert_successful();
    disk.assert_missing(&format!("{}/conversions/a-old.jpg", media.id))
        .await;
    disk.assert_exists(&format!("{}/conversions/a-thumb.jpg", media.id))
        .await;
    disk.assert_missing("999/orphan.png").await;
    Ok(())
}

#[laravel::test(app = create)]
async fn the_clear_command_deletes_a_collection(app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let album = album().await;
    album.add_media_from_string("a").to_media_collection("default").await?;
    album.add_media_from_string("b").to_media_collection("other").await?;

    app.command(&format!("media-library:clear {} default", Album::media_morph_type()))
        .await
        .assert_successful();

    assert!(!album.has_media("default").await?);
    assert!(album.has_media("other").await?);
    Ok(())
}

#[laravel::test(app = create)]
async fn media_can_be_downloaded_alone_or_as_a_zip(_app: Application) -> laravel::Result<()> {
    storage::fake("public")?;
    let album = album().await;
    let a = album
        .add_media_from_bytes(b"first".to_vec(), "notes.txt")
        .to_media_collection("default")
        .await?;
    let b = album
        .add_media_from_bytes(b"second".to_vec(), "notes.txt")
        .to_media_collection("default")
        .await?;

    let response = a.to_response("").await?;
    assert_eq!(
        response.headers()["content-disposition"],
        "attachment; filename=\"notes.txt\""
    );
    assert_eq!(response.headers()["content-length"], "5");
    let inline = a.to_inline_response("").await?;
    assert_eq!(
        inline.headers()["content-disposition"],
        "inline; filename=\"notes.txt\""
    );

    let stream = MediaStream::create("files.zip").add_media([a, b]);
    assert_eq!(stream.file_names(), ["notes.txt", "notes (1).txt"]);
    let zip = stream.to_bytes().await?;
    assert!(zip.starts_with(b"PK"));
    Ok(())
}

#[laravel::test(app = create)]
async fn media_can_be_added_from_a_disk_copied_and_moved(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    disk.put("imports/report.txt", "report").await?;
    let album = album().await;
    let post = common::post().await;

    let media = album
        .add_media_from_disk("imports/report.txt", Some("public"))
        .await?
        .to_media_collection("default")
        .await?;
    assert_eq!(media.file_name, "report.txt");

    let copy = media.copy(&post, "files", "", "").await?;
    assert_eq!(copy.model_type, Post::media_morph_type());
    assert!(album.has_media("default").await?);

    let moved = media.move_to(&post, "moved", "", "renamed.txt").await?;
    assert_eq!(moved.file_name, "renamed.txt");
    assert!(!album.has_media("default").await?);
    assert_eq!(moved.contents().await?, b"report");
    Ok(())
}

struct ByCollection;

impl PathGenerator for ByCollection {
    fn get_path(&self, media: &Media) -> String {
        format!("{}/{}/", media.collection_name, media.id)
    }
}

struct Prefixed;

impl FileNamer for Prefixed {
    fn conversion_file_name(&self, file_name: &str, conversion: &Conversion) -> String {
        format!(
            "{}-of-{}",
            conversion.name(),
            file_name.split('.').next().unwrap_or_default()
        )
    }
}

fn with_generators() -> Application {
    base(
        MediaLibraryServiceProvider::new()
            .path_generator(ByCollection)
            .file_namer(Prefixed),
    )
    .with_config(|config, _| {
        config.section_mut::<MediaLibraryConfig>().version_urls = true;
    })
    .create()
}

#[laravel::test(app = with_generators)]
async fn custom_generators_and_version_urls_are_used(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("public")?;
    let album = album().await;

    let media = album
        .add_media_from_bytes(png(100, 50), "a.png")
        .to_media_collection("default")
        .await?;

    disk.assert_exists(&format!("default/{}/a.png", media.id)).await;
    disk.assert_exists(&format!("default/{}/conversions/thumb-of-a.jpg", media.id))
        .await;
    let media = Media::find(media.id).await?.expect("the media");
    let url = media.get_url("thumb").await?;
    assert!(url.contains("?v="), "{url}");
    Ok(())
}
