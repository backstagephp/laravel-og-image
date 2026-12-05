//! The package's configuration, read from the environment.

use laravel::config::Section;

/// The settings of the package. Every field can be set through an environment variable, and an
/// application may change any of them in `with_config`:
///
/// ```ignore
/// Application::configure().with_config(|config, _| {
///     config.section_mut::<og_image::OgImageConfig>().extension = "png".to_owned();
/// })
/// ```
#[derive(Debug, Clone, Section)]
pub struct OgImageConfig {
    /// Never cache the images: draw every image again on each request (for developing a template).
    #[env("OG_IMAGE_DEBUG", default = false)]
    pub debug: bool,

    /// The image format: `jpg` (or `jpeg`), `png` or `webp`.
    #[env("OG_IMAGE_EXTENSION", default = "jpg")]
    pub extension: String,

    /// The quality of `jpg` and `webp` images, from 0 to 100.
    #[env("OG_IMAGE_QUALITY", default = 90)]
    pub quality: u8,

    /// The width of the images, in pixels.
    #[env("OG_IMAGE_WIDTH", default = 1200)]
    pub width: u32,

    /// The height of the images, in pixels.
    #[env("OG_IMAGE_HEIGHT", default = 630)]
    pub height: u32,

    /// The DevTools address of an already running Chrome to draw the images in, such as
    /// `http://127.0.0.1:9222` (or a `ws://…/devtools/browser/…` URL). It's faster than launching
    /// Chrome for every image. When it can't be reached, the error is reported and Chrome is
    /// launched from `chrome_path` instead.
    #[env("CHROME_URL")]
    pub chrome_url: Option<String>,

    /// The Chrome or Chromium binary to launch.
    #[env("CHROME_PATH", default = "chromium")]
    pub chrome_path: String,

    /// Extra command-line flags for a Chrome the package launches, separated by spaces, such as
    /// `--no-sandbox --disable-dev-shm-usage`. They don't apply to a running Chrome.
    #[env("CHROME_FLAGS", separator = " ")]
    pub chrome_flags: Vec<String>,

    /// The queue connection `og-image:warm` puts its jobs on (the default connection when unset).
    #[env("OG_IMAGE_QUEUE_CONNECTION")]
    pub queue_connection: Option<String>,

    /// The queue `og-image:warm` puts its jobs on (the connection's default queue when unset).
    #[env("OG_IMAGE_QUEUE")]
    pub queue: Option<String>,

    /// The storage disk the images are cached on.
    #[env("OG_IMAGE_DISK", default = "public")]
    pub disk: String,

    /// The directory on the disk the images are cached in.
    #[env("OG_IMAGE_PATH", default = "og-images")]
    pub path: String,

    /// The Open Graph properties the tags add from the image's parameters: `og:title` from the
    /// `title` parameter, and so on.
    #[section(default = default_metatags())]
    pub metatags: Vec<(String, String)>,
}

fn default_metatags() -> Vec<(String, String)> {
    [
        ("og:title", "title"),
        ("og:description", "description"),
        ("og:type", "type"),
        ("og:url", "url"),
    ]
    .into_iter()
    .map(|(property, key)| (property.to_owned(), key.to_owned()))
    .collect()
}

/// The format Chrome takes the screenshot in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// `image/jpeg`, for the `jpg` and `jpeg` extensions.
    Jpeg,
    /// `image/png`.
    Png,
    /// `image/webp`.
    Webp,
}

impl ImageFormat {
    /// The format of an extension: `jpg`/`jpeg` and `webp` as such, anything else as `png`.
    #[must_use]
    pub fn from_extension(extension: &str) -> Self {
        match extension.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Self::Jpeg,
            "webp" => Self::Webp,
            _ => Self::Png,
        }
    }

    /// The format's name, as Chrome knows it: `jpeg`, `png` or `webp`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }

    /// The MIME type, such as `image/jpeg`.
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }

    /// Whether the format is lossy, so it takes a quality.
    #[must_use]
    pub const fn is_lossy(self) -> bool {
        !matches!(self, Self::Png)
    }
}

impl OgImageConfig {
    /// The format of the configured extension.
    #[must_use]
    pub fn format(&self) -> ImageFormat {
        ImageFormat::from_extension(&self.extension)
    }

    /// The options of a screenshot: the size, the format and, for lossy formats only, the
    /// quality.
    #[must_use]
    pub fn screenshot_options(&self) -> ScreenshotOptions {
        let format = self.format();

        ScreenshotOptions {
            width: self.width,
            height: self.height,
            format,
            quality: format.is_lossy().then_some(self.quality.min(100)),
        }
    }
}

/// How to take a screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenshotOptions {
    /// The width of the page, in pixels.
    pub width: u32,
    /// The height of the page, in pixels.
    pub height: u32,
    /// The image format.
    pub format: ImageFormat,
    /// The quality (0-100), for the lossy formats only.
    pub quality: Option<u8>,
}

/// The package's configuration, as the application finalized it.
#[must_use]
pub fn config() -> OgImageConfig {
    laravel::config().section::<OgImageConfig>().clone()
}
