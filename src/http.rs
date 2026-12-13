use std::time::Duration;

use url::Url;

use crate::error::ScrapeError;
use crate::marketplace::Marketplace;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Search,
    Product,
}

impl Operation {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Product => "product",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HttpMethod {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HttpRequest {
    pub(crate) method: HttpMethod,
    pub(crate) url: Url,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Option<Vec<u8>>,
}

impl HttpRequest {
    pub(crate) fn get(url: Url) -> Self {
        Self {
            method: HttpMethod::Get,
            url,
            headers: Vec::new(),
            body: None,
        }
    }

    pub(crate) fn post_json(url: Url, body: Vec<u8>) -> Self {
        Self {
            method: HttpMethod::Post,
            url,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: Some(body),
        }
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HttpResponse {
    pub(crate) status: u16,
    pub(crate) retry_after_secs: Option<u64>,
    pub(crate) body: Vec<u8>,
}

impl HttpResponse {
    pub(crate) fn ok(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            retry_after_secs: None,
            body,
        }
    }
}

pub(crate) fn classify(
    marketplace: Marketplace,
    response: HttpResponse,
) -> Result<Vec<u8>, ScrapeError> {
    match response.status {
        200..=299 => Ok(response.body),
        429 => Err(ScrapeError::RateLimited {
            marketplace,
            retry_after: response.retry_after_secs.map(Duration::from_secs),
        }),
        403 | 503 => Err(ScrapeError::Blocked {
            marketplace,
            status: response.status,
        }),
        status => Err(ScrapeError::HttpStatus {
            marketplace,
            status,
        }),
    }
}
