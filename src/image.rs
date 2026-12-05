//! Generating, caching and linking to the images.

use std::collections::BTreeMap;

use laravel::storage::{self, Disk};
use laravel::view::view;
use sha2::{Digest, Sha256};

use crate::chrome::Screenshotter;
use crate::config::config;
use crate::http;

/// The parameters of an image, such as its `title`. Every parameter is passed to the template,
/// and the `view` parameter picks another template than the package's.
///
/// They are kept sorted by name, so the same parameters always give the same URL, and so the
/// same cached image.
pub type Params = BTreeMap<String, String>;

/// Collects parameters, such as `[("title", "Backstage"), ("subtitle", "…")]`.
pub fn params<K, V>(params: impl IntoIterator<Item = (K, V)>) -> Params
where
    K: Into<String>,
    V: ToString,
{
    params
        .into_iter()
        .map(|(name, value)| (name.into(), value.to_string()))
        .collect()
}

/// The query parameters the framework adds to a signed URL, which aren't image parameters.
const RESERVED: [&str; 2] = ["signature", "expires"];

/// The signed URL of the image with these parameters, which puts it in `og:image`.
///
/// The URL ends in the image's extension (`/og-image.jpg?…`), which some crawlers want to see.
///
/// # Errors
///
/// Fails when there's no `APP_KEY` to sign the URL with, or when a parameter is named `signature`
/// or `expires`.
pub fn url<K, V>(parameters: impl IntoIterator<Item = (K, V)>) -> laravel::Result<String>
where
    K: Into<String>,
    V: ToString,
{
    let parameters: Vec<(String, String)> = params(parameters).into_iter().collect();

    laravel::url::signed_route(http::image, parameters)
}

/// The signature of the image with these parameters, which names its cached file.
///
/// # Errors
///
/// Fails as [`url()`] does.
pub fn signature<K, V>(parameters: impl IntoIterator<Item = (K, V)>) -> laravel::Result<String>
where
    K: Into<String>,
    V: ToString,
{
    let url = url(parameters)?;

    query(&url)
        .into_iter()
        .find_map(|(name, value)| (name == "signature").then_some(value))
        .ok_or_else(|| laravel::Error::msg("The image URL has no signature"))
}

/// The disk the images are cached on.
///
/// # Errors
///
/// Fails when the configured disk doesn't exist.
pub fn disk() -> laravel::Result<Disk> {
    storage::disk(&config().disk)
}

/// The path of a directory in the cache, such as `og-images/images`.
#[must_use]
pub fn storage_path(folder: Option<&str>) -> String {
    let root = config().path.trim_end_matches('/').to_owned();

    match folder {
        Some(folder) => format!("{root}/{folder}"),
        None => root,
    }
}

/// The path on the disk of the cached image with this name (the signature, mostly).
#[must_use]
pub fn image_path(name: &str) -> String {
    format!("{}/{name}.{}", storage_path(Some("images")), config().extension)
}

/// Whether the image with this name is cached. In debug mode, nothing is.
///
/// # Errors
///
/// Fails when the disk can't be read.
pub async fn is_cached(name: &str) -> laravel::Result<bool> {
    if config().debug {
        return Ok(false);
    }

    disk()?.exists(&image_path(name)).await
}

/// The HTML of an image: the view named in its `view` parameter when that exists, and otherwise
/// the package's template.
///
/// # Errors
///
/// Fails when the view can't be rendered.
pub fn render_html(parameters: &Params) -> laravel::Result<String> {
    let name = parameters
        .get("view")
        .filter(|name| laravel::view::exists(name))
        .map_or(crate::TEMPLATE, String::as_str);

    Ok(view(name, parameters).render()?.into_string())
}

/// Draw HTML as an image, with the application's [`Screenshotter`]: headless Chrome, unless the
/// application binds another one.
///
/// # Errors
///
/// Fails when the image can't be drawn.
pub async fn take_screenshot(html: &str) -> laravel::Result<Vec<u8>> {
    let screenshotter = laravel::resolve::<dyn Screenshotter>().await?;

    screenshotter.screenshot(html, config().screenshot_options()).await
}

/// Draw and cache the image with this name, unless it's cached already.
///
/// # Errors
///
/// Fails when the image can't be drawn or stored.
pub async fn save_image(html: &str, name: &str) -> laravel::Result<()> {
    if is_cached(name).await? {
        return Ok(());
    }

    let image = take_screenshot(html).await?;

    disk()?.put(&image_path(name), image).await
}

/// The public URL of the image with these parameters, which is drawn and cached first when it
/// isn't cached yet.
///
/// # Errors
///
/// Fails when the image can't be drawn or stored, or in debug mode, where no image is stored
/// to link to: use [`image_from_params`] there.
pub async fn create_image_from_params(parameters: Params) -> laravel::Result<String> {
    if config().debug {
        return Err(laravel::Error::msg(
            "Images aren't stored in debug mode (OG_IMAGE_DEBUG), so they have no URL",
        ));
    }

    let name = signature(parameters.clone())?;
    save_image(&render_html(&parameters)?, &name).await?;

    disk()?.url(&image_path(&name)).await
}

/// The image with these parameters, which is drawn and cached first when it isn't cached yet. In
/// debug mode, it's drawn every time, and not stored.
///
/// # Errors
///
/// Fails when the image can't be drawn, stored or read.
pub async fn image_from_params(parameters: Params) -> laravel::Result<Vec<u8>> {
    let html = render_html(&parameters)?;

    if config().debug {
        return take_screenshot(&html).await;
    }

    let name = signature(parameters)?;
    save_image(&html, &name).await?;

    Ok(disk()?.get(&image_path(&name)).await?.to_vec())
}

/// Whether a URL points at the image route of this application, like the `og:image` URLs this
/// package makes. It doesn't check the signature.
#[must_use]
pub fn is_image_url(url: &str) -> bool {
    let Ok(route) = laravel::url::route(http::image, ()) else {
        return false;
    };

    match (url::Url::parse(url), url::Url::parse(&route)) {
        (Ok(url), Ok(route)) => url.path() == route.path(),
        _ => false,
    }
}

/// Whether a URL is an image URL of this application with a valid signature.
#[must_use]
pub fn is_signed_image_url(url: &str) -> bool {
    is_image_url(url) && crate::signature::has_valid_signature(url)
}

/// Whether the image of an image URL is cached already.
///
/// # Errors
///
/// Fails when the disk can't be read.
pub async fn is_image_url_cached(url: &str) -> laravel::Result<bool> {
    is_cached(&image_name(&query(url))).await
}

/// Draw and cache the image of a signed image URL, the way a visit to it would, so no visitor or
/// crawler has to wait for it later. Returns `false` when the image was cached already.
///
/// # Errors
///
/// Fails when the URL isn't a validly signed image URL, or the image can't be drawn or stored.
pub async fn create_image_from_url(url: &str) -> laravel::Result<bool> {
    if !is_signed_image_url(url) {
        return Err(laravel::Error::msg(format!("Not a validly signed image URL: {url}")));
    }

    let query = query(url);
    let name = image_name(&query);

    if is_cached(&name).await? {
        return Ok(false);
    }

    save_image(&render_html(&image_params(&query))?, &name).await?;

    Ok(true)
}

/// The query parameters of a URL, decoded, in order.
pub(crate) fn query(url: &str) -> Vec<(String, String)> {
    let without_fragment = url.split_once('#').map_or(url, |(url, _)| url);
    let query = without_fragment
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default();

    url::form_urlencoded::parse(query.as_bytes())
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect()
}

/// The image parameters among query parameters: all but the signature and expiry.
pub(crate) fn image_params(query: &[(String, String)]) -> Params {
    query
        .iter()
        .filter(|(name, _)| !RESERVED.contains(&name.as_str()))
        .cloned()
        .collect()
}

/// The name of the cached image of a request: its signature, or for an unsigned request (only
/// allowed in local development) a hash of its parameters.
#[must_use]
pub fn image_name(query: &[(String, String)]) -> String {
    if let Some((_, signature)) = query
        .iter()
        .find(|(name, value)| name == "signature" && !value.is_empty())
    {
        return signature.clone();
    }

    let parameters = image_params(query);
    let json = serde_json::to_string(&parameters).unwrap_or_default();

    hex::encode(Sha256::digest(json.as_bytes()))
}
