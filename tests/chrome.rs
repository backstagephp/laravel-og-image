mod common;

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use laravel::http::client;
use laravel::storage;
use laravel::testing::prelude::*;
use og_image::{Chrome, ImageFormat, ScreenshotOptions, Screenshotter};
use serde_json::json;

const WEB_SOCKET_URL: &str = "ws://127.0.0.1:9222/devtools/browser/0c1e5f3a-1b2c-4d5e-8f90-123456789abc";

#[laravel::test(app = common::create)]
async fn it_uses_a_ws_url_of_a_running_chrome_as_is(app: Application) {
    let http = client::fake();

    assert_eq!(
        og_image::browser_web_socket_url(WEB_SOCKET_URL).await.unwrap(),
        WEB_SOCKET_URL
    );

    http.assert_nothing_sent();
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_resolves_the_ws_url_of_a_running_chrome_from_its_http_address(app: Application) {
    let http = client::fake().with(
        "http://127.0.0.1:9222/json/version",
        json!({ "Browser": "HeadlessChrome/141.0.0.0", "webSocketDebuggerUrl": WEB_SOCKET_URL }),
    );

    assert_eq!(
        og_image::browser_web_socket_url("http://127.0.0.1:9222/")
            .await
            .unwrap(),
        WEB_SOCKET_URL
    );

    http.assert_sent(|request| request.url() == "http://127.0.0.1:9222/json/version");
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_fails_when_the_http_address_does_not_give_a_ws_url(app: Application) {
    let _http = client::fake().with("*", json!({ "Browser": "HeadlessChrome/141.0.0.0" }));

    let error = og_image::browser_web_socket_url("http://127.0.0.1:9222")
        .await
        .unwrap_err();

    assert!(error.to_string().contains("No webSocketDebuggerUrl"), "{error}");
    drop(app);
}

fn options(format: ImageFormat) -> ScreenshotOptions {
    ScreenshotOptions {
        width: 1200,
        height: 630,
        format,
        quality: format.is_lossy().then_some(90),
    }
}

fn chrome(binary: &str) -> Chrome {
    Chrome {
        url: None,
        path: binary.to_owned(),
        flags: std::env::var("CHROME_FLAGS")
            .map(|flags| flags.split_whitespace().map(ToOwned::to_owned).collect())
            .unwrap_or_default(),
    }
}

#[laravel::test(app = common::create)]
async fn it_draws_the_image_in_the_configured_format(app: Application) {
    let Some(binary) = common::chrome_binary() else {
        eprintln!("No Chrome/Chromium binary available: skipped");
        return;
    };

    for (format, magic) in [
        (ImageFormat::Png, b"\x89PNG".as_slice()),
        (ImageFormat::Jpeg, b"\xFF\xD8\xFF".as_slice()),
        (ImageFormat::Webp, b"RIFF".as_slice()),
    ] {
        let image = chrome(&binary)
            .screenshot("<h1>title</h1>", options(format))
            .await
            .unwrap();

        assert!(image.starts_with(magic), "{format:?}");
    }
    drop(app);
}

#[laravel::test(app = common::create)]
async fn it_falls_back_to_launching_chrome_when_the_running_chrome_can_not_be_reached(app: Application) {
    let Some(binary) = common::chrome_binary() else {
        eprintln!("No Chrome/Chromium binary available: skipped");
        return;
    };

    // Nothing listens on port 1, so connecting fails right away...
    for url in ["http://127.0.0.1:1", "ws://127.0.0.1:1/devtools/browser/0c1e5f3a"] {
        let chrome = Chrome {
            url: Some(url.to_owned()),
            ..chrome(&binary)
        };

        let image = chrome
            .screenshot("<h1>title</h1>", options(ImageFormat::Png))
            .await
            .unwrap();
        assert!(image.starts_with(b"\x89PNG"));
    }
    drop(app);
}

#[laravel::test(app = common::create)]
async fn a_failing_launch_is_an_error(app: Application) {
    let chrome = Chrome {
        url: None,
        path: "/nonexistent/chrome".to_owned(),
        flags: Vec::new(),
    };

    assert!(
        chrome
            .screenshot("<h1>title</h1>", options(ImageFormat::Png))
            .await
            .is_err()
    );
    drop(app);
}

struct RunningChrome {
    process: Child,
    user_data_dir: std::path::PathBuf,
    url: String,
}

impl Drop for RunningChrome {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.user_data_dir);
    }
}

fn start_chrome(binary: &str) -> RunningChrome {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let user_data_dir = std::env::temp_dir().join(format!("og-image-test-chrome-{port}"));

    let process = Command::new(binary)
        .args([
            "--headless".to_owned(),
            "--remote-debugging-address=127.0.0.1".to_owned(),
            format!("--remote-debugging-port={port}"),
            "--remote-allow-origins=http://127.0.0.1".to_owned(),
            format!("--user-data-dir={}", user_data_dir.display()),
            "--no-first-run".to_owned(),
            "--no-default-browser-check".to_owned(),
        ])
        .args(chrome(binary).flags)
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    RunningChrome {
        process,
        user_data_dir,
        url: format!("http://127.0.0.1:{port}"),
    }
}

async fn tabs(url: &str) -> usize {
    let tabs: Vec<serde_json::Value> = client::get(format!("{url}/json/list")).await.unwrap().json().unwrap();

    tabs.iter().filter(|tab| tab["type"] == "page").count()
}

fn running_chrome() -> Application {
    common::configure().create()
}

#[laravel::test(app = running_chrome)]
async fn it_draws_images_in_a_running_chrome_and_keeps_it_running(app: Application) {
    let Some(binary) = common::chrome_binary() else {
        eprintln!("No Chrome/Chromium binary available: skipped");
        return;
    };

    let _disk = storage::fake("public").unwrap();
    let mut running = start_chrome(&binary);

    // Wait for Chrome to listen...
    let mut listening = false;
    for _ in 0..50 {
        if client::get(format!("{}/json/version", running.url))
            .await
            .is_ok_and(|response| response.successful())
        {
            listening = true;
            break;
        }
        laravel::task::sleep(Duration::from_millis(200)).await;
    }
    assert!(listening, "Chrome didn't start");

    let tabs_before = tabs(&running.url).await;

    // A path that can't be launched proves the images are drawn in the running Chrome...
    let chrome = Chrome {
        url: Some(running.url.clone()),
        path: "/nonexistent/chrome".to_owned(),
        flags: Vec::new(),
    };

    let first = chrome
        .screenshot("<h1>first</h1>", options(ImageFormat::Png))
        .await
        .unwrap();
    let second = chrome
        .screenshot("<h1>second</h1>", options(ImageFormat::Png))
        .await
        .unwrap();

    assert!(first.starts_with(b"\x89PNG"));
    assert!(second.starts_with(b"\x89PNG"));
    assert_ne!(first, second);
    assert!(running.process.try_wait().unwrap().is_none(), "Chrome keeps running");

    // Chrome may take a moment to destroy a closed tab...
    let mut tabs_after = 0;
    for _ in 0..20 {
        tabs_after = tabs(&running.url).await;
        if tabs_after == tabs_before {
            break;
        }
        laravel::task::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(tabs_after, tabs_before, "only our tabs are closed");
    drop(app);
}

fn with_chrome() -> Application {
    let envs = common::chrome_binary()
        .map(|binary| common::chrome_envs(&binary))
        .unwrap_or_default();

    common::configure().with_envs(envs).create()
}

#[laravel::test(app = with_chrome)]
async fn it_serves_a_real_image_for_a_signed_url(app: Application) {
    if common::chrome_binary().is_none() {
        eprintln!("No Chrome/Chromium binary available: skipped");
        return;
    }

    let disk = storage::fake("public").unwrap();
    let url = og_image::url([("title", "title"), ("subtitle", "subtitle")]).unwrap();

    app.get(&url)
        .await
        .assert_ok()
        .assert_header("content-type", "image/jpeg");

    let signature = og_image::signature([("title", "title"), ("subtitle", "subtitle")]).unwrap();
    let image = disk.get(&format!("og-images/images/{signature}.jpg")).await.unwrap();
    assert!(image.starts_with(b"\xFF\xD8\xFF"));
}
