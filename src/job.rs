//! The queued job that draws an image ahead of time.

use laravel::queue::{Queueable, job};
use sha2::{Digest, Sha256};

use crate::config::config;
use crate::image::create_image_from_url;

/// Draws and caches the image of a signed image URL (see `og-image:warm`), on the queue and
/// connection in `OG_IMAGE_QUEUE` and `OG_IMAGE_QUEUE_CONNECTION`.
///
/// Dispatches for the same URL supersede each other, so warming twice in a row doesn't draw an
/// image twice.
#[derive(Queueable)]
pub struct GenerateImage {
    /// The signed image URL.
    pub url: String,
}

#[job(name = "og-image.generate", tries = 3, backoff = 10.seconds(), debounce_for = 1.seconds())]
impl GenerateImage {
    fn debounce_id(&self) -> String {
        hex::encode(Sha256::digest(self.url.as_bytes()))
    }

    async fn handle(self) -> laravel::Result<()> {
        create_image_from_url(&self.url).await?;

        Ok(())
    }
}

impl GenerateImage {
    /// Put the job on the configured connection and queue.
    ///
    /// # Errors
    ///
    /// Fails when the job can't be pushed onto the queue.
    pub async fn queue(url: impl Into<String>) -> laravel::Result<()> {
        let config = config();
        let mut dispatch = Self { url: url.into() }.dispatch();

        if let Some(connection) = config.queue_connection.as_deref().filter(|name| !name.is_empty()) {
            dispatch = dispatch.on_connection(connection);
        }
        if let Some(queue) = config.queue.as_deref().filter(|name| !name.is_empty()) {
            dispatch = dispatch.on_queue(queue);
        }

        dispatch.await?;

        Ok(())
    }
}
