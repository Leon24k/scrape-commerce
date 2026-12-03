use std::time::Duration;

use crate::error::ScrapeError;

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
}

impl Config {
    pub fn fixture(user_agent: &str, min_interval: Duration) -> Result<Self, ScrapeError> {
        Self::build(Mode::Fixture, user_agent, min_interval)
    }

    pub fn live(user_agent: &str, min_interval: Duration) -> Result<Self, ScrapeError> {
        Self::build(Mode::Live, user_agent, min_interval)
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
        })
    }
}
