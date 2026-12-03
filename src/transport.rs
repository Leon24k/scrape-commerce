use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue};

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
    min_interval: Duration,
    client: reqwest::Client,
    limiter: RateLimiter,
}

impl Pipeline {
    pub(crate) fn new(config: Config) -> Self {
        Self {
            mode: config.mode,
            min_interval: config.min_interval,
            limiter: RateLimiter::new(config.min_interval),
            client: config.client,
        }
    }

    pub(crate) async fn execute(
        &self,
        marketplace: Marketplace,
        request: HttpRequest,
        fixture: &'static [u8],
    ) -> Result<Vec<u8>, ScrapeError> {
        match self.mode {
            Mode::Fixture => classify(marketplace, HttpResponse::ok(fixture.to_vec())),
            Mode::Live => {
                self.limiter.wait(marketplace).await;
                check_request(&self.client, request)?;
                Err(ScrapeError::LiveNotImplemented {
                    marketplace,
                    min_interval: self.min_interval,
                })
            }
        }
    }
}

fn check_request(client: &reqwest::Client, request: HttpRequest) -> Result<(), ScrapeError> {
    let mut builder = match request.method {
        HttpMethod::Get => client.get(request.url),
        HttpMethod::Post => client.post(request.url),
    };
    for (name, value) in request.headers {
        let header_name = HeaderName::from_str(&name)
            .map_err(|err| ScrapeError::Http(format!("invalid header name {name}: {err}")))?;
        let header_value = HeaderValue::from_str(&value)
            .map_err(|err| ScrapeError::Http(format!("invalid header value for {name}: {err}")))?;
        builder = builder.header(header_name, header_value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    builder
        .build()
        .map_err(|err| ScrapeError::Http(err.to_string()))?;
    Ok(())
}
