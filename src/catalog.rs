use std::collections::HashMap;

use crate::config::Config;
use crate::domain::{Limit, Product, ProductId, Query, SearchHit};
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
            .map(|marketplace| (marketplace, build(marketplace)))
            .collect();
        Self {
            pipeline: Pipeline::new(config),
            adapters,
        }
    }

    pub async fn search(
        &self,
        marketplace: Marketplace,
        query: &Query,
        limit: Limit,
    ) -> Result<Vec<SearchHit>, ScrapeError> {
        let adapter = self.adapter(marketplace)?;
        let request = adapter.build_search(query, limit)?;
        let body = self
            .pipeline
            .execute(marketplace, request, adapter.fixture(Operation::Search))
            .await?;
        adapter.parse_search(&body, limit)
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
        let product = adapter.parse_product(&body)?;
        if product.id() != id {
            return Err(not_found());
        }
        Ok(product)
    }

    fn adapter(&self, marketplace: Marketplace) -> Result<&dyn Adapter, ScrapeError> {
        self.adapters
            .get(&marketplace)
            .map(Box::as_ref)
            .ok_or(ScrapeError::Unregistered { marketplace })
    }
}
