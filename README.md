# Generate Dynamic Open Graph Images in Laravel for Rust

[![Tests](https://github.com/backstagephp/laravel-og-image/actions/workflows/run-tests.yml/badge.svg?branch=main)](https://github.com/backstagephp/laravel-og-image/actions/workflows/run-tests.yml)

This package for [Laravel for Rust](https://laravel.com/rust/docs) generates the Open Graph images of your pages from a single HTML template. Headless Chrome draws the template, and the package caches every image on a storage disk. The default template uses the Tailwind CDN, so designing a dynamic Open Graph image is as easy as writing HTML.

You put the image's URL in the head of your page. The first time someone requests it, the package draws the image and caches it.

> [!NOTE]
> This package used to be a PHP package for Laravel. It's now written in Rust, for Laravel for Rust. The PHP versions (v1.x) stay available on Packagist as `backstage/laravel-og-image`.

-   [Requirements](#requirements)
-   [Installation](#installation)
-   [Usage](#usage)
    -   [Passing extra parameters](#passing-extra-parameters)
    -   [Generating an image in your own code](#generating-an-image-in-your-own-code)
    -   [Clearing cached images](#clearing-cached-images)
    -   [Generating all images in advance](#generating-all-images-in-advance)
    -   [Using a running Chrome (faster)](#using-a-running-chrome-faster)
-   [Testing](#testing)
-   [Changelog](#changelog)
-   [License](#license)

## Requirements

-   Rust 1.99+
-   Laravel for Rust 0.2+
-   Google Chrome or Chromium

## Installation

First install Google Chrome or Chromium. The package uses it as a headless browser.

### On macOS

```bash
# Google Chrome
brew install --cask google-chrome
sudo xattr -rd com.apple.quarantine /Applications/Google\ Chrome.app # Remove quarantine macOS protection mechanism

# Chromium
brew install chromium
sudo xattr -rd com.apple.quarantine /Applications/Chromium.app # Remove quarantine macOS protection mechanism
```

### On Debian/Ubuntu

```bash
sudo apt-get update
sudo apt-get install chromium
```

### On Windows

Download and install [Google Chrome](https://google.com/chrome) or [Chromium](https://chromium.woolyss.com/download/).

### Point the package to Chrome

The package launches `chromium` by default. If the binary has another name or lives somewhere else, set `CHROME_PATH` in your `.env`:

```dotenv
CHROME_PATH=/usr/bin/chromium-browser
```

```bash
# macOS or Debian/Ubuntu
which chrome # probably /Applications/Google\ Chrome.app/Contents/MacOS/Google\ Chrome
which chromium # probably /opt/homebrew/bin/chromium
which chromium-browser # Debian/Ubuntu

# Windows
where chrome # probably C:\Program Files\Google\Chrome\Application\chrome.exe
```

### Install the package

Add the crate to your application:

```bash
cargo add laravel-og-image
```

Then register its service provider in `src/app.rs`:

```rust
use laravel::Application;

Application::configure()
    .with_providers(|providers| {
        providers.add(og_image::OgImageServiceProvider);
    })
```

This registers the image route, the template, the template functions and the `og-image:*` commands.

### Configuration

Every setting has an environment variable. These are the defaults:

```dotenv
OG_IMAGE_DEBUG=false        # true: draw every image again on each request, without caching (for developing a template)
OG_IMAGE_EXTENSION=jpg      # jpg, png or webp
OG_IMAGE_QUALITY=90         # 0-100, for jpg and webp
OG_IMAGE_WIDTH=1200
OG_IMAGE_HEIGHT=630

CHROME_URL=                 # a running Chrome to draw in, see below
CHROME_PATH=chromium        # the Chrome to launch otherwise
CHROME_FLAGS=               # extra flags for a launched Chrome, e.g. "--no-sandbox --disable-dev-shm-usage"

OG_IMAGE_QUEUE_CONNECTION=  # where og-image:warm puts its jobs (default: your default connection)
OG_IMAGE_QUEUE=             # (default: the connection's default queue)

OG_IMAGE_DISK=public        # the storage disk the images are cached on
OG_IMAGE_PATH=og-images     # the directory on that disk
```

You can also change the settings in code, in `with_config` in `src/app.rs`. For example, the `metatags` setting maps Open Graph properties to the parameters of an image. By default `og:title`, `og:description`, `og:type` and `og:url` come from the `title`, `description`, `type` and `url` parameters:

```rust
use og_image::OgImageConfig;

Application::configure()
    .with_config(|config, _| {
        let og_image = config.section_mut::<OgImageConfig>();

        og_image.extension = "png".to_owned();
        og_image.metatags.push(("og:site_name".to_owned(), "site".to_owned()));
    })
```

### Customize the template

The package draws its template, `og_image::template`. To change it, copy [`resources/views/template.html`](resources/views/template.html) to `resources/views/vendor/og_image/template.html` in your application. Laravel uses your copy instead. Templates are [MiniJinja](https://laravel.com/rust/docs/templates), and every parameter of an image is a variable in its template.

## Usage

Put the image in the head of your page from its handler, with [`head::merge`](https://laravel.com/rust/docs/head):

```rust
use laravel::head;
use laravel::prelude::*;
use laravel::view::View;

pub async fn show() -> laravel::Result<View> {
    head::merge(og_image::head([("title", "Backstage"), ("subtitle", "Smart websites")])?);

    Ok(view("posts.show", ()))
}
```

This adds `og:image` (with its type, width and height), a large Twitter card with the same image, and `og:title` from the `title` parameter. Your layout renders them with `{{ head() }}`.

You can also add the tags in a template instead, with the `og_image_tags` function:

```html
<head>
    {{ og_image_tags(title="Backstage", subtitle="Smart websites") }}
</head>
```

To draw an image with another view than the package's template, pass its name in the `view` parameter:

```html
{{ og_image_tags(title="Backstage", view="og.post") }}
```

If you only need the image's URL, use `og_image::url` in Rust or `og_image_url` in a template:

```rust
let url = og_image::url([("title", "Backstage"), ("subtitle", "…")])?;
```

```html
<meta property="og:image" content="{{ og_image_url(title="Backstage") }}">
```

The URL is signed with your `APP_KEY`, so nobody can make your server draw images with other parameters. The image route is `/og-image.jpg` (it follows `OG_IMAGE_EXTENSION`), because some crawlers want to see the extension in an image URL. The same parameters always give the same URL, in any order.

When you share the page on any platform, the image is generated, cached and shown in your post. The default template looks like this:

![Default template](docs/og-image-template.jpeg)

### Passing extra parameters

Want a button with a text of its own? Pass any parameter you like, and use it in your template:

```rust
og_image::head([("title", "Backstage"), ("subtitle", "…"), ("button", "Read more")])?
```

```html
{{ og_image_tags(title="Backstage", subtitle="…", button="Read more") }}
```

The default template shows the `button` parameter. In your own template, it's the `{{ button }}` variable.

### Previewing the template

While you work on the template, set `APP_ENV=local`. The image route then draws images whatever their signature, so you can change the parameters in the address bar, and `/og-image/preview?title=…` shows the HTML of an image. Set `OG_IMAGE_DEBUG=true` to draw an image again on every request.

### Generating an image in your own code

To generate an image without a request, for example in your own handler or job:

```rust
// Draws and caches the image when needed, and returns its URL on the disk...
let url = og_image::create_image_from_params(og_image::params([("title", "Backstage")])).await?;

// ...or returns the image itself.
let image: Vec<u8> = og_image::image_from_params(og_image::params([("title", "Backstage")])).await?;
```

### Clearing cached images

All generated images are cached. To remove them, run:

```bash
laravel og-image:clear-cache
```

### Generating all images in advance

An image is generated the first time its URL is requested, which takes a few seconds. That first request often comes from a crawler (Facebook, LinkedIn, WhatsApp…) that doesn't wait that long and shows the link without an image. To prevent that, generate the images of all pages in advance:

```bash
laravel og-image:warm
```

This crawls your site, starting at `APP_URL` (or the URL you pass), and collects the `og:image` and `twitter:image` URLs of its pages that point to this package. For every image that isn't cached yet, it puts a `GenerateImage` job on the queue, so the command finishes as soon as the crawl is done and your queue workers draw the images. Images that are cached already are skipped, and dispatches for the same image supersede each other, so an image isn't drawn twice.

```bash
laravel og-image:warm https://example.com --concurrency=10 --limit=500
```

To generate the images right away in the command itself instead, for example when you don't run a queue worker, pass `--sync`:

```bash
laravel og-image:warm --sync
```

Choose the queue connection and queue of the jobs in your `.env` (by default your app's default connection and queue):

```dotenv
OG_IMAGE_QUEUE_CONNECTION=redis
OG_IMAGE_QUEUE=og-images
```

- It crawls the pages of the site only (not the images, videos or scripts they link to), and ignores `robots.txt`, as it's your own site.
- A page that can't be crawled, like a broken link, is reported as a warning. Only an image URL with an invalid signature (or, with `--sync`, an image that can't be generated) makes the command fail. So you can run it after every deploy, for example right after clearing the cache.
- The images are generated by your queue workers or the command, not through the web server, so they don't tie up your web server. Both have to run with the same `APP_KEY` as the site, to check the signatures of the image URLs.
- The jobs are [debounced](https://laravel.com/rust/docs/queues#debounced-jobs) per URL, which keeps its state in your default cache store. Use a shared store, such as `database` or `redis`, when you run more than one worker.

### Using a running Chrome (faster)

By default a new Chrome is launched for every image and closed again afterwards. Starting Chrome is a large part of the time it takes to generate an image, especially on a small server. Instead, you can keep one Chrome running as a service and let the package connect to it, so only a tab is opened and closed per image. Assets like fonts are then also cached between images.

Point the package to the DevTools address of the running Chrome in your `.env`:

```dotenv
CHROME_URL=http://127.0.0.1:9222
```

A `ws://127.0.0.1:9222/devtools/browser/...` URL works too, but that URL changes every time Chrome starts, so the `http://` address is easier. When the running Chrome can't be reached, the error is reported and the package falls back to launching Chrome from `CHROME_PATH`, so images keep working when the service is down.

Chrome has to be started with `--remote-allow-origins=http://127.0.0.1`, otherwise it refuses the connection. `CHROME_FLAGS` only applies when the package launches Chrome itself; for a running Chrome, pass the flags on its command line.

For example with systemd (`/etc/systemd/system/chrome-og-image.service`, then `systemctl enable --now chrome-og-image`):

```ini
[Unit]
Description=Headless Chrome for Open Graph images
After=network.target

[Service]
User=www-data
ExecStart=/usr/bin/chromium --headless --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222 --remote-allow-origins=http://127.0.0.1 --user-data-dir=/tmp/chrome-og-image --no-first-run --no-default-browser-check --hide-scrollbars --mute-audio --disable-dev-shm-usage --use-angle=swiftshader about:blank
PrivateTmp=true
Restart=always
RestartSec=2

[Install]
WantedBy=multi-user.target
```

Or with Supervisor:

```ini
[program:chrome-og-image]
command=/usr/bin/chromium --headless --remote-debugging-address=127.0.0.1 --remote-debugging-port=9222 --remote-allow-origins=http://127.0.0.1 --user-data-dir=/tmp/chrome-og-image --no-first-run --no-default-browser-check --hide-scrollbars --mute-audio --disable-dev-shm-usage --use-angle=swiftshader about:blank
user=www-data
autostart=true
autorestart=true
stopasgroup=true
killasgroup=true
```

> [!WARNING]
> Only bind the DevTools port to `127.0.0.1` and never expose it (or use `--remote-allow-origins=*`): anyone who can reach it has full control of the browser, and can for example open internal URLs, read local files and run JavaScript.

[chrome-headless-shell](https://developer.chrome.com/blog/chrome-headless-shell) (from Chrome for Testing, e.g. `npx @puppeteer/browsers install chrome-headless-shell@stable`) starts faster and uses less memory than the full Chrome, which makes it a good fit both for the service and for `CHROME_PATH`.

## Testing

In your application's tests, you usually don't want to launch Chrome. Swap the package's `Screenshotter` for a fake of your own:

```rust
use std::sync::Arc;

use og_image::{BoxFuture, ScreenshotOptions, Screenshotter};

struct FakeScreenshotter;

impl Screenshotter for FakeScreenshotter {
    fn screenshot<'a>(&'a self, html: &'a str, _: ScreenshotOptions) -> BoxFuture<'a, laravel::Result<Vec<u8>>> {
        Box::pin(async move { Ok(html.as_bytes().to_vec()) })
    }
}

#[laravel::test]
async fn the_post_has_an_image(app: Application) {
    app.swap_as(Arc::new(FakeScreenshotter) as Arc<dyn Screenshotter>);

    // ...
}
```

To run the package's own tests:

```bash
cargo test
```

The tests that need Chrome launch `CHROME_PATH` (or `chromium`), and are skipped when it isn't installed. When you run them as root, for example in a container, pass `CHROME_FLAGS=--no-sandbox`.

## Changelog

Please see [CHANGELOG](CHANGELOG.md) for more information on what has changed recently.

## Contributing

Please see [CONTRIBUTING](https://github.com/backstagephp/.github/blob/main/CONTRIBUTING.md) for details.

## Security Vulnerabilities

Please review [our security policy](../../security/policy) on how to report security vulnerabilities.

## Credits

-   [Bas van Dinther](https://github.com/baspa)
-   [Mark van Eijk](https://github.com/markvaneijk)
-   [All Contributors](../../contributors)

## License

The MIT License (MIT). Please see [License File](LICENSE.md) for more information.
