//! Drawing HTML as an image with headless Chrome.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chromiumoxide::browser::{Browser, BrowserConfig};
use chromiumoxide::cdp::browser_protocol::emulation::SetDeviceMetricsOverrideParams;
use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat;
use chromiumoxide::cdp::browser_protocol::target::CreateTargetParams;
use chromiumoxide::cdp::js_protocol::runtime::EvaluateParams;
use chromiumoxide::page::ScreenshotParams;
use chromiumoxide::{Handler, Page};
use futures::StreamExt;
use futures::future::BoxFuture;
use laravel::http::client;
use laravel::prelude::*;

use crate::config::{ImageFormat, OgImageConfig, ScreenshotOptions};

/// How long a page may take to load its HTML, images and fonts.
const LOAD_TIMEOUT: Duration = Duration::from_secs(10);

/// Waits until all images and fonts of the page have loaded. Taken from
/// <https://github.com/svycal/og-image/blob/main/priv/js/take-screenshot.js>, see
/// <https://github.blog/2021-06-22-framework-building-open-graph-images/#some-performance-gotchas>.
const WAIT_FOR_ASSETS: &str = r"(async () => {
    const images = Array.from(document.querySelectorAll('img'));

    await Promise.all([
        document.fonts.ready,
        ...images.map((img) => {
            // The image has finished loading already: did it work?
            if (img.complete) {
                if (img.naturalHeight !== 0) return;

                throw new Error('Image failed to load');
            }

            return new Promise((resolve, reject) => {
                img.addEventListener('load', resolve);
                img.addEventListener('error', reject);
            });
        }),
    ]);
})()";

/// Draws HTML as an image. The package draws with [`Chrome`]; bind another implementation as
/// `dyn Screenshotter` to draw differently, or to fake drawing in tests.
pub trait Screenshotter: Send + Sync {
    /// The image of the HTML.
    fn screenshot<'a>(&'a self, html: &'a str, options: ScreenshotOptions) -> BoxFuture<'a, laravel::Result<Vec<u8>>>;
}

/// Draws images in headless Chrome: in the running Chrome at `url` when it's set and can be
/// reached, so only a tab is opened per image, and otherwise in a Chrome launched for the image.
#[derive(Debug, Clone)]
pub struct Chrome {
    /// The DevTools address of a running Chrome.
    pub url: Option<String>,
    /// The binary to launch.
    pub path: String,
    /// Extra flags for a launched Chrome.
    pub flags: Vec<String>,
}

impl Chrome {
    /// The Chrome the configuration describes.
    #[must_use]
    pub fn from_config(config: &OgImageConfig) -> Self {
        Self {
            url: config.chrome_url.clone().filter(|url| !url.trim().is_empty()),
            path: config.chrome_path.clone(),
            flags: config.chrome_flags.clone(),
        }
    }

    async fn browser(&self, options: ScreenshotOptions) -> laravel::Result<Session> {
        if let Some(url) = &self.url {
            match self.connect(url).await {
                Ok(session) => return Ok(session),
                // A Chrome service that's down is reported, but never breaks the images...
                Err(error) => laravel::report(error),
            }
        }

        self.launch(options).await
    }

    /// Connect to the running Chrome at `url`.
    async fn connect(&self, url: &str) -> laravel::Result<Session> {
        let web_socket_url = browser_web_socket_url(url).await?;
        let (browser, handler) = Browser::connect(web_socket_url)
            .await
            .with_context(|| format!("Could not connect to Chrome at {url}"))?;

        Ok(Session::new(browser, handler, None))
    }

    /// Launch a Chrome for a single image; it's closed again afterwards.
    async fn launch(&self, options: ScreenshotOptions) -> laravel::Result<Session> {
        // A directory of its own, so Chrome processes running at the same time don't share a
        // profile...
        let user_data_dir = std::env::temp_dir().join(format!("og-image-chrome-{}", unique_id()));

        let mut config = BrowserConfig::builder()
            .chrome_executable(&self.path)
            .user_data_dir(&user_data_dir)
            .window_size(options.width, options.height)
            .viewport(None);

        // chromiumoxide adds the dashes of a flag itself...
        for flag in &self.flags {
            let flag = flag.trim().trim_start_matches('-');

            config = match flag.split_once('=') {
                Some((key, value)) => config.arg((key, value)),
                None if !flag.is_empty() => config.arg(flag),
                None => config,
            };
        }

        let config = config
            .build()
            .map_err(|error| laravel::Error::msg(format!("Invalid Chrome configuration: {error}")))?;

        let (browser, handler) = Browser::launch(config)
            .await
            .with_context(|| format!("Could not launch Chrome from `{}`", self.path))?;

        Ok(Session::new(browser, handler, Some(user_data_dir)))
    }
}

impl Screenshotter for Chrome {
    fn screenshot<'a>(&'a self, html: &'a str, options: ScreenshotOptions) -> BoxFuture<'a, laravel::Result<Vec<u8>>> {
        Box::pin(async move {
            let mut session = self.browser(options).await?;

            // Clean up also when the screenshot failed...
            let result = session.screenshot(html, options).await;
            session.release().await;

            result
        })
    }
}

/// A browser to take one screenshot in.
struct Session {
    browser: Browser,
    handler: tokio::task::JoinHandle<()>,
    page: Option<Page>,
    /// The profile of a Chrome we launched; `None` for a running Chrome we connected to.
    launched: Option<PathBuf>,
}

impl Session {
    fn new(browser: Browser, mut handler: Handler, launched: Option<PathBuf>) -> Self {
        // The handler drives the connection, so it runs as long as the browser is used...
        let handler = laravel::task::spawn(async move {
            while let Some(event) = handler.next().await {
                if event.is_err() {
                    break;
                }
            }
        });

        Self {
            browser,
            handler,
            page: None,
            launched,
        }
    }

    async fn screenshot(&mut self, html: &str, options: ScreenshotOptions) -> laravel::Result<Vec<u8>> {
        let page = self.browser.new_page(CreateTargetParams::new("about:blank")).await?;
        let page = &*self.page.insert(page);

        page.execute(SetDeviceMetricsOverrideParams::new(
            i64::from(options.width),
            i64::from(options.height),
            1.0,
            false,
        ))
        .await?;

        laravel::task::timeout(LOAD_TIMEOUT, async {
            page.set_content(html).await?;

            let wait = EvaluateParams::builder()
                .expression(WAIT_FOR_ASSETS)
                .await_promise(true)
                .build()
                .map_err(laravel::Error::msg)?;
            page.evaluate_expression(wait).await?;

            Ok::<(), laravel::Error>(())
        })
        .await
        .map_err(|_| laravel::Error::msg("The page took too long to load"))??;

        let mut params = ScreenshotParams::builder().format(match options.format {
            ImageFormat::Jpeg => CaptureScreenshotFormat::Jpeg,
            ImageFormat::Png => CaptureScreenshotFormat::Png,
            ImageFormat::Webp => CaptureScreenshotFormat::Webp,
        });
        if let Some(quality) = options.quality {
            params = params.quality(i64::from(quality));
        }

        Ok(page.screenshot(params.build()).await?)
    }

    /// A Chrome we launched is closed. A running Chrome we connected to is shared, so only our tab
    /// is closed and the browser keeps running for the next image.
    async fn release(mut self) {
        if let Some(user_data_dir) = self.launched.take() {
            if self.browser.close().await.is_err() {
                let _ = self.browser.kill().await;
            }
            let _ = self.browser.wait().await;
            let _ = std::fs::remove_dir_all(user_data_dir);
        } else if let Some(page) = self.page.take() {
            let _ = page.close().await;
        }

        self.handler.abort();
    }
}

/// The DevTools WebSocket URL of a running Chrome. A `ws://` URL is used as is. For an `http://`
/// address (`http://127.0.0.1:9222`), Chrome is asked for it, as the URL contains an ID that
/// changes every time Chrome starts.
///
/// # Errors
///
/// Fails when Chrome can't be reached, or doesn't give a WebSocket URL.
pub async fn browser_web_socket_url(url: &str) -> laravel::Result<String> {
    let lowercase = url.to_ascii_lowercase();
    if lowercase.starts_with("ws://") || lowercase.starts_with("wss://") {
        return Ok(url.to_owned());
    }

    let version_url = format!("{}/json/version", url.trim_end_matches('/'));
    let version: serde_json::Value = client::get(&version_url)
        .timeout(5.seconds())
        .ensure_successful()
        .await?
        .json()?;

    match version.get("webSocketDebuggerUrl").and_then(serde_json::Value::as_str) {
        Some(web_socket_url) if !web_socket_url.is_empty() => Ok(web_socket_url.to_owned()),
        _ => Err(laravel::Error::msg(format!(
            "No webSocketDebuggerUrl found at {version_url}"
        ))),
    }
}

fn unique_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());

    format!(
        "{}-{nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

/// The `dyn Screenshotter` the package draws with, unless the application binds another.
pub(crate) fn default_screenshotter(config: &OgImageConfig) -> Arc<dyn Screenshotter> {
    Arc::new(Chrome::from_config(config))
}
