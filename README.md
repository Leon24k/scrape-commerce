# scrape-commerce

Offline-first Rust CLI for public product search and lookup on Tokopedia, Shopee, and Blibli.

## Build

```bash
cargo build
cargo test --offline
```

## Usage

Default mode reads compiled fixtures. JSON always goes to stdout.

```bash
cargo run -- search --marketplace tokopedia --query keyboard --limit 2
cargo run -- search --marketplace shopee --query keyboard --pretty
cargo run -- product --marketplace blibli --id 'ps--SAM-60045-01234'
```

`--live` is required before any network call. Live fetch is not implemented yet and fails fast with `LiveNotImplemented`.

## Library

Callers build a `Config`, then a `Catalog`, then call `search` or `product`. See [RATIONALE.md](RATIONALE.md) for the type model and rejected alternatives.
