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
    retries: u8,
    limiter: RateLimiter,
}

impl Pipeline {
    pub(crate) fn new(config: Config) -> Self {
        Self {
            mode: config.mode,
            limiter: RateLimiter::new(config.min_interval),
            client: config.client,
            cookies: config.cookies,
            retries: config.retries,
        }
    }

    pub(crate) const fn is_fixture(&self) -> bool {
        matches!(self.mode, Mode::Fixture)
    }

    /// Sends what `build` makes and reads the answer with `parse`.
    ///
    /// The request is built again for every attempt, because a signed request
    /// carries its own timestamp. The answer is parsed inside the retry loop,
    /// because some shops report a rate limit in the body of an HTTP 200.
    pub(crate) async fn execute<T>(
        &self,
        marketplace: Marketplace,
        fixture: &'static [u8],
        build: impl Fn() -> Result<HttpRequest, ScrapeError>,
        parse: impl Fn(&[u8]) -> Result<T, ScrapeError>,
    ) -> Result<T, ScrapeError> {
        if self.is_fixture() {
            build()?;
            return parse(fixture);
        }
        let mut attempt = 0;
        loop {
            self.limiter.wait(marketplace).await;
            let cookies = self.cookies.get(&marketplace).cloned();
            let outcome = match send(&self.client, marketplace, build()?, cookies).await {
                Ok(response) => classify(marketplace, response).and_then(|body| parse(&body)),
                Err(err) => Err(err),
            };
            let delay = match &outcome {
                Err(err) if attempt < self.retries => retry_delay(err, attempt),
                _ => None,
            };
            let Some(delay) = delay else {
                return outcome;
            };
            tokio::time::sleep(delay).await;
            attempt += 1;
        }
    }
}

const RETRY_BASE: Duration = Duration::from_millis(500);
const RETRY_CAP: Duration = Duration::from_secs(30);

/// How long to wait before sending again, or `None` when another try cannot help.
/// A block or a timeout is not retried: the shop has already decided. Nor is a
/// rate limit that asks for a longer wait than the cap: sending sooner would
/// land inside the window the shop asked to be left alone.
pub(crate) fn retry_delay(err: &ScrapeError, attempt: u8) -> Option<Duration> {
    let backoff = (RETRY_BASE * 2_u32.pow(u32::from(attempt.min(6)))).min(RETRY_CAP);
    match err {
        ScrapeError::RateLimited {
            retry_after: Some(wait),
            ..
        } => (*wait <= RETRY_CAP).then_some(*wait),
        ScrapeError::RateLimited { .. }
        | ScrapeError::HttpStatus {
            status: 500 | 502 | 504,
            ..
        }
        | ScrapeError::Network { .. } => Some(backoff),
        _ => None,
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
