//! The routes that serve the images.

use laravel::prelude::*;

use crate::config::config;
use crate::image::{self, image_name, image_params, render_html};

/// `GET /og-image.{extension}`: the image of the signed URL's parameters, drawn and cached on the
/// first visit.
///
/// In local development the image always renders, whatever the signature, so previews work
/// while you work on the template. Elsewhere, a valid signature is required.
///
/// # Errors
///
/// Responds with a `403` for a missing or invalid signature outside local development, and with
/// a `500` when the image can't be drawn.
pub async fn image(request: Request) -> laravel::Result<Response> {
    if !laravel::config().app.env.is_local() && !request.has_valid_signature() {
        return Err(laravel::abort_with(403, "Invalid signature."));
    }

    let query = image::query(&request.full_url());
    let html = render_html(&image_params(&query))?;
    let config = config();

    let headers = [
        (
            "cache-control",
            "no-store, no-cache, must-revalidate, max-age=0, post-check=0, pre-check=0",
        ),
        ("content-type", config.format().mime_type()),
        ("pragma", "no-cache"),
    ];

    // Debug mode: draw on every request, without storing anything...
    if config.debug {
        return Ok(image::take_screenshot(&html).await?.with_headers(headers));
    }

    // A signed request is cached under its signature, an unsigned local one under a hash of its
    // parameters...
    let name = image_name(&query);
    image::save_image(&html, &name).await?;

    let image = image::disk()?.get(&image::image_path(&name)).await?;

    Ok(image.to_vec().with_headers(headers))
}

/// `GET /og-image/preview`: the HTML of an image, as it's drawn, for working on the template.
/// The route only exists in local development.
///
/// # Errors
///
/// Responds with a `500` when the template can't be rendered.
pub async fn preview(request: Request) -> laravel::Result<Response> {
    let query = image::query(&request.full_url());
    let html = render_html(&image_params(&query))?;

    Ok(html.with_header("content-type", "text/html; charset=utf-8"))
}
