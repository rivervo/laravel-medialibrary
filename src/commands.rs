//! The package's commands: `media-library:regenerate`, `media-library:clean` and
//! `media-library:clear`.

use std::collections::BTreeSet;

use futures_util::StreamExt;
use laravel::console::{Console, command};

use crate::generators;
use crate::manipulator;
use crate::media::Media;
use crate::registry;

/// Regenerate the derived images of media
#[command("media-library:regenerate")]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub async fn regenerate(
    console: &mut Console,
    /// Only the media of this model type.
    model_type: Option<String>,
    /// Only these media IDs.
    #[arg(long, value_delimiter = ',')]
    ids: Vec<i64>,
    /// Regenerate specific conversions
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Regenerate media with an id equal to or higher than the provided value
    #[arg(long)]
    starting_from_id: Option<i64>,
    /// Exclude the provided id when regenerating from a specific id
    #[arg(short = 'X', long)]
    exclude_starting_id: bool,
    /// Regenerate only missing conversions
    #[arg(long)]
    only_missing: bool,
    /// Regenerate responsive images
    #[arg(long)]
    with_responsive_images: bool,
    /// Force the operation to run when in production
    #[arg(long)]
    force: bool,
    /// Queue all conversions, even non-queued ones
    #[arg(long)]
    queue_all: bool,
) -> laravel::Result<()> {
    let _ = force;
    let mut query = Media::query();
    if let Some(model_type) = model_type {
        query = query.filter(Media::model_type.eq(model_type));
    }
    if !ids.is_empty() {
        query = query.filter(Media::id.is_in(ids));
    }
    if let Some(start) = starting_from_id {
        query = if exclude_starting_id {
            query.filter(Media::id.gt(start))
        } else {
            query.filter(Media::id.ge(start))
        };
    }

    let mut errors = Vec::new();
    for media in query.order_by(Media::id.asc()).get().await? {
        let id = media.id;
        if let Err(error) =
            manipulator::create_derived_files(media, &only, only_missing, with_responsive_images, queue_all).await
        {
            errors.push((id, error.to_string()));
        }
    }

    if !errors.is_empty() {
        console.warn("All done, but with some error messages:");
        for (id, message) in errors {
            console.warn(format!("Media id {id}: `{message}`"));
        }
    }
    console.info("All done!");
    Ok(())
}

/// Clean deprecated conversions and files without related model
#[command("media-library:clean")]
#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
pub async fn clean(
    console: &mut Console,
    /// Only the media of this model type.
    model_type: Option<String>,
    /// Only the media of this collection.
    collection_name: Option<String>,
    /// Only this disk.
    disk: Option<String>,
    /// List files that will be removed without removing them
    #[arg(long)]
    dry_run: bool,
    /// Force the operation to run when in production
    #[arg(long)]
    force: bool,
    /// Limit the number of requests per second
    #[arg(long)]
    rate_limit: Option<u64>,
    /// Delete orphaned media items
    #[arg(long)]
    delete_orphaned: bool,
    /// Do not remove deprecated conversions
    #[arg(long)]
    skip_conversions: bool,
) -> laravel::Result<()> {
    let _ = force;
    let pause = |factor: u64| async move {
        if let Some(rate) = rate_limit.filter(|rate| *rate > 0) {
            laravel::task::sleep(std::time::Duration::from_micros(1_000_000 * factor / rate)).await;
        }
    };
    let found = if dry_run { "found" } else { "has been removed" };

    let mut query = Media::query();
    if let Some(model_type) = &model_type {
        query = query.filter(Media::model_type.eq(model_type.clone()));
    }
    if let Some(collection) = &collection_name {
        query = query.filter(Media::collection_name.eq(collection.clone()));
    }
    if let Some(disk) = &disk {
        query = query.filter(Media::disk.eq(disk.clone()));
    }
    let mut items = query.get().await?;

    if delete_orphaned {
        let mut kept = Vec::new();
        for media in items {
            if registry::owner_exists(&media).await? {
                kept.push(media);
                continue;
            }
            console.info(format!("Orphaned Media[id={}] found", media.id));
            if !dry_run {
                let id = media.id;
                media.delete_with_files().await?;
                console.info(format!("Orphaned Media[id={id}] has been removed"));
            }
            pause(1).await;
        }
        items = kept;
    }

    if !skip_conversions {
        for media in &items {
            let current: BTreeSet<String> = media
                .get_media_conversion_names()
                .iter()
                .filter_map(|name| media.conversion(name).ok())
                .map(|conversion| generators::conversion_file(&conversion, &media.file_name))
                .collect();
            let directory = generators::conversions_dir(media);
            let conversions_disk = laravel::storage::disk(media.conversion_disk())?;
            let mut files = conversions_disk.files(&directory);
            while let Some(path) = files.next().await {
                let path = path?;
                let name = path.rsplit('/').next().unwrap_or_default().to_owned();
                if !current.contains(&name) {
                    if !dry_run {
                        conversions_disk.delete(&path).await?;
                    }
                    console.info(format!("Deprecated conversion file `{path}` {found}"));
                }
            }
            pause(2).await;
        }
    }

    // `deleteOrphanedDirectories`: media directories without a media row.
    let config = crate::config::current();
    let prefix = if config.prefix.is_empty() {
        String::new()
    } else {
        format!("{}/", config.prefix.trim_matches('/'))
    };
    let all = Media::query().get().await?;
    let mut disks: BTreeSet<String> = match &disk {
        Some(disk) => [disk.clone()].into(),
        None => all
            .iter()
            .flat_map(|media| [media.disk.clone(), media.conversion_disk().to_owned()])
            .collect(),
    };
    if disks.is_empty() {
        disks.insert(config.disk_name.clone());
    }
    let used: BTreeSet<String> = all.iter().map(generators::media_dir).collect();
    for disk_name in disks {
        let storage = laravel::storage::disk(&disk_name)?;
        let mut directories = storage.directories(&prefix);
        while let Some(directory) = directories.next().await {
            let directory = directory?.trim_end_matches('/').to_owned();
            if used.contains(&directory) {
                continue;
            }
            if !dry_run {
                storage.delete_directory(&directory).await?;
            }
            pause(1).await;
            console.info(format!(
                "Orphaned media directory `{directory}` on disk `{disk_name}` {found}"
            ));
        }
    }

    console.info("All done!");
    Ok(())
}

/// Delete all items in a media collection
#[command("media-library:clear")]
pub async fn clear(
    console: &mut Console,
    /// Only the media of this model type.
    model_type: Option<String>,
    /// Only the media of this collection.
    collection_name: Option<String>,
    /// Force the operation to run when in production
    #[arg(long)]
    force: bool,
) -> laravel::Result<()> {
    let _ = force;
    let mut query = Media::query();
    if let Some(model_type) = model_type {
        query = query.filter(Media::model_type.eq(model_type));
    }
    if let Some(collection) = collection_name {
        query = query.filter(Media::collection_name.eq(collection));
    }
    for media in query.get().await? {
        media.delete_with_files().await?;
    }
    console.info("All done!");
    Ok(())
}
