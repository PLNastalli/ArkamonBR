use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use http_client::http::HeaderValue;
use http_client::{AsyncBody, HttpClient, Method, Request, Response, StatusCode, Url};

/// Minimal blocking-reqwest backed implementation of GPUI's HttpClient so that
/// remote images (avatars, skins, server icons) can be loaded by gpui's image cache.
pub struct GpuiHttpClient;

impl GpuiHttpClient {
    pub fn new() -> Arc<Self> {
        Arc::new(GpuiHttpClient)
    }
}

impl HttpClient for GpuiHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, req: Request<AsyncBody>) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        Box::pin(async move {
            let (parts, mut body) = req.into_parts();
            let mut body_bytes: Vec<u8> = Vec::new();
            futures::AsyncReadExt::read_to_end(&mut body, &mut body_bytes).await?;
            let (tx, rx) = futures::channel::oneshot::channel();
            let method = parts.method.clone();
            let uri = parts.uri.to_string();
            let headers = parts.headers.clone();
            std::thread::spawn(move || {
                let out: anyhow::Result<Response<AsyncBody>> = (|| {
                    let client = reqwest::blocking::Client::builder()
                        .user_agent(format!("ArkamonBR/{}", helios_core::util::LAUNCHER_VERSION))
                        .connect_timeout(Duration::from_secs(10))
                        .timeout(Duration::from_secs(30))
                        .build()?;
                    let m = Method::from_bytes(method.as_str().as_bytes())?;
                    let mut rb = client.request(m, &uri);
                    for (k, v) in headers.iter() {
                        if let Ok(vs) = v.to_str() {
                            rb = rb.header(k.as_str(), vs);
                        }
                    }
                    if !body_bytes.is_empty() {
                        rb = rb.body(body_bytes);
                    }
                    let resp = rb.send()?;
                    let mut builder =
                        Response::builder().status(StatusCode::from_u16(resp.status().as_u16())?);
                    for (k, v) in resp.headers().iter() {
                        if let Ok(vs) = v.to_str() {
                            builder = builder.header(k.as_str(), vs);
                        }
                    }
                    let bytes = resp.bytes()?.to_vec();
                    Ok(builder.body(AsyncBody::from(bytes))?)
                })();
                let _ = tx.send(out);
            });
            rx.await.map_err(|e| anyhow::anyhow!("http worker dropped: {}", e))?
        })
    }
}
