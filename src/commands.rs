//! The package's console commands.

use laravel::console::{Console, command, escape_markup};

use crate::config::config;
use crate::crawler::crawl;
use crate::image::{self, create_image_from_url, is_image_url, is_image_url_cached, is_signed_image_url};
use crate::job::GenerateImage;

/// Clear the cached Open Graph images.
#[command("og-image:clear-cache")]
pub async fn clear_cache(console: &mut Console) -> laravel::Result<()> {
    console.info("Clearing cached open graph images...");

    image::disk()?.delete_directory(&image::storage_path(None)).await?;

    console.success("All done");

    Ok(())
}

/// Crawl the site and generate the Open Graph images of its pages (on the queue), so no visitor
/// or crawler has to wait for them.
#[command("og-image:warm")]
pub async fn warm(
    /// The URL to start crawling at (default: APP_URL).
    url: Option<String>,
    /// The number of pages to crawl at the same time.
    #[arg(long, default_value_t = 5)]
    concurrency: usize,
    /// The maximum number of pages to crawl.
    #[arg(long)]
    limit: Option<usize>,
    /// Generate the images right away, instead of on the queue.
    #[arg(long)]
    sync: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    if config().debug {
        console.error("Images are not cached in debug mode (OG_IMAGE_DEBUG), so there is nothing to warm.");

        return Ok(1);
    }

    let url = url
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| laravel::config().app.url.clone());

    let crawl = crawl(&url, concurrency, limit).await?;

    // A page that can't be crawled (a broken link, say) is worth a warning, but only an image that
    // can't be generated fails the command, so it can run in a deploy without breaking it...
    for (page, reason) in &crawl.failed_pages {
        console.warn(format!("Could not crawl {page}: {reason}"));
    }

    // Only the images of this application: other og:images are static files or live elsewhere...
    let images: Vec<_> = crawl
        .image_urls
        .iter()
        .filter(|(image_url, _)| is_image_url(image_url))
        .collect();

    console.info(format!(
        "Crawled {} pages of {url} and found {} images.",
        crawl.crawled_pages,
        images.len()
    ));

    let (mut generated, mut queued, mut cached, mut failed) = (0, 0, 0, 0);

    for (image_url, page) in images {
        let status = match warm_image(image_url, sync).await {
            Ok(Status::Generated) => {
                generated += 1;
                "<fg=green;options=bold>GENERATED</>"
            }
            Ok(Status::Queued) => {
                queued += 1;
                "<fg=green;options=bold>QUEUED</>"
            }
            Ok(Status::Cached) => {
                cached += 1;
                "<fg=gray>CACHED</>"
            }
            Err(error) => {
                laravel::report(error);
                failed += 1;
                "<fg=red;options=bold>FAILED</>"
            }
        };

        console.markup(format!("  {} {status}", escape_markup(page)));
    }

    console.new_line();
    console.info(if sync {
        format!("{generated} generated, {cached} already cached, {failed} failed.")
    } else {
        format!("{queued} queued, {cached} already cached, {failed} failed.")
    });

    Ok(u8::from(failed > 0))
}

enum Status {
    Generated,
    Queued,
    Cached,
}

/// Generate the image of a URL, or put it on the queue. The signature is checked here in both
/// cases, so a bad URL fails the command rather than a job later on.
async fn warm_image(image_url: &str, sync: bool) -> laravel::Result<Status> {
    if !is_signed_image_url(image_url) {
        return Err(laravel::Error::msg(format!(
            "Not a validly signed image URL: {image_url}"
        )));
    }

    if is_image_url_cached(image_url).await? {
        return Ok(Status::Cached);
    }

    if !sync {
        GenerateImage::queue(image_url).await?;

        return Ok(Status::Queued);
    }

    Ok(if create_image_from_url(image_url).await? {
        Status::Generated
    } else {
        Status::Cached
    })
}
