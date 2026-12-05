//! Generate dynamic Open Graph images for [Laravel for Rust](https://laravel.com/rust/docs),
//! from an HTML template that headless Chrome draws.
//!
//! Register the service provider in `src/app.rs`:
//!
//! ```ignore
//! Application::configure().with_providers(|providers| {
//!     providers.add(og_image::OgImageServiceProvider);
//! })
//! ```
//!
//! Then put an image in a page's head from its handler:
//!
//! ```ignore
//! head::merge(og_image::head([("title", "Backstage"), ("subtitle", "…")])?);
//! ```
//!
//! or from a template, with `{{ og_image_tags(title="Backstage") }}`.

mod chrome;
mod commands;
mod config;
mod crawler;
mod head;
mod http;
mod image;
mod job;
mod signature;

use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::view::minijinja::value::{Kwargs, Value};
use laravel::view::minijinja::{Error as TemplateError, ErrorKind};

pub use crate::chrome::{Chrome, Screenshotter, browser_web_socket_url};
pub use crate::commands::{clear_cache, warm};
pub use crate::config::{ImageFormat, OgImageConfig, ScreenshotOptions, config};
pub use crate::crawler::{Crawl, crawl, image_urls};
pub use crate::head::{head, tags};
pub use crate::http::{image, preview};
pub use crate::image::{
    Params, create_image_from_params, create_image_from_url, disk, image_from_params, image_name, image_path,
    is_cached, is_image_url, is_image_url_cached, is_signed_image_url, params, render_html, save_image, signature,
    storage_path, take_screenshot, url,
};
pub use crate::job::GenerateImage;
pub use crate::signature::has_valid_signature;
/// The future a [`Screenshotter`] returns.
pub use futures::future::BoxFuture;

/// The view namespace of the package's templates.
pub const NAMESPACE: &str = "og_image";

/// The view an image renders unless its `view` parameter names another one. Override it in your
/// application at `resources/views/vendor/og_image/template.html`.
pub const TEMPLATE: &str = "og_image::template";

/// Registers the package: its configuration, routes, views, template functions, commands, and the
/// [`Screenshotter`] that draws the images.
pub struct OgImageServiceProvider;

impl ServiceProvider for OgImageServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));

        app.singleton_as(async |app| {
            let config = app.config().section::<OgImageConfig>().clone();

            Ok(chrome::default_screenshotter(&config) as Arc<dyn Screenshotter>)
        });

        // The URL ends in the extension, which some crawlers want to see in an image URL...
        let image_route = format!("/og-image.{}", app.config().section::<OgImageConfig>().extension);
        let local = app.config().app.env.is_local();

        app.routing().routes(move |route| {
            route.get(&image_route, http::image);

            if local {
                route.get("/og-image/preview", http::preview);
            }
        });

        app.views().namespace(NAMESPACE, laravel::embed!("resources/views"));

        app.views().minijinja(|environment| {
            environment.add_function("og_image_url", |kwargs: Kwargs| {
                crate::image::url(template_params(&kwargs)?).map_err(template_error)
            });

            environment.add_function("og_image_tags", |kwargs: Kwargs| {
                crate::head::tags(&template_params(&kwargs)?)
                    .map(Value::from_safe_string)
                    .map_err(template_error)
            });
        });
    }
}

/// The keyword arguments of a template function, as image parameters.
fn template_params(kwargs: &Kwargs) -> Result<Params, TemplateError> {
    let mut parameters = Params::new();

    for name in kwargs.args() {
        let value: Value = kwargs.get(name)?;

        if value.is_none() || value.is_undefined() {
            continue;
        }

        let value = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);

        parameters.insert(name.to_owned(), value);
    }

    kwargs.assert_all_used()?;

    Ok(parameters)
}

fn template_error(error: laravel::Error) -> TemplateError {
    TemplateError::new(ErrorKind::InvalidOperation, error.to_string())
}
