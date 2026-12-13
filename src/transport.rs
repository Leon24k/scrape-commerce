use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::header::HeaderValue;

use crate::config::{Config, Mode};
use crate::error::ScrapeError;
use crate::http::{HttpMethod, HttpRequest, HttpResponse, classify};
use crate::marketplace::Marketplace;

pub(crate) struct RateLimiter {
    min_interval: Duration,
    next_allowed: HashMap<Marketplace, Mutex<Option<tokio::time::Instant>>>,
}

impl RateLimiter {
    pub(crate) fn new(min_interval: Duration) -> Self {
        let next_allowed = Marketplace::ALL
            .iter()
            .copied()
            .map(|marketplace| (marketplace, Mutex::new(None)))
            .collect();
        Self {
            min_interval,
            next_allowed,
        }
    }

    pub(crate) async fn wait(&self, marketplace: Marketplace) {
        let scheduled = {
            let mutex = self
                .next_allowed
                .get(&marketplace)
                .expect("rate limit slot");
            let mut slot = mutex.lock().unwrap_or_else(|err| err.into_inner());
            let now = tokio::time::Instant::now();
            let target = slot.map_or(now, |next| next.max(now));
            *slot = Some(target + self.min_interval);
            target
        };
        let now = tokio::time::Instant::now();
        if scheduled > now {
            tokio::time::sleep_until(scheduled).await;
        }
    }
}

pub(crate) struct Pipeline {
    mode: Mode,
    client: reqwest::Client,
    cookies: HashMap<Marketplace, HeaderValue>,
    limiter: RateLimiter,
}

impl Pipeline {
    pub(crate) fn new(config: Config) -> Self {
        Self {
            mode: config.mode,
            limiter: RateLimiter::new(config.min_interval),
            client: config.client,
            cookies: config.cookies,
        }
    }

    pub(crate) async fn execute(
        &self,
        marketplace: Marketplace,
        request: HttpRequest,
        fixture: &'static [u8],
    ) -> Result<Vec<u8>, ScrapeError> {
        let response = match self.mode {
            Mode::Fixture => HttpResponse::ok(fixture.to_vec()),
            Mode::Live => {
                self.limiter.wait(marketplace).await;
                let cookies = self.cookies.get(&marketplace).cloned();
                send(&self.client, marketplace, request, cookies).await?
            }
        };
        classify(marketplace, response)
    }
}

pub(crate) async fn send(
    client: &reqwest::Client,
    marketplace: Marketplace,
    request: HttpRequest,
    cookies: Option<HeaderValue>,
) -> Result<HttpResponse, ScrapeError> {
    let failed = |err: reqwest::Error| {
        if err.is_timeout() {
            ScrapeError::Timeout { marketplace }
        } else {
            ScrapeError::Network {
                marketplace,
                message: root_cause(&err),
            }
        }
    };
    let mut builder = match request.method {
        HttpMethod::Get => client.get(request.url),
        HttpMethod::Post => client.post(request.url),
    };
    for (name, value) in request.headers {
        builder = builder.header(name, value);
    }
    if let Some(cookies) = cookies {
        builder = builder.header(reqwest::header::COOKIE, cookies);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    let response = builder.send().await.map_err(failed)?;
    let status = response.status().as_u16();
    let retry_after_secs = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok());
    let body = response.bytes().await.map_err(failed)?.to_vec();
    Ok(HttpResponse {
        status,
        retry_after_secs,
        body,
    })
}

fn root_cause(err: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = err;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}
