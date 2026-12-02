# Changelog

All notable changes to this package are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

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
