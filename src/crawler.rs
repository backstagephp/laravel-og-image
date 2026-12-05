//! Crawling a site for the images of its pages (see `og-image:warm`).

use std::collections::{HashSet, VecDeque};

use futures::StreamExt;
use laravel::http::client;
use scraper::{Html, Selector};
use url::Url;

/// What a crawl found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Crawl {
    /// The image URLs, each with the first page it was found on, in the order they were found.
    pub image_urls: Vec<(String, String)>,
    /// The pages that could not be crawled, with the reason.
    pub failed_pages: Vec<(String, String)>,
    /// The number of pages crawled.
    pub crawled_pages: usize,
}

/// Crawl the pages of the site at `start` (the internal URLs, not the images, videos or scripts
/// they link to, and without `robots.txt`, as it's your own site), `concurrency` pages at a time
/// and at most `limit` pages, and collect their `og:image` and `twitter:image` URLs.
///
/// # Errors
///
/// Fails when `start` isn't an `http` or `https` URL.
pub async fn crawl(start: &str, concurrency: usize, limit: Option<usize>) -> laravel::Result<Crawl> {
    let start = Url::parse(start).map_err(|error| laravel::Error::msg(format!("Invalid URL `{start}`: {error}")))?;
    if !matches!(start.scheme(), "http" | "https") {
        return Err(laravel::Error::msg(format!(
            "Can't crawl `{start}`: not an http(s) URL"
        )));
    }

    let mut crawl = Crawl::default();
    let mut seen_images = HashSet::new();
    let mut seen_pages = HashSet::from([page_key(&start)]);
    let mut queue = VecDeque::from([start.clone()]);

    while !queue.is_empty() {
        let remaining = limit.map_or(usize::MAX, |limit| limit.saturating_sub(crawl.crawled_pages));
        if remaining == 0 {
            break;
        }

        let batch: Vec<Url> = queue.drain(..queue.len().min(remaining)).collect();

        let mut responses = futures::stream::iter(batch)
            .map(|page| async move {
                let response = client::get(page.as_str()).send().await;
                (page, response)
            })
            .buffered(concurrency.max(1));

        while let Some((page, response)) = responses.next().await {
            crawl.crawled_pages += 1;

            let response = match response {
                Ok(response) if response.successful() => response,
                Ok(response) => {
                    crawl
                        .failed_pages
                        .push((page.to_string(), response.status().to_string()));
                    continue;
                }
                Err(error) => {
                    crawl.failed_pages.push((page.to_string(), error.to_string()));
                    continue;
                }
            };

            if !response
                .header("content-type")
                .is_some_and(|kind| kind.contains("html"))
            {
                continue;
            }

            // Links are resolved against the URL the page ended up at, after redirects...
            let base = Url::parse(response.url()).unwrap_or_else(|_| page.clone());
            let html = response.text();
            let html: &str = &html;

            for image_url in image_urls(html) {
                if seen_images.insert(image_url.clone()) {
                    crawl.image_urls.push((image_url, page.to_string()));
                }
            }

            for link in links(html, &base) {
                if is_internal_page(&link, &start) && seen_pages.insert(page_key(&link)) {
                    queue.push_back(link);
                }
            }
        }
    }

    Ok(crawl)
}

/// The `og:image` and `twitter:image` URLs in a page's HTML, with entities like `&amp;` decoded.
#[must_use]
pub fn image_urls(html: &str) -> Vec<String> {
    if html.trim().is_empty() {
        return Vec::new();
    }

    let selector = Selector::parse(
        r#"meta[property="og:image"], meta[name="og:image"], meta[property="twitter:image"], meta[name="twitter:image"]"#,
    )
    .expect("the selector is valid");

    let mut urls: Vec<String> = Vec::new();

    for element in Html::parse_document(html).select(&selector) {
        let Some(url) = element.value().attr("content").map(str::trim) else {
            continue;
        };

        if !url.is_empty() && !urls.iter().any(|seen| seen == url) {
            urls.push(url.to_owned());
        }
    }

    urls
}

/// The URLs the page links to, resolved and without their fragment.
fn links(html: &str, base: &Url) -> Vec<Url> {
    let selector = Selector::parse("a[href]").expect("the selector is valid");

    Html::parse_document(html)
        .select(&selector)
        .filter_map(|element| element.value().attr("href"))
        .filter_map(|href| base.join(href.trim()).ok())
        .map(|mut url| {
            url.set_fragment(None);
            url
        })
        .collect()
}

/// Whether a URL is a page of the site: on the same host, and with an extension pages have (none,
/// `.html`, `.htm` or `.php`), not an image, video or script.
fn is_internal_page(url: &Url, start: &Url) -> bool {
    if url.origin() != start.origin() {
        return false;
    }

    let file = url.path().rsplit('/').next().unwrap_or_default();
    let extension = file
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();

    matches!(extension.as_str(), "" | "html" | "htm" | "php")
}

fn page_key(url: &Url) -> String {
    url.as_str().to_owned()
}
