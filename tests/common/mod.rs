#![allow(dead_code, reason = "each test file uses some of the helpers")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use og_image::{OgImageServiceProvider, ScreenshotOptions, Screenshotter};

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(OgImageServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("test", "tests/views");
        })
}

pub fn create() -> Application {
    configure().create()
}

/// Chrome isn't what most tests test: this "draws" every image as its HTML, and counts them.
#[derive(Default)]
pub struct FakeScreenshotter {
    pub screenshots: AtomicUsize,
    pub options: Mutex<Vec<ScreenshotOptions>>,
}

impl FakeScreenshotter {
    pub fn count(&self) -> usize {
        self.screenshots.load(Ordering::SeqCst)
    }
}

impl Screenshotter for FakeScreenshotter {
    fn screenshot<'a>(&'a self, html: &'a str, options: ScreenshotOptions) -> BoxFuture<'a, laravel::Result<Vec<u8>>> {
        Box::pin(async move {
            self.screenshots.fetch_add(1, Ordering::SeqCst);
            self.options.lock().unwrap().push(options);

            Ok(html.as_bytes().to_vec())
        })
    }
}

/// Swap the application's Chrome for a [`FakeScreenshotter`].
pub fn fake_screenshots(app: &Application) -> Arc<FakeScreenshotter> {
    let fake = Arc::new(FakeScreenshotter::default());
    app.swap_as(Arc::clone(&fake) as Arc<dyn Screenshotter>);

    fake
}

/// The Chrome binary to test with (`CHROME_PATH`, or `chromium`), when there is one.
pub fn chrome_binary() -> Option<String> {
    let binary = std::env::var("CHROME_PATH").unwrap_or_else(|_| "chromium".to_owned());

    let found = if binary.contains('/') {
        std::path::Path::new(&binary).is_file()
    } else {
        std::env::var_os("PATH")
            .is_some_and(|paths| std::env::split_paths(&paths).any(|path| path.join(&binary).is_file()))
    };

    found.then_some(binary)
}

/// The environment variables that point the package at the Chrome to test with.
pub fn chrome_envs(binary: &str) -> Vec<(String, String)> {
    let mut envs = vec![("CHROME_PATH".to_owned(), binary.to_owned())];

    if let Ok(flags) = std::env::var("CHROME_FLAGS") {
        envs.push(("CHROME_FLAGS".to_owned(), flags));
    }

    envs
}
