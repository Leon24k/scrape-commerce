<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo-light.svg" alt="scrape-commerce: Indonesian marketplace data, in pure Rust" width="620">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/Leon24k/scrape-commerce/actions/workflows/ci.yml"><img src="https://github.com/Leon24k/scrape-commerce/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/rust-2024_edition-d9480f" alt="Rust 2024 edition">
  <img src="https://img.shields.io/badge/TLS-rustls,_no_OpenSSL-2f9e44" alt="TLS by rustls, no OpenSSL">
</p>

`scrape-commerce` is a command-line tool and Rust library that searches products and reads product pages on **Tokopedia**, **Shopee**, and **Blibli**, and gives every shop's answer back in one shape: JSON, JSON lines, CSV, or a table.

<p align="center">
  <img src="assets/demo.gif" alt="Terminal recording: a live Tokopedia search, a product lookup by page address, and an offline search across all three shops" width="880">
</p>

The recording shows real output. The first two commands ran against Tokopedia; the third reads the sample data that ships inside the binary.

## Contents

- [What works today](#what-works-today)
- [Install](#install)
- [Five-minute tour](#five-minute-tour)
- [Searching](#searching)
- [Fetching one product](#fetching-one-product)
- [Output](#output)
- [Shop by shop](#shop-by-shop)
- [When something fails](#when-something-fails)
- [Using it as a library](#using-it-as-a-library)
- [Responsible use](#responsible-use)
- [Development](#development)

## What works today

| Marketplace | Live search | Live product | What you need |
| --- | --- | --- | --- |
| **Tokopedia** | Works | Works | Nothing. Checked against the real site. |
| **Shopee** | Through Shopee's official API | Through Shopee's official API | Your own Shopee Affiliate Open API app id and secret. See [Shopee](#shopee). |
| **Blibli** | Blocked without a session | Blocked without a session | Your own logged-in browser cookies. See [Blibli](#blibli). |

Read this table before you rely on the tool:

- **Tokopedia is the only shop tested end to end.** Search, paging, sorting, price filters, and product pages all run against the live site in the test suite.
- **Shopee's website refuses scripts.** Its web API answers HTTP 403 to anything that is not its own signed web client. The supported route is the Shopee Affiliate Open API, which is official and takes your own credentials. The request signing here has been checked against Shopee's server, which recognises the request and answers "no access" for a made-up app id. It has **not** been run with a real, approved app, so the response parser is written from Shopee's documentation.
- **Blibli sits behind a Cloudflare challenge.** Without a browser session it answers HTTP 403. With your cookies it may answer; this has **not** been confirmed with a real account, and the Blibli parser is written from the shape of its public API, not from a captured response.
- **This tool does not solve captchas, forge anti-bot tokens, or disguise its network fingerprint.** If a shop says no, you get a clear error.

## Install

You need a [Rust toolchain](https://rustup.rs) (1.88 or newer).

```bash
git clone https://github.com/Leon24k/scrape-commerce.git
cd scrape-commerce
cargo install --path .
```

That puts `scrape-commerce` on your `PATH`. To run without installing, use `cargo run --release --` in place of `scrape-commerce` in every example below.

The build is pure Rust: TLS comes from `rustls`, so there is no OpenSSL to install.

## Five-minute tour

**1. Try it offline.** Without `--live`, every command reads sample data built into the binary. Nothing touches the network, so this is safe to experiment with.

```bash
scrape-commerce search -m all -q mouse --format table
```

```text
marketplace  title                                     price        rating  sold  seller                  location
tokopedia    Sades Ryunix FO104 / FO-104 Mechanical…   Rp575.000    5.0     40    Clover Gaming Indones…  Bandung
tokopedia    GAMEN TITAN  10 Mechanical Keyboard  De…  Rp319.500    5.0     8     Gamen PC Indonesia      Kab. Tangerang
tokopedia    PULSAR PCMK TKL ANSI BAREBONE 81 KEYS M…  Rp869.000    5.0     4     WINS OFFICIAL STORE     Jakarta Utara
shopee       Logitech MX Master 3S Wireless Performa…  Rp1.499.000  4.95    830   Logitech Official Shop  KOTA JAKARTA BARAT
shopee       Rexus Daxa Air IV Wireless Gaming Mouse   Rp549.000    4.82    2150  Rexus Indonesia         KAB. TANGERANG
blibli       Samsung Galaxy S24 FE 8/256GB Garansi R…  Rp8.999.000  4.9     310   Samsung Official Store  Kota Jakarta Selatan
blibli       Anker Nano II 65W GaN II Fast Charger U…  Rp499.000    4.85    940   Anker Flagship Store    Kota Bekasi
```

Sample data does not depend on your query. It is there to show the output and to let you build on top of it without sending requests.

**2. Go live.** Add `--live` to send real requests.

```bash
scrape-commerce --live search -m tokopedia -q "kopi arabika" --format table
```

**3. Narrow it down.** Sort by price and keep a price range.

```bash
scrape-commerce --live search -m tokopedia -q "kopi arabika" \
    --sort price-asc --min-price 50000 --max-price 100000 -n 20
```

**4. Read one product.** Paste the address of its page.

```bash
scrape-commerce --live product --format table \
    --url https://www.tokopedia.com/<shop>/<product>
```

**5. Save a spreadsheet.**

```bash
scrape-commerce --live search -m tokopedia -q keyboard -n 100 --format csv -o keyboards.csv
```

## Searching

```bash
scrape-commerce [--live] search -m <marketplace> -q <query> [options]
```

| Option | Meaning | Default |
| --- | --- | --- |
| `-m`, `--marketplace` | `tokopedia`, `shopee`, `blibli`, or `all`. Repeat it or separate names with commas: `-m tokopedia,blibli`. | required |
| `-q`, `--query` | What to search for. | required |
| `-n`, `--limit` | Results **per marketplace**, 1 to 100. | `10` |
| `--page` | Result page, counted from 1. | `1` |
| `--sort` | `relevance`, `price-asc`, or `price-desc`. | `relevance` |
| `--min-price`, `--max-price` | Price range in rupiah. Either end can be left out. | none |

Things worth knowing:

- **Several shops at once.** With more than one marketplace the shops are queried in parallel. If one fails, it is skipped with a `warning:` on stderr and the others are still printed. The command fails only when every shop failed.
- **Sorting across shops.** With `--sort price-asc` or `price-desc` the merged list is sorted as a whole. With `relevance`, results stay grouped by shop, each in the shop's own order.
- **A page can be shorter than `--limit`.** The price range is checked against the selling price after the shop answers. Tokopedia, for one, matches the range against the price before discount, so a discounted product can slip into its answer and is then dropped here.
- **Paging.** `--page 2 -n 20` asks for results 21 to 40.
- **Not every shop takes every option.** Tokopedia is asked to sort and to filter by price itself. Blibli is not asked for either, and Shopee's official API is not asked for a price range. For those, the tool sorts and filters the page the shop returned, so a cheaper product can sit on a later page. A `note:` on stderr tells you when this happens.

## Fetching one product

By page address, which is the easy way:

```bash
scrape-commerce --live product --url "https://www.tokopedia.com/<shop>/<product>"
scrape-commerce --live product --url "https://shopee.co.id/<name>-i.<shop_id>.<item_id>"
scrape-commerce --live product --url "https://www.blibli.com/p/<name>/<sku>"
```

Or by marketplace and id. Every search hit carries the `id` that this command accepts.

```bash
scrape-commerce --live product -m tokopedia --id "<shop>/<product-slug>"
```

| Marketplace | Id | Example |
| --- | --- | --- |
| Tokopedia | `<shop>/<product-slug>`, the path of the product page | `winskamera/pulsar-pcmk-tkl-ansi-barebone-81-keys…` |
| Shopee | `<shop_id>.<item_id>` | `123456.987654321` |
| Blibli | the product SKU | `ps--SAM-60045-01234` |

## Output

Pick a format with `-f` / `--format`, and optionally a file with `-o` / `--output`.

| Format | What you get | Good for |
| --- | --- | --- |
| `json` (default) | One JSON document: an array of hits, or one product object | Scripts, `jq` |
| `jsonl` | One JSON object per line | Appending to logs, streaming tools |
| `csv` | A header row, then one row per result | Spreadsheets |
| `table` | Aligned columns, long text shortened with `…` | Reading in a terminal |

Results go to **stdout** (or the `--output` file). Warnings, hints, and errors go to **stderr**, so piping stays clean. `--pretty` additionally prints the table to stderr while the chosen format goes to stdout.

### Search hit fields

```json
{
  "marketplace": "blibli",
  "id": "ps--SAM-60045-01234",
  "title": "Samsung Galaxy S24 FE 8/256GB Garansi Resmi SEIN",
  "price_idr": 8999000,
  "original_price_idr": 9999000,
  "url": "https://www.blibli.com/p/samsung-galaxy-s24-fe-8-256gb/ps--SAM-60045-01234",
  "seller": "Samsung Official Store",
  "location": "Kota Jakarta Selatan",
  "rating": 4.9,
  "sold": 310,
  "image": null
}
```

| Field | Meaning |
| --- | --- |
| `marketplace`, `id` | Together they name the product. Pass them to `product`. |
| `price_idr` | Selling price in whole rupiah. |
| `original_price_idr` | Price before discount. `null` when there is no discount. |
| `rating` | Average review score out of 5. `null` when there are no reviews. |
| `sold` | Units sold. Shops round this down (`1rb+ terjual` becomes `1000`), so read it as "at least". |
| `seller`, `location`, `image` | As shown by the shop. `null` when the shop did not send it. |

### Product fields

A product has every field of a hit except `image`, plus:

| Field | Meaning |
| --- | --- |
| `review_count` | Number of reviews. |
| `stock` | Units available. |
| `category` | The shop's category name. |
| `description` | The seller's description, as plain text. |
| `images` | Every product image address. Tokopedia's image links are signed and expire after a while. |

A field is `null` (or `images` is empty) when the shop did not send it. The set of fields never changes, so CSV columns stay stable.

In CSV, a text cell that starts with `=`, `+`, `-`, or `@` gets a leading apostrophe. Titles and shop names are written by sellers, and a spreadsheet would otherwise run such a cell as a formula.

## Shop by shop

### Tokopedia

Works with no setup. Two details:

- Tokopedia silently drops requests that do not come from a browser, so live mode introduces itself with a desktop browser user agent. Pass `--user-agent` to change it; a non-browser value will time out.
- A product id is the page path (`<shop>/<product-slug>`), because the public page is addressed that way.

### Shopee

Shopee's website API refuses scripts, so the supported route is Shopee's own **Affiliate Open API**. It is official, it is meant for programs, and it uses credentials that belong to you.

1. Join the [Shopee Affiliate Program](https://affiliate.shopee.co.id) with your Shopee account.
2. Ask for Open API access from the affiliate dashboard. Shopee approves this per account.
3. Copy your **App ID** and **Secret** from the Open API page.
4. Export them and run as usual:

```bash
export SHOPEE_AFFILIATE_APP_ID=12345678901
export SHOPEE_AFFILIATE_SECRET=your-secret
scrape-commerce --live search -m shopee -q "mouse wireless" --format table
```

The secret is read from the environment only, never from a flag, so it does not end up in your shell history or in the process list. It is used to sign each request and is not sent itself.

What to expect:

- On this API the tool asks for at most 50 products per request. A `--limit` above 50 is refused for Shopee with a clear message, so that `--page` never returns the wrong slice.
- This API lists products that are in the affiliate programme, so a product outside it is reported as not found. The tool does not ask it for stock, category, or description, so those product fields are `null`.
- If Shopee has not approved your account yet, you will see `shopee API refused the request: error [10035] …`.
- This path is untested with a real approved app. If the output looks wrong, please open an issue with the error text.

Without credentials, Shopee requests go to the website API and are answered with HTTP 403.

### Blibli

Blibli puts a Cloudflare challenge in front of its site. A browser passes it; a script does not. You can lend the tool your own browser session:

1. Open [blibli.com](https://www.blibli.com) in your browser and log in.
2. Save the cookies, either way:
   - **Cookie header:** open DevTools, the Network tab, reload, click any request to `www.blibli.com`, and copy the value of the `Cookie` request header into a text file.
   - **cookies.txt:** use a browser extension that exports cookies in Netscape format. Only Blibli's unexpired cookies are read from the file.
3. Find your browser's user agent: type `navigator.userAgent` in the DevTools console.
4. Run with both. Cloudflare ties its clearance to the user agent and to your IP address, so they must match the browser.

```bash
chmod 600 blibli-cookies.txt
scrape-commerce --live --cookie-file blibli-cookies.txt --user-agent "<your browser's user agent>" \
    search -m blibli -q "mouse wireless" --format table
```

If a cookies.txt export holds nothing for a shop you asked for, a `note:` on stderr says so and that shop is asked without a session.

`SCRAPE_COMMERCE_COOKIE_FILE` sets `--cookie-file` from the environment. The same option works for Shopee and Tokopedia cookies. Cookies are sent only to the shop they belong to, are never printed, and are read only with `--live`.

**Treat the cookie file like a password.** It is your logged-in account. `*cookies*.txt` is in `.gitignore`; keep it out of anything you share. Sessions expire, so expect to refresh it.

This path is unconfirmed with a real account. Cloudflare may still refuse a non-browser client even with valid cookies.

## When something fails

The exit code tells you what kind of failure it was:

| Exit code | Meaning |
| --- | --- |
| `0` | Success. With several marketplaces, at least one answered. |
| `1` | The request failed: not found, blocked, rate limited, timed out, or the answer could not be read. |
| `2` | The command line was wrong. |

Common messages:

| Message | What it means | What to do |
| --- | --- | --- |
| `<shop> blocked the request with HTTP 403` | The shop's bot protection said no. | Shopee: set the API credentials. Blibli: pass `--cookie-file`. |
| `<shop> rate limited the request` | Too many requests. The tool already retried, unless the shop asked for a wait longer than 30 seconds. | Raise `--rate-limit-ms`, wait, and try again. |
| `shopee returns at most 50 results per request; …` | Shopee's official API has a smaller page than `--limit`. | Use `-n 50` or less and `--page` for more. |
| `<shop> did not answer in time` | The request was dropped. | If you set `--user-agent`, remove it. Otherwise check your connection. |
| `no <shop> product …` | The shop answered, and the product does not exist. | Check the id or the address. |
| `<shop> search could not be parsed: …` | The shop changed its response. | Open an issue and include the message. |
| `shopee API refused the request: …` | Shopee rejected the credentials or the account has no API access. | Check the app id and secret; ask Shopee for access. |

Live requests are spaced at least `--rate-limit-ms` (default 1000) apart per shop, and are retried up to `--retries` (default 2) times after a rate limit, a server error, or a dropped connection. A block or a timeout is not retried, and neither is a rate limit whose `Retry-After` is longer than 30 seconds: the tool stops and reports it instead of sending again too early.

## Using it as a library

```toml
[dependencies]
scrape-commerce = { git = "https://github.com/Leon24k/scrape-commerce" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use std::time::Duration;
use scrape_commerce::{Catalog, Config, Idr, Marketplace, Query, ScrapeError, Search, Sort};

#[tokio::main]
async fn main() -> Result<(), ScrapeError> {
    // Config::fixture reads built-in sample data. Config::live sends real requests.
    let agent = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    let config = Config::live(agent, Duration::from_secs(1))?;
    let catalog = Catalog::new(config);

    let search = Search::new(Query::try_new("kopi arabika")?)
        .sort(Sort::PriceAsc)
        .price_range(None, Some(Idr::from_rupiah(100_000)))?;

    for hit in catalog.search(Marketplace::Tokopedia, &search).await? {
        println!("{} Rp{}", hit.title(), hit.price().rupiah());
    }
    Ok(())
}
```

- `Catalog::search_many` queries several shops in parallel and returns one result per shop.
- `Catalog::product` takes a `ProductId`, which you get from a hit or from `ProductId::from_url`.
- `Config::with_cookies` and `Config::with_shopee_affiliate` attach your session or API credentials.
- Every failure is a `ScrapeError` variant you can match on.

The design and its trade-offs are written up in [docs/design.md](docs/design.md).

## Responsible use

- This tool reads **public** product data, the same pages any visitor sees. It does not log in for you, and it does not get around a shop's bot protection.
- Keep the rate limit. The default is one request per second per shop. Lower it only if you have the shop's permission.
- Each marketplace has terms of service. Checking that your use fits them, and any law that applies to you, is your job.
- Cookies and API secrets are yours. Do not use someone else's account.

## Development

```bash
cargo test                # offline: unit, CLI, and doc tests
cargo test -- --ignored   # only the live test against tokopedia.com
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

CI runs the format check, clippy, and the offline tests on every push. The live test is not part of CI, so a change on Tokopedia's side shows up only when someone runs it.

```text
src/
  main.rs            command line: arguments, hints, exit codes
  output.rs          json / jsonl / csv / table rendering
  lib.rs             public API
  catalog.rs         search, search_many, product
  config.rs          mode, cookies, credentials, retries
  domain.rs          Search, ProductId, SearchHit, Product, …
  transport.rs       rate limit, retries, the one place that sends HTTP
  marketplace/       one module per shop: build a request, parse an answer
fixtures/            sample responses, compiled into the binary
```

Adding a shop is one new module under `src/marketplace/` and one line in the marketplace list.

The Tokopedia fixtures are trimmed captures of real responses. The Shopee and Blibli fixtures are written from the documented shape of those APIs.
