//! The tags that put an image in a page's `<head>`.

use laravel::head::{Head, ImageType, Meta, OgImage, TwitterCard};

use crate::config::{ImageFormat, config};
use crate::image::{Params, params, url};

/// The head metadata of a page whose Open Graph image has these parameters: `og:image` (with its
/// type and size), a large Twitter card with the same image, and the properties in the
/// configuration's `metatags` (`og:title` from the `title` parameter, and so on).
///
/// Merge it in a handler:
///
/// ```ignore
/// use laravel::head;
///
/// head::merge(og_image::head([("title", "Backstage"), ("subtitle", "…")])?);
/// ```
///
/// # Errors
///
/// Fails as [`url`](crate::url) does.
pub fn head<K, V>(parameters: impl IntoIterator<Item = (K, V)>) -> laravel::Result<Head>
where
    K: Into<String>,
    V: ToString,
{
    let parameters = params(parameters);
    let config = config();
    let url = url(parameters.clone())?;

    let mut head = Head::new();

    for (property, key) in &config.metatags {
        let Some(value) = parameters.get(key) else {
            continue;
        };

        head = match property.as_str() {
            "og:title" => head.og_title(value),
            "og:description" => head.og_description(value),
            _ => head.meta_tag(Meta::property(property, value)),
        };
    }

    Ok(head
        .og_image(
            OgImage::new(&url)
                .mime(image_type(config.format()))
                .size(config.width, config.height),
        )
        .twitter_card(TwitterCard::SummaryLargeImage)
        .twitter_image(url))
}

/// The tags of [`head`] as HTML, for a template that doesn't render `head()`. Templates call it
/// as `{{ og_image_tags(title="Backstage") }}`.
///
/// # Errors
///
/// Fails as [`url`](crate::url) does.
pub fn tags(parameters: &Params) -> laravel::Result<String> {
    let config = config();
    let url = url(parameters.clone())?;

    let mut tags = String::new();

    for (property, key) in &config.metatags {
        if let Some(value) = parameters.get(key) {
            tags.push_str(&meta("property", property, value));
        }
    }

    tags.push_str(&meta("property", "og:image", &url));
    tags.push_str(&meta("property", "og:image:type", config.format().mime_type()));
    tags.push_str(&meta("property", "og:image:width", &config.width.to_string()));
    tags.push_str(&meta("property", "og:image:height", &config.height.to_string()));
    tags.push_str(&meta("name", "twitter:card", "summary_large_image"));
    tags.push_str(&meta("name", "twitter:image", &url));

    Ok(tags)
}

fn meta(attribute: &str, name: &str, content: &str) -> String {
    format!(
        "<meta {attribute}=\"{}\" content=\"{}\">\n",
        escape(name),
        escape(content)
    )
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());

    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            _ => escaped.push(character),
        }
    }

    escaped
}

const fn image_type(format: ImageFormat) -> ImageType {
    match format {
        ImageFormat::Jpeg => ImageType::Jpeg,
        ImageFormat::Png => ImageType::Png,
        ImageFormat::Webp => ImageType::Webp,
    }
}
