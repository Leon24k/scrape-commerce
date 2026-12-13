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
        let mut hits = self
            .pipeline
            .execute(
                marketplace,
                adapter.fixture(Operation::Search),
                || adapter.build_search(search),
                |body| adapter.parse_search(body),
            )
            .await?;
        // Not every shop filters or sorts on its side, so the answer is checked here.
        hits.retain(|hit| search.keeps(hit.price()));
        sort_hits(&mut hits, search.sort_value());
        // A fixture is the whole result set, so the page is cut from it after
        // filtering and sorting. A live answer is already the page asked for.
        if self.pipeline.is_fixture() {
            hits.drain(..hits.len().min(search.offset() as usize));
        }
        hits.truncate(search.limit_value().as_usize());
        Ok(hits)
    }

    /// Names what this shop is not asked to apply for this search: `"order"`,
    /// `"price range"`, or both. Those then reach only the page the shop sent
    /// back, so a cheaper or better-matching product can sit on another page.
    /// `None` when the shop applies the whole search itself.
    pub fn left_to_the_page(
        &self,
        marketplace: Marketplace,
        search: &Search,
    ) -> Option<&'static str> {
        if self.pipeline.is_fixture() {
            return None;
        }
        self.adapters.get(&marketplace)?.left_to_the_page(search)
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
        let not_found = || ScrapeError::NotFound {
            marketplace,
            id: id.as_str().to_owned(),
        };
        self.pipeline
            .execute(
                marketplace,
                adapter.fixture(Operation::Product),
                || adapter.build_product(id),
                |body| adapter.parse_product(body),
            )
            .await
            .map_err(|err| match err {
                ScrapeError::HttpStatus { status, .. } if adapter.product_is_missing(status) => {
                    not_found()
                }
                other => other,
            })?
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
