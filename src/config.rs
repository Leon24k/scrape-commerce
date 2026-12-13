use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::HeaderValue;

use crate::error::ScrapeError;
use crate::marketplace::Marketplace;

#[derive(Clone, Copy)]
pub(crate) enum Mode {
    Fixture,
    Live,
}

#[derive(Clone)]
pub struct Config {
    pub(crate) mode: Mode,
    pub(crate) min_interval: Duration,
    pub(crate) client: reqwest::Client,
    pub(crate) cookies: HashMap<Marketplace, HeaderValue>,
}

impl Config {
    pub fn fixture(user_agent: &str, min_interval: Duration) -> Result<Self, ScrapeError> {
        Self::build(Mode::Fixture, user_agent, min_interval)
    }

    pub fn live(user_agent: &str, min_interval: Duration) -> Result<Self, ScrapeError> {
        Self::build(Mode::Live, user_agent, min_interval)
    }

    /// Sends the caller's own browser session with every live request to one shop.
    ///
    /// `cookies` is either the `Cookie` request header copied from the browser
    /// (`name=value; name=value`, with or without a leading `Cookie:`) or a
    /// Netscape `cookies.txt` export. From an export, only cookies for the
    /// shop's domain are kept.
    pub fn with_cookies(
        mut self,
        marketplace: Marketplace,
        cookies: &str,
    ) -> Result<Self, ScrapeError> {
        let invalid = |message: &str| ScrapeError::InvalidCookies {
            marketplace,
            message: message.to_owned(),
        };
        let header = cookie_header(marketplace, cookies);
        if header.is_empty() {
            return Err(ScrapeError::NoCookies { marketplace });
        }
        let mut value = HeaderValue::from_str(&header)
            .map_err(|_| invalid("a cookie holds a character that cannot be sent"))?;
        value.set_sensitive(true);
        self.cookies.insert(marketplace, value);
        Ok(self)
    }

    fn build(mode: Mode, user_agent: &str, min_interval: Duration) -> Result<Self, ScrapeError> {
        let user_agent = user_agent.trim();
        if user_agent.is_empty() {
            return Err(ScrapeError::EmptyUserAgent);
        }
        let client = reqwest::Client::builder()
            .user_agent(user_agent)
            .use_rustls_tls()
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|err| ScrapeError::Http(err.to_string()))?;
        Ok(Self {
            mode,
            min_interval,
            client,
            cookies: HashMap::new(),
        })
    }
}

fn cookie_header(marketplace: Marketplace, raw: &str) -> String {
    let is_export = raw.lines().any(|line| line.split('\t').count() == 7);
    let pairs: Vec<String> = if is_export {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let mut seen = HashSet::new();
        raw.lines()
            .filter_map(|line| export_pair(marketplace, line, now))
            .filter(|(name, _)| seen.insert(*name))
            .map(|(name, value)| format!("{name}={value}"))
            .collect()
    } else {
        let line = raw.trim();
        let line = match line.split_once(':') {
            Some((name, rest)) if name.trim().eq_ignore_ascii_case("cookie") => rest,
            _ => line,
        };
        line.split(';')
            .map(str::trim)
            .filter(|pair| {
                pair.split_once('=')
                    .is_some_and(|(name, _)| !name.is_empty())
            })
            .map(str::to_owned)
            .collect()
    };
    pairs.join("; ")
}

/// One `cookies.txt` row: domain, subdomain flag, path, secure, expiry, name, value.
///
/// Keeps unexpired cookies set on the shop's own domain or its `www` host. Cookies
/// for other subdomains, such as a seller centre, belong to a different site.
fn export_pair(marketplace: Marketplace, line: &str, now: u64) -> Option<(&str, &str)> {
    let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
    if line.starts_with('#') {
        return None;
    }
    let fields: Vec<&str> = line.split('\t').collect();
    let [domain, _, _, _, expiry, name, value] = fields[..] else {
        return None;
    };
    let domain = domain.trim().trim_start_matches('.');
    let shop = marketplace.cookie_domain();
    let belongs = domain == shop || domain.strip_prefix("www.") == Some(shop);
    let expired = expiry
        .trim()
        .parse::<u64>()
        .is_ok_and(|at| at != 0 && at < now);
    (belongs && !expired && !name.is_empty()).then_some((name, value.trim()))
}
