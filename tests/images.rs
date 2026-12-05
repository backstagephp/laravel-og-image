mod common;

use laravel::storage;
use laravel::testing::prelude::*;
use og_image::{ImageFormat, OgImageConfig};

#[laravel::test(app = common::create)]
async fn the_url_is_signed_and_ends_in_the_extension(app: Application) {
    let url = og_image::url([("title", "Backstage"), ("subtitle", "Hello")]).unwrap();

    assert!(url.starts_with("http://localhost/og-image.jpg?"), "{url}");
    assert!(url.contains("signature="), "{url}");
    assert!(og_image::is_image_url(&url));
    assert!(og_image::is_signed_image_url(&url));
    drop(app);
}

#[laravel::test(app = common::create)]
async fn the_same_parameters_give_the_same_url_in_any_order(app: Application) {
    let a = og_image::url([("title", "Backstage"), ("subtitle", "Hello")]).unwrap();
    let b = og_image::url([("subtitle", "Hello"), ("title", "Backstage")]).unwrap();

    assert_eq!(a, b);
    assert_eq!(
        og_image::signature([("title", "Backstage")]).unwrap(),
        og_image::signature([("title", "Backstage")]).unwrap()
    );
    assert_ne!(
        og_image::signature([("title", "Backstage")]).unwrap(),
        og_image::signature([("title", "Other")]).unwrap()
    );
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_serves_the_image_of_a_signed_url_and_caches_it(app: Application) {
    let disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let url = og_image::url([("title", "Hello"), ("subtitle", "World")]).unwrap();

    app.get(&url)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg")
        .assert_header_contains("cache-control", "no-store")
        .assert_see("Hello")
        .assert_see("World");

    app.get(&url).await.assert_ok();

    assert_eq!(screenshots.count(), 1, "the second visit is served from the cache");

    let signature = og_image::signature([("title", "Hello"), ("subtitle", "World")]).unwrap();
    disk.assert_exists(&format!("og-images/images/{signature}.jpg")).await;
}

#[laravel::test(app = common::create)]
async fn it_forbids_unsigned_and_tampered_requests_outside_local(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    app.get("/og-image.jpg?title=Hello").await.assert_forbidden();

    let tampered = og_image::url([("title", "Hello")]).unwrap().replace("Hello", "Bye");
    app.get(&tampered).await.assert_forbidden();

    assert_eq!(screenshots.count(), 0);
}

fn local() -> Application {
    common::configure().with_envs([("APP_ENV", "local")]).create()
}

#[laravel::test(app = local)]
async fn it_renders_unsigned_requests_in_local_development(app: Application) {
    let disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    app.get("/og-image.jpg?title=Hello")
        .await
        .assert_ok()
        .assert_see("Hello");

    // Cached under a stable name derived from the parameters...
    let name = og_image::image_name(&[("title".to_owned(), "Hello".to_owned())]);
    disk.assert_exists(&format!("og-images/images/{name}.jpg")).await;

    app.get("/og-image.jpg?title=Hello").await.assert_ok();
    assert_eq!(screenshots.count(), 1);

    // ...and the HTML of an image can be previewed...
    app.get("/og-image/preview?title=Preview")
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/html")
        .assert_see("Preview");
}

#[laravel::test(app = common::create)]
async fn the_preview_only_exists_in_local_development(app: Application) {
    app.get("/og-image/preview?title=Preview").await.assert_not_found();
}

#[laravel::test]
async fn the_name_of_an_unsigned_image_is_stable_and_ignores_the_order() {
    let a = og_image::image_name(&[
        ("title".to_owned(), "title".to_owned()),
        ("subtitle".to_owned(), "sub".to_owned()),
    ]);
    let b = og_image::image_name(&[
        ("subtitle".to_owned(), "sub".to_owned()),
        ("title".to_owned(), "title".to_owned()),
    ]);

    assert_eq!(a, b);
    assert_eq!(a.len(), 64);
    assert_eq!(
        og_image::image_name(&[("signature".to_owned(), "abc".to_owned())]),
        "abc"
    );
}

#[laravel::test]
async fn the_screenshot_takes_the_format_of_the_extension() {
    for (extension, format, mime_type) in [
        ("png", ImageFormat::Png, "image/png"),
        ("jpg", ImageFormat::Jpeg, "image/jpeg"),
        ("jpeg", ImageFormat::Jpeg, "image/jpeg"),
        ("JPG", ImageFormat::Jpeg, "image/jpeg"),
        ("webp", ImageFormat::Webp, "image/webp"),
    ] {
        let config = OgImageConfig {
            extension: extension.to_owned(),
            ..OgImageConfig::default()
        };

        assert_eq!(config.format(), format);
        assert_eq!(config.format().mime_type(), mime_type);
        assert_eq!(config.screenshot_options().format, format);
    }
}

#[laravel::test]
async fn only_lossy_formats_take_a_quality() {
    let jpg = OgImageConfig {
        extension: "jpg".to_owned(),
        quality: 75,
        ..OgImageConfig::default()
    };
    let png = OgImageConfig {
        extension: "png".to_owned(),
        ..jpg.clone()
    };

    assert_eq!(jpg.screenshot_options().quality, Some(75));
    assert_eq!(png.screenshot_options().quality, None);
    assert_eq!(
        (jpg.screenshot_options().width, jpg.screenshot_options().height),
        (1200, 630)
    );
}

fn png() -> Application {
    common::configure().with_envs([("OG_IMAGE_EXTENSION", "png")]).create()
}

#[laravel::test(app = png)]
async fn the_route_follows_the_extension(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let url = og_image::url([("title", "Hello")]).unwrap();
    assert!(url.starts_with("http://localhost/og-image.png?"), "{url}");

    app.get(&url)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png");

    assert_eq!(screenshots.options.lock().unwrap()[0].format, ImageFormat::Png);
}

#[laravel::test(app = common::create)]
async fn it_generates_the_image_of_a_signed_url_once(app: Application) {
    let disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let url = og_image::url([("title", "Hello")]).unwrap();

    assert!(og_image::create_image_from_url(&url).await.unwrap());
    assert!(!og_image::create_image_from_url(&url).await.unwrap());
    assert!(og_image::is_image_url_cached(&url).await.unwrap());
    assert_eq!(screenshots.count(), 1);

    // The image is the one a visit to the URL gets, cached under its signature...
    let signature = og_image::signature([("title", "Hello")]).unwrap();
    let image = disk.get(&format!("og-images/images/{signature}.jpg")).await.unwrap();
    assert!(String::from_utf8_lossy(&image).contains("Hello"));
}

#[laravel::test(app = common::create)]
async fn it_refuses_an_image_url_without_a_valid_signature(app: Application) {
    let _disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let signed = og_image::url([("title", "Hello")]).unwrap();

    for url in [
        "http://localhost/og-image.jpg?title=Hello".to_owned(),
        signed.replace("Hello", "Bye"),
        format!("{signed}&title=Bye"),
        "https://example.com/images/share.png".to_owned(),
    ] {
        assert!(!og_image::is_signed_image_url(&url), "{url}");

        let error = og_image::create_image_from_url(&url).await.unwrap_err();
        assert!(error.to_string().contains("Not a validly signed image URL"));
    }

    assert_eq!(screenshots.count(), 0);
}

#[laravel::test(app = common::create)]
async fn it_knows_the_image_urls_of_this_application(app: Application) {
    assert!(og_image::is_image_url(&og_image::url([("title", "Hello")]).unwrap()));
    assert!(og_image::is_image_url("https://example.com/og-image.jpg?title=Hello"));
    assert!(!og_image::is_image_url("https://example.com/images/share.png"));
    assert!(!og_image::is_image_url("not a url"));
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_creates_an_image_from_parameters_and_returns_its_url(app: Application) {
    let disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let parameters = og_image::params([("title", "title"), ("description", "description")]);
    let url = og_image::create_image_from_params(parameters.clone()).await.unwrap();
    let signature = og_image::signature(parameters.clone()).unwrap();

    assert!(url.ends_with(&format!("og-images/images/{signature}.jpg")), "{url}");
    disk.assert_exists(&format!("og-images/images/{signature}.jpg")).await;

    let image = og_image::image_from_params(parameters).await.unwrap();
    assert!(String::from_utf8_lossy(&image).contains("title"));
    assert_eq!(screenshots.count(), 1);
}

#[laravel::test(app = common::create)]
async fn the_view_parameter_picks_another_template(app: Application) {
    let custom = og_image::render_html(&og_image::params([("title", "Hi"), ("view", "test::custom")])).unwrap();
    assert!(custom.contains("<h1>Custom: Hi</h1>"), "{custom}");

    let missing = og_image::render_html(&og_image::params([("title", "Hi"), ("view", "test::missing")])).unwrap();
    assert!(missing.contains("cdn.tailwindcss.com"), "the package's template");
    drop(app);
}

#[laravel::test(app = common::create)]
async fn the_template_shows_the_first_part_of_the_title(app: Application) {
    let html = og_image::render_html(&og_image::params([
        ("title", "Backstage - The CMS"),
        ("subtitle", "Sub"),
    ]))
    .unwrap();

    assert!(html.contains(">Backstage</h1>"), "{html}");
    assert!(html.contains("Sub"));
    assert!(!html.contains("Read more"), "no button without a button parameter");
    drop(app);
}

fn debug() -> Application {
    common::configure().with_envs([("OG_IMAGE_DEBUG", "true")]).create()
}

#[laravel::test(app = debug)]
async fn debug_mode_draws_every_time_and_stores_nothing(app: Application) {
    let disk = storage::fake("public").unwrap();
    let screenshots = common::fake_screenshots(&app);

    let url = og_image::url([("title", "Hello")]).unwrap();

    app.get(&url).await.assert_ok().assert_see("Hello");
    app.get(&url).await.assert_ok();

    assert_eq!(screenshots.count(), 2);
    assert!(!disk.directory_exists("og-images").await.unwrap());
    assert!(
        og_image::create_image_from_params(og_image::params([("title", "Hello")]))
            .await
            .is_err()
    );
}

#[laravel::test(app = common::create)]
async fn the_cache_can_be_cleared(app: Application) {
    let disk = storage::fake("public").unwrap();
    let _screenshots = common::fake_screenshots(&app);

    let url = og_image::url([("title", "Hello")]).unwrap();
    og_image::create_image_from_url(&url).await.unwrap();
    assert!(og_image::is_image_url_cached(&url).await.unwrap());

    app.command("og-image:clear-cache")
        .await
        .assert_successful()
        .assert_error_output_contains("All done");

    assert!(!disk.directory_exists("og-images").await.unwrap());
    assert!(!og_image::is_image_url_cached(&url).await.unwrap());
}
