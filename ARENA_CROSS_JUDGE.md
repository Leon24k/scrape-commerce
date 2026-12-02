# Arena Cross-Judge Report

Evaluated against [RUBRIC.md](/tmp/arena-indo-scraper/RUBRIC.md) and [GROUNDING.md](/tmp/arena-indo-scraper/GROUNDING.md). Offline proof confirmed by running `cargo test --offline` in each candidate directory (all three passed with exit code `0`).

## 1. Per-Candidate Scores

### candidate-1 (`/tmp/arena-indo-scraper/candidate-1`)

| Criterion | Score (1–5) | Evidence |
|---|---:|---|
| 1. Extensibility | 2 | Adding a 4th marketplace edits 5 files: `domain.rs` (6 sites incl. `COUNT`/`index`), `transport.rs` (hardcoded `[Mutex::new(None); 3]` + central `embedded_fixture`), duplicate `MarketplaceArg` in `cli.rs` (silent CLI drift if missed), `marketplace/mod.rs`, and `error.rs:27`. |
| 2. Illegal states | 3 | `Scraper` uses distinct domain types, but `ProductId` drops its `Marketplace` (cross-marketplace ID mismatch compiles), `#[derive(Deserialize)]` bypasses validation on `ProductId`/`SearchQuery`/`SearchLimit`/`Rating`, and `pub` fields on `ProductSummary`/`ProductDetail`/`HttpConfig` allow post-construction invariant breaks. |
| 3. Boundary parse | 4 | Strongest adapter-edge parsing across 3 realistic vendor schemas (Tokopedia GraphQL + `"Rp..."` labels, Shopee 1/100k fixed-point + compound IDs + CDN hashes, Blibli relative URLs); loses 1 point for duplicate `MarketplaceArg`, live-only validation of `--rate-limit`/`--user-agent`/`--timeout-secs` in `cli.rs:123-139`, and deferring Shopee ID validation past `ProductId::parse`. |
| 4. Offline proof | 5 | `cargo test --offline` passes 16/16 integration tests (`tests/offline_fixtures.rs`) covering all 3 marketplaces × search/product (6 fixtures), request shapes, 429/403 status mapping, malformed JSON, rate limiter pacing, rustls init, and CLI stdout JSON + stderr table. |
| 5. Small public surface | 2 | Exports 10 `pub mod`s, 30 public types, 2 public traits (`Transport`, `MarketplaceAdapter`), and generic `Scraper<T>`, leaking `cli`, `output`, `http`, `transport`, and individual adapter structs into the library API. |
| 6. Pure Rust | 5 | Edition 2024, zero `unsafe`/FFI/subprocesses, 100% crates.io deps via `reqwest 0.13` + `rustls` (`ring`) (minor note: `rustls-no-provider` pulls `rustls-platform-verifier`/`security-framework-sys` on macOS for host cert verification). |

### candidate-2 (`/tmp/arena-indo-scraper/candidate-2`)

| Criterion | Score (1–5) | Evidence |
|---|---:|---|
| 1. Extensibility | 4 | New marketplace adds one module + 1 line in `define_marketplaces!` (`domain.rs:28-32`, auto-syncing enum/`ALL`/`as_str`/`Display`/`FromStr`/CLI) + 1 compiler-checked arm in `catalog::build` (+ `mod` in `lib.rs`); zero CLI/error/config edits, minor ding for splitting wire-up across 3 files. |
| 2. Illegal states | 4 | `Marketplace`, `Idr`, `ProductId` (couples `Marketplace` + non-empty ID), `Query`, `SearchHit`, `Product`, and `Config` are all opaque with private fields and no `Deserialize` bypass (`Catalog::product(&ProductId)` prevents cross-marketplace mismatch); minor gaps are bare `limit: u32` (`0` caught at runtime) and unparsed `url: String`. |
| 3. Boundary parse | 3 | Private `Raw*` structs convert JSON via `try_new` and CLI parses `Marketplace` once via `FromStr`, but all 3 adapters delegate to one synthetic schema in `fixture.rs` (no vendor normalization), `url` stays `String`, and `limit` is validated inside `Catalog::search`. |
| 4. Offline proof | 4 | `cargo test --offline` passes 4/4 tests (`src/tests.rs`) covering all 3 marketplaces × search/product (6 fixtures), JSON output, `NotFound`, `LiveNotImplemented`, and bad input validation; lacks CLI, malformed-JSON, and vendor-format tests. |
| 5. Small public surface | 5 | Flat crate root (`src/lib.rs`) with 0 `pub mod`s, 0 public traits/generics, and 9 total public types (`Catalog`, `Config`, `Marketplace`, `ProductId`, `Query`, `Idr`, `SearchHit`, `Product`, `ScrapeError`); callers need only `Config`, `Catalog`, `Marketplace`, `Query`, and `ProductId`. |
| 6. Pure Rust | 5 | Edition 2024, zero `unsafe`/FFI/subprocesses, 100% crates.io deps via `reqwest 0.12` + `rustls-tls` (`webpki-roots` + `ring`). |

### candidate-3 (`/tmp/arena-indo-scraper/candidate-3`)

| Criterion | Score (1–5) | Evidence |
|---|---:|---|
| 1. Extensibility | 4 | Colocates `mod` declarations, `Marketplace`, and `adapter_for` in `src/marketplace/mod.rs` so a 4th marketplace touches one new module + one registry file with zero CLI/scraper/domain edits; loses 1 point for manual `Display`/`FromStr` drift risk and hardcoded names in `error.rs:7`. |
| 2. Illegal states | 4 | Opaque `Marketplace`, `Money`, `ProductId`, `ProductKey` (couples `Marketplace` + `ProductId`), `SearchRequest` (enforces non-empty query + `1..=100` limit), `Product` (`url::Url`), and `ScraperConfig` with private fields; minor warts: `ProductKey::try_new` takes raw `impl Into<String>` instead of `ProductId`, `Money::amount_minor` mislabels whole IDR, and `Product::new` allows empty `title`. |
| 3. Boundary parse | 3 | Cleanest CLI parse (`Marketplace` via `FromStr` + `clap::value_parser!(u16).range(1..=100)`) and `Url` validation in `tokopedia.rs`, but Tokopedia uses a synthetic schema and Shopee/Blibli have zero fixtures or parsers. |
| 4. Offline proof | 2 | `cargo test --offline` passes 1/1 test (`tests/offline_fixture.rs`), testing only Tokopedia `search` happy path with 1 fixture; `product()`, Shopee, Blibli, live mode, error paths, and CLI are untested. |
| 5. Small public surface | 4 | Flat crate root (`src/lib.rs`) with 0 `pub mod`s and 0 traits/generics, exporting 12 public types + `Result` alias; compact, just 3 extra types vs candidate-2 (`FetchMode`, `Currency`, split `ProductId`/`ProductKey`). |
| 6. Pure Rust | 5 | Edition 2024, zero `unsafe`/FFI/subprocesses, 100% crates.io deps via `reqwest 0.12` + `rustls-tls` (`webpki-roots` + `ring`). |

## 2. Totals

| Candidate | Extensibility | Illegal States | Boundary Parse | Offline Proof | Small Surface | Pure Rust | Total (/30) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **candidate-2** | 4 | 4 | 3 | 4 | 5 | 5 | **25** |
| **candidate-3** | 4 | 4 | 3 | 2 | 4 | 5 | **22** |
| **candidate-1** | 2 | 3 | 4 | 5 | 2 | 5 | **21** |

## 3. Recommended Base

**Recommended base: `candidate-2` (`/tmp/arena-indo-scraper/candidate-2`)**

Why `candidate-2` wins on extensibility without breaking invariants (and on public API minimality):

1. **Smallest, best-encapsulated public surface (9 flat types, 0 `pub mod`s, 0 public traits/generics).** Every internal layer (`adapter`, `fixture`, `config` transport access, marketplace modules) is `pub(crate)`. Real live HTTP request building, per-marketplace pacing, status classification, and vendor-specific JSON parsers can be implemented behind `Catalog` without changing any public signature or weakening any invariant.
2. **Single-source-of-truth marketplace registration.** `define_marketplaces!` drives `Marketplace`, `Marketplace::ALL`, `as_str()`, `Display`, `FromStr`, `Serialize`, and CLI parsing from one list, while `catalog::build` enforces exhaustive adapter registration at compile time. Neither `candidate-1` (5 files + silent `MarketplaceArg` drift) nor `candidate-3` (manual `Display`/`FromStr` + hardcoded `error.rs` list) prevents slug/CLI drift automatically.
3. **Strongest core ID invariant with minimal ceremony.** `ProductId` embeds `Marketplace`, so `Catalog::product(&ProductId)` makes cross-marketplace ID mix-ups unrepresentable in one type (avoiding both `candidate-1`'s unbound `ProductId` and `candidate-3`'s awkward `ProductId`/`ProductKey` split).
4. **Why not `candidate-1` as base?** Although `candidate-1` has the richest adapter implementations and test suite, fixing its public API bloat, unbound `ProductId`, `Deserialize`/public-field invariant leaks, and 5-file marketplace fan-out requires breaking nearly its entire public surface. It is far cheaper and safer to graft `candidate-1`'s internal parsing/transport design behind `candidate-2`'s clean boundary.

## 4. Grafts Worth Porting Into `candidate-2`

### From `candidate-1` (2 grafts)
1. **Crate-private pure sync request/parse adapter split + centralized HTTP/rate-limit/status pipeline (`src/http.rs`, `src/transport.rs`, `src/lib.rs:76-92`).** Keep `Adapter` and `Transport` strictly `pub(crate)` (non-generic `Catalog`), make each adapter synchronously build requests and parse raw bytes, and run all live requests through one internal pipeline with per-marketplace pacing (keyed dynamically from `Marketplace::ALL` via `HashMap`, NOT a hardcoded 3-element array) and explicit HTTP `429` (`RateLimited` + `Retry-After`) and `403`/`503` (`Blocked`, no CAPTCHA bypass) classification. This also lets `candidate-2` drop `async-trait`.
2. **Realistic per-marketplace parsers, fixtures, and offline test matrix (`src/marketplace/{tokopedia,shopee,blibli}.rs`, `fixtures/*.json`, `tests/offline_fixtures.rs`).** Replace `candidate-2`'s shared synthetic `fixture.rs` schema with `candidate-1`'s real-shaped Tokopedia (GraphQL `POST`, `"Rp..."` labels, `StringOrInt`), Shopee (`1/100_000` fixed-point IDR, `<shop_id>.<item_id>` validation, CDN image prefixes), and Blibli (relative URL resolution) parsers and fixtures — keeping each fixture owned inside its marketplace module — plus tests for malformed JSON, 429/403 status handling, request shapes, and CLI stdout/stderr output.

### From `candidate-3` (2 grafts)
1. **Validated `url::Url` + bounded `1..=100` search limit at domain and CLI edges (`src/domain.rs:98,126,208-210`, `src/main.rs:45`).** Add `url` to store `Url` (returning `&Url`) on `SearchHit`/`Product`, and introduce a small bounded `Limit` (or `NonZeroU16` / `1..=100`) alongside `clap::value_parser!(u16).range(1..=100)` in `main.rs`, closing `candidate-2`'s only two remaining illegal states (`url: String` and `limit: u32 = 0`).
2. **Single-file marketplace registry under `src/marketplace/mod.rs` (`src/marketplace/mod.rs:1-59`).** Move `tokopedia.rs`, `shopee.rs`, `blibli.rs` under `src/marketplace/` and colocate `define_marketplaces!` + `build()` inside `src/marketplace/mod.rs`, collapsing `candidate-2`'s 3-file wire-up (`lib.rs`, `domain.rs`, `catalog.rs`) into literally one new module plus one registry file.

## 5. What to Reject From Losers

### Reject from `candidate-1`
- **Public API sprawl (`src/lib.rs:1-7`):** Do not expose `pub mod cli/output/http/transport/marketplace::*`, generic `Scraper<T>`, `pub trait Transport`, `pub trait MarketplaceAdapter`, or `pub` struct fields on domain/config types.
- **Unbound `ProductId` & `Deserialize` invariant bypasses (`src/domain.rs:57-227`):** Do not drop `Marketplace` from `ProductId`, do not defer marketplace-specific ID format checks out of the constructor, and do not derive `Deserialize` directly on validated newtypes.
- **Multi-file marketplace fan-out (`src/cli.rs:17-31`, `src/transport.rs:19-24,118,267-276`, `src/domain.rs:18-35`, `src/error.rs:27`):** Do not duplicate `Marketplace` as `MarketplaceArg`, do not hardcode `COUNT = 3` / `[Mutex::new(None); 3]`, do not centralize per-marketplace fixtures in `transport.rs`, and do not hardcode marketplace names in error strings.
- **Live-only CLI validation (`src/cli.rs:123-139`):** Do not skip validating `--rate-limit`, `--user-agent`, or `--timeout-secs` in offline mode.

### Reject from `candidate-3`
- **Split `ProductId` / `ProductKey` mismatch (`src/domain.rs:11-53`):** Do not separate `ProductId` from `ProductKey` where `ProductKey::try_new` takes a raw string and cannot accept `ProductId`; keep `candidate-2`'s unified `ProductId`.
- **Single global mutex `RateLimitedHttpClient` with `get_json` only (`src/runtime.rs:69-116`):** Do not pace all marketplaces behind one shared mutex (stalls unrelated marketplaces) and do not hardcode `GET`-only `.error_for_status().json()` (breaks Tokopedia GraphQL `POST` and hides 429/403/503 distinctions).
- **Manual `Display`/`FromStr` + hardcoded error message (`src/marketplace/mod.rs:21-42`, `src/error.rs:7`):** Keep `candidate-2`'s single macro list instead of duplicating slugs across 3 matches and an error string.
- **Misnamed `Money::amount_minor` & extra `FetchMode`/`Currency` ceremony (`src/domain.rs:55-90`, `src/runtime.rs:9-13`):** Do not name whole Rupiah `amount_minor`, and keep `Config::fixture`/`Config::live` + `Idr` until multi-currency is actually required.
- **Unimplemented Shopee/Blibli stubs, exact-query fixture matching, missing non-empty title checks, and per-call `Box<dyn MarketplaceAdapter>` allocation (`src/marketplace/{tokopedia,shopee,blibli}.rs`, `src/scraper.rs:18,23`).**
