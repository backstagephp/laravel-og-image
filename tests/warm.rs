mod common;

use laravel::http::client;
use laravel::queue;
use laravel::storage;
use laravel::testing::prelude::*;
use og_image::GenerateImage;

/// A page with the image in its `og:image` and `twitter:image`.
fn page(image_url: &str, links: &str) -> client::FakeResponse {
    let image_url = image_url.replace('&', "&amp;");

    html(&format!(
        r#"<!DOCTYPE html><html><head><meta property="og:image" content="{image_url}"><meta name="twitter:image" content="{image_url}"></head><body>{links}</body></html>"#
    ))
}

fn html(body: &str) -> client::FakeResponse {
    client::response()
        .header("content-type", "text/html; charset=utf-8")
        .body(body.to_owned())
}

#[laravel::test]
async fn it_collects_the_image_urls_of_a_page_with_entities_decoded() {
    let html = r#"<html><head>
        <meta property="og:image" content="https://example.com/og-image.jpg?title=a&amp;signature=b">
        <meta name="twitter:image" content=" https://example.com/twitter.png ">
        <meta name="twitter:image" content="https://example.com/twitter.png">
        <meta property="og:title" content="Not an image">
        </head></html>"#;

    assert_eq!(
        og_image::image_urls(html),
        [
            "https://example.com/og-image.jpg?title=a&signature=b",
            "https://example.com/twitter.png",
        ]
    );
    assert!(og_image::image_urls("").is_empty());
}

#[laravel::test(app = common::create)]
async fn it_crawls_the_internal_pages_of_a_site(app: Application) {
    let home = og_image::url([("title", "Home")]).unwrap();
    let about = og_image::url([("title", "About")]).unwrap();

    let http = client::fake()
        .with(
            "http://site.test/index.html",
            page(
                &home,
                r#"<a href="/about.html#team">About</a> <a href="/logo.png">Logo</a> <a href="/missing">Missing</a> <a href="https://example.com/">Elsewhere</a>"#,
            ),
        )
        .with("http://site.test/about.html", page(&about, r#"<a href="index.html">Home</a>"#))
        .with("http://site.test/missing", 404)
        .prevent_stray_requests();

    let crawl = og_image::crawl("http://site.test/index.html", 2, None).await.unwrap();

    assert_eq!(crawl.crawled_pages, 3);
    assert_eq!(
        crawl.image_urls,
        [
            (home, "http://site.test/index.html".to_owned()),
            (about, "http://site.test/about.html".to_owned()),
        ]
    );
    assert_eq!(crawl.failed_pages.len(), 1);
    assert_eq!(crawl.failed_pages[0].0, "http://site.test/missing");

    http.assert_not_sent(|request| request.url().contains("logo.png") || request.url().contains("example.com"));
    http.assert_sent_count(3);
    drop(app);
}

#[laravel::test(app = common::create)]
async fn the_crawl_stops_at_the_limit(app: Application) {
    let _http = client::fake()
        .with("http://site.test/a", html(r#"<a href="/b">B</a>"#))
        .with("http://site.test/b", html(r#"<a href="/c">C</a>"#))
        .with("http://site.test/c", html(""));

    let crawl = og_image::crawl("http://site.test/a", 5, Some(2)).await.unwrap();

    assert_eq!(crawl.crawled_pages, 2);
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_crawls_the_site_and_generates_the_images_of_its_pages(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let _http = client::fake()
        .with(
            "http://site.test/index.html",
            page(
                &og_image::url([("title", "Home")]).unwrap(),
                r#"<a href="/about.html">About</a> <a href="/static.html">Static</a>"#,
            ),
        )
        .with(
            "http://site.test/about.html",
            page(&og_image::url([("title", "About")]).unwrap(), ""),
        )
        .with(
            "http://site.test/static.html",
            page("https://example.com/share.png", ""),
        )
        .prevent_stray_requests();

    app.command("og-image:warm http://site.test/index.html --sync")
        .await
        .assert_successful()
        .assert_error_output_contains("Crawled 3 pages of http://site.test/index.html and found 2 images.")
        .assert_error_output_contains("2 generated, 0 already cached, 0 failed.");

    // The second time, everything is in the cache already...
    app.command("og-image:warm http://site.test/index.html --sync")
        .await
        .assert_successful()
        .assert_error_output_contains("0 generated, 2 already cached, 0 failed.");

    assert_eq!(screenshots.count(), 2);
}

#[laravel::test(app = common::create)]
async fn it_puts_the_images_on_the_queue(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);
    let queue = queue::fake();

    let home = og_image::url([("title", "Home")]).unwrap();
    let _http = client::fake().with("http://site.test/", page(&home, ""));

    app.command("og-image:warm http://site.test/")
        .await
        .assert_successful()
        .assert_error_output_contains("1 queued, 0 already cached, 0 failed.");

    queue.assert_pushed_times::<GenerateImage>(1);
    queue.assert_pushed_where::<GenerateImage>(|job| job.url == home);
    assert_eq!(screenshots.count(), 0);

    // The job draws the image...
    drop(queue);
    GenerateImage { url: home.clone() }.dispatch_sync().await.unwrap();
    assert_eq!(screenshots.count(), 1);
    assert!(og_image::is_image_url_cached(&home).await.unwrap());
}

fn on_a_queue() -> Application {
    common::configure()
        .with_envs([("OG_IMAGE_QUEUE_CONNECTION", "redis"), ("OG_IMAGE_QUEUE", "og-images")])
        .create()
}

#[laravel::test(app = on_a_queue)]
async fn the_jobs_go_on_the_configured_connection_and_queue(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let queue = queue::fake();

    GenerateImage::queue(og_image::url([("title", "Home")]).unwrap())
        .await
        .unwrap();

    queue.assert_pushed_where::<GenerateImage>(|job| job.connection() == "redis" && job.queue() == "og-images");
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_fails_when_an_image_can_not_be_generated(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let tampered = og_image::url([("title", "Home")]).unwrap().replace("Home", "Tampered");
    let _http = client::fake().with("http://site.test/", page(&tampered, ""));

    app.command("og-image:warm http://site.test/ --sync")
        .await
        .assert_failed()
        .assert_error_output_contains("0 generated, 0 already cached, 1 failed.");

    assert_eq!(screenshots.count(), 0);
}

#[laravel::test(app = common::create)]
async fn a_page_that_can_not_be_crawled_is_only_a_warning(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let _screenshots = common::fake_screenshots(&app);

    let _http = client::fake()
        .with("http://site.test/broken", 500)
        .with("http://site.test/", html(r#"<a href="/broken">Broken</a>"#));

    app.command("og-image:warm http://site.test/ --sync")
        .await
        .assert_successful()
        .assert_error_output_contains("Could not crawl http://site.test/broken")
        .assert_error_output_contains("found 0 images");
}

fn debug() -> Application {
    common::configure().with_envs([("OG_IMAGE_DEBUG", "true")]).create()
}

#[laravel::test(app = debug)]
async fn there_is_nothing_to_warm_in_debug_mode(app: Application) {
    let http = client::fake();

    app.command("og-image:warm http://site.test/")
        .await
        .assert_failed()
        .assert_error_output_contains("not cached in debug mode");

    http.assert_nothing_sent();
}
