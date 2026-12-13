use std::collections::HashMap;

use futures_util::future::join_all;

use crate::config::Config;
use crate::domain::{Product, ProductId, Search, SearchHit, Sort};
use crate::error::ScrapeError;
use crate::http::Operation;
use crate::marketplace::{Adapter, Marketplace, build};
use crate::transport::Pipeline;

pub struct Catalog {
    pipeline: Pipeline,
    adapters: HashMap<Marketplace, Box<dyn Adapter>>,
}

impl Catalog {
    pub fn new(config: Config) -> Self {
        let adapters = Marketplace::ALL
            .iter()
            .copied()
            .map(|marketplace| (marketplace, build(marketplace, &config)))
            .collect();
        Self {
            pipeline: Pipeline::new(config),
            adapters,
        }
    }

    /// One page of results from one marketplace, inside the price range and in
    /// the requested order.
    pub async fn search(
        &self,
        marketplace: Marketplace,
        search: &Search,
    ) -> Result<Vec<SearchHit>, ScrapeError> {
        let adapter = self.adapter(marketplace)?;
        let request = adapter.build_search(search)?;
        let body = self
            .pipeline
            .execute(marketplace, request, adapter.fixture(Operation::Search))
            .await?;
        let mut hits = adapter.parse_search(&body)?;
        // A fixture is the whole result set. A live answer is already the page asked for.
        if self.pipeline.is_fixture() {
            hits.drain(..hits.len().min(search.offset() as usize));
        }
        // Not every shop filters or sorts on its side, so the answer is checked here.
        hits.retain(|hit| search.keeps(hit.price()));
        sort_hits(&mut hits, search.sort_value());
        hits.truncate(search.limit_value().as_usize());
        Ok(hits)
    }

    /// Searches several marketplaces at once. One shop failing does not fail the
    /// others, so each marketplace comes back with its own result.
    pub async fn search_many(
        &self,
        marketplaces: &[Marketplace],
        search: &Search,
    ) -> Vec<(Marketplace, Result<Vec<SearchHit>, ScrapeError>)> {
        let searches = marketplaces.iter().map(|marketplace| async move {
            (*marketplace, self.search(*marketplace, search).await)
        });
        join_all(searches).await
    }

    pub async fn product(&self, id: &ProductId) -> Result<Product, ScrapeError> {
        let marketplace = id.marketplace();
        let adapter = self.adapter(marketplace)?;
        let request = adapter.build_product(id)?;
        let not_found = || ScrapeError::NotFound {
            marketplace,
            id: id.as_str().to_owned(),
        };
        let body = self
            .pipeline
            .execute(marketplace, request, adapter.fixture(Operation::Product))
            .await
            .map_err(|err| match err {
                ScrapeError::HttpStatus { status, .. } if adapter.product_is_missing(status) => {
                    not_found()
                }
                other => other,
            })?;
        adapter
            .parse_product(&body)?
            .filter(|product| product.id() == id)
            .ok_or_else(not_found)
    }

    fn adapter(&self, marketplace: Marketplace) -> Result<&dyn Adapter, ScrapeError> {
        self.adapters
            .get(&marketplace)
            .map(Box::as_ref)
            .ok_or(ScrapeError::Unregistered { marketplace })
    }
}

/// Orders hits by price. Relevance keeps the shop's own order.
pub fn sort_hits(hits: &mut [SearchHit], sort: Sort) {
    match sort {
        Sort::Relevance => {}
        Sort::PriceAsc => hits.sort_by_key(SearchHit::price),
        Sort::PriceDesc => hits.sort_by_key(|hit| std::cmp::Reverse(hit.price())),
    }
}
