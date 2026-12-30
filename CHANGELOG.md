# Changelog

All notable changes to this package are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

## 0.7.0 — 2026-12-30

- Requires laravel-rust 0.7 (`laravel-rust = "0.7"`). No code changes. The new English inflection rules of 0.6 don't affect the table: the `Media` model names it explicitly (`#[model(table = "media")]`), so it stays PHP's `media`, and the crate has no `constrained()` foreign keys or resource routes. Applications on laravel-rust 0.5 keep using 0.6.x. Applications follow the [laravel-rust upgrade guide](https://github.com/laravel/rust-framework/blob/v0.7.0/docs/upgrade.md) (sections 0.6.0 and 0.7.0).

## 0.6.0 — 2026-12-24

- Requires laravel-rust 0.5 (`laravel-rust = "0.5"`). No code changes: the crate uses none of the APIs 0.5 changed; see the [laravel-rust upgrade guide](https://github.com/laravel/rust-framework/blob/v0.5.0/docs/upgrade.md) for the application side.
- Dependencies: zip 9.10 (#6).

## 0.5.0 — 2026-12-17

- Requires laravel-rust 0.4 (`laravel-rust = "0.4"`). No code changes: the crate uses none of the APIs 0.4 changed, and it stores no ULIDs (media ids and `model_id` are integers, `uuid` is a UUID), so the lowercase `Ulid` change needs no migration of the `media` table; see the [laravel-rust upgrade guide](https://github.com/laravel/rust-framework/blob/v0.4.0/docs/upgrade.md) for the application side. Thanks @MElkmeshi, #5.

## 0.4.0 — 2026-12-09

- Requires laravel-rust 0.3 (unified database API without sqlx; CSRF token mismatches answer `403`). The package's migrations now take `laravel::db::Transaction`, so applications on laravel-rust 0.2 stay on the previous release.

## 0.3.0 — 2026-12-04

- Requires laravel-rust 0.2. Its `laravel::db::migrations!` macro is now declared at module level (`laravel::db::migrations!(fn migrations = "...");`), so applications on laravel-rust 0.1 stay on the previous release.
- base64 0.23 (#1), infer 0.22 (#2), zip 9 (#4).

## 0.2.1 — 2026-12-02

- `add_media_from_url` stops downloading once the file is bigger than `max_file_size`, so a huge or endless response can't fill the memory.
- The configured `allowed_extensions` and `disallowed_extensions` are compared without case and without a leading dot, like PHP's `normalizeExtensions`.
- A file's type is taken from its name only when its contents can't tell it, as with PHP's `finfo`: a `.jpg`, `.mp4` or `.pdf` whose contents are something else is no longer treated as an image, a video or a PDF.

## 0.2.0 — 2026-12-02

- **Conversions are queued by default**, as in PHP (`queue_conversions_by_default`); `non_queued()`, `queued()` and `deferred()` choose per conversion. Set `QUEUE_CONVERSIONS_BY_DEFAULT=false` for 0.1's behaviour.
- Responsive images with placeholders, `get_srcset` and `get_responsive_image_urls`.
- Image optimizers, and video (ffmpeg) and PDF (Ghostscript) thumbnails.
- The `media-library:regenerate`, `media-library:clean` and `media-library:clear` commands.
- Downloads (`to_response`, `to_inline_response`), `MediaStream` ZIPs and temporary URLs.
- `add_media_from_upload`, `add_media_from_disk`, and copying and moving media.
- Custom path generators, file namers and URL generators, and `version_urls`.

## 0.1.0 — 2026-12-02

First release.
