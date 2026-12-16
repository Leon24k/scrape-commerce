# Arena synthesis

Goal: pure Rust Indo e-commerce scraper (Tokopedia, Shopee, Blibli).

## Base
candidate-2 (Grok). Parent initially preferred Neon on offline proof. Cross-judge scored Grok 25 vs Neon 21 with strong evidence on public-surface sprawl and 5-file marketplace fan-out. Parent agrees after re-weigh. Laziness Protocol tie-break: smaller public API.

## Grafts into base
1. From Neon: crate-private Sans-I/O adapter + Transport pipeline, per-marketplace rate limit from Marketplace::ALL, 429/403/503 classifier; realistic vendor fixtures/parsers/tests. Keep all of that pub(crate). Drop async-trait if possible.
2. From Kiro: url::Url on hits/products; Limit 1..=100 at domain + clap; colocate registry under src/marketplace/mod.rs with define_marketplaces! + build().

## Rejected
Neon public mods/traits/generics/unbound ProductId/Deserialize bypass.
Kiro ProductId/ProductKey split, global rate mutex, manual slug matches.
