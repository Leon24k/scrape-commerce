mod output;

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use clap::{Parser, Subcommand};
use scrape_commerce::{
    Catalog, Config, Idr, Limit, Marketplace, Page, ProductId, Query, ScrapeError, Search, Sort,
    sort_hits,
};

use output::Format;

/// Tokopedia drops requests that do not come from a browser, so live mode
/// introduces itself as one unless told otherwise.
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const OFFLINE_USER_AGENT: &str = concat!("scrape-commerce/", env!("CARGO_PKG_VERSION"));

const SHOPEE_APP_ID: &str = "SHOPEE_AFFILIATE_APP_ID";
const SHOPEE_SECRET: &str = "SHOPEE_AFFILIATE_SECRET";

const EXAMPLES: &str = "\
Examples:
  scrape-commerce search -m tokopedia -q keyboard --format table
  scrape-commerce --live search -m tokopedia -q 'kopi arabika' --sort price-asc --max-price 100000
  scrape-commerce --live search -m all -q mouse --format csv -o mouse.csv
  scrape-commerce --live product --url https://www.tokopedia.com/<shop>/<product>

Without --live every command reads built-in sample data and opens no connection.";

#[derive(Parser)]
#[command(
    name = "scrape-commerce",
    version,
    about = "Search and fetch public product data from Tokopedia, Shopee, and Blibli",
    after_help = EXAMPLES
)]
struct Cli {
    /// Send real requests. Without it, commands read built-in sample data.
    #[arg(long, global = true, help_heading = "Global options")]
    live: bool,

    /// User agent for live requests. Defaults to a desktop browser.
    #[arg(
        long,
        global = true,
        help_heading = "Global options",
        value_name = "STRING"
    )]
    user_agent: Option<String>,

    /// Minimum spacing between live requests to one marketplace, in milliseconds.
    #[arg(
        long,
        global = true,
        help_heading = "Global options",
        default_value_t = 1000,
        value_name = "MS"
    )]
    rate_limit_ms: u64,

    /// How many times to resend after a rate limit, server error, or dropped connection.
    #[arg(long, global = true, help_heading = "Global options", default_value_t = Config::DEFAULT_RETRIES, value_name = "N")]
    retries: u8,

    /// Your own logged-in browser session: a file holding the Cookie header or a
    /// Netscape cookies.txt export. Read only with --live.
    #[arg(
        long,
        global = true,
        help_heading = "Global options",
        env = "SCRAPE_COMMERCE_COOKIE_FILE",
        value_name = "PATH"
    )]
    cookie_file: Option<PathBuf>,

    /// Output format.
    #[arg(long, short = 'f', global = true, help_heading = "Global options", value_enum, default_value_t = Format::Json)]
    format: Format,

    /// Write the result to this file instead of stdout.
    #[arg(
        long,
        short = 'o',
        global = true,
        help_heading = "Global options",
        value_name = "PATH"
    )]
    output: Option<PathBuf>,

    /// Also print a table to stderr. The chosen format still goes to stdout.
    #[arg(long, global = true, help_heading = "Global options")]
    pretty: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Search one marketplace, several, or all of them.
    Search {
        /// tokopedia, shopee, blibli, or all. Repeat or separate with commas.
        #[arg(long, short = 'm', required = true, value_delimiter = ',')]
        marketplace: Vec<Shops>,
        /// What to search for.
        #[arg(long, short = 'q')]
        query: String,
        /// Results per marketplace.
        #[arg(long, short = 'n', default_value_t = Limit::DEFAULT.get(), value_parser = clap::value_parser!(u16).range(1..=100))]
        limit: u16,
        /// Result page, counted from 1.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..=500))]
        page: u16,
        /// relevance, price-asc, or price-desc.
        #[arg(long, default_value = "relevance")]
        sort: Sort,
        /// Lowest price to keep, in rupiah.
        #[arg(long, value_name = "RUPIAH")]
        min_price: Option<u64>,
        /// Highest price to keep, in rupiah.
        #[arg(long, value_name = "RUPIAH")]
        max_price: Option<u64>,
    },
    /// Fetch one product by its page address, or by marketplace and id.
    Product {
        /// The product page address. The marketplace is read from it.
        #[arg(long, conflicts_with_all = ["marketplace", "id"])]
        url: Option<String>,
        /// tokopedia, shopee, or blibli. Needs --id.
        #[arg(long, short = 'm', requires = "id", required_unless_present = "url")]
        marketplace: Option<Marketplace>,
        /// The id a search hit carries.
        #[arg(long, requires = "marketplace")]
        id: Option<String>,
    },
}

/// One `--marketplace` value: a shop, or every shop.
#[derive(Clone)]
enum Shops {
    All,
    One(Marketplace),
}

impl FromStr for Shops {
    type Err = ScrapeError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        if raw.trim().eq_ignore_ascii_case("all") {
            Ok(Self::All)
        } else {
            Marketplace::from_str(raw).map(Self::One)
        }
    }
}

fn selected(shops: &[Shops]) -> Vec<Marketplace> {
    let mut chosen = Vec::new();
    for shop in shops {
        let named = match shop {
            Shops::All => Marketplace::ALL,
            Shops::One(marketplace) => std::slice::from_ref(marketplace),
        };
        for marketplace in named {
            if !chosen.contains(marketplace) {
                chosen.push(*marketplace);
            }
        }
    }
    chosen
}

type Failure = Box<dyn std::error::Error>;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let mut hints = Hints {
        custom_agent: cli.user_agent.is_some(),
        ..Hints::default()
    };
    if let Err(err) = run(cli, &mut hints).await {
        eprintln!("{err}");
        if let Some(hint) = err
            .downcast_ref::<ScrapeError>()
            .and_then(|err| hints.for_error(err))
        {
            eprintln!("hint: {hint}");
        }
        std::process::exit(1);
    }
}

/// Advice that depends on what the user already supplied.
#[derive(Default)]
struct Hints {
    custom_agent: bool,
    /// The shops a session cookie is sent to.
    cookies: Vec<Marketplace>,
    shopee_api: bool,
}

impl Hints {
    fn for_error(&self, err: &ScrapeError) -> Option<&'static str> {
        match err {
            ScrapeError::Timeout { .. } if self.custom_agent => Some(
                "some shops drop user agents that are not a browser; leave out --user-agent to use the built-in one",
            ),
            ScrapeError::Blocked {
                marketplace: Marketplace::Shopee,
                ..
            } if !self.shopee_api => Some(
                "Shopee guards its web API; set SHOPEE_AFFILIATE_APP_ID and SHOPEE_AFFILIATE_SECRET to use its official API",
            ),
            ScrapeError::Blocked { marketplace, .. }
                if !self.shopee_api_serves(*marketplace) && !self.cookies.contains(marketplace) =>
            {
                Some(
                    "this is usually a bot challenge; a logged-in session may help, see --cookie-file",
                )
            }
            _ => None,
        }
    }

    fn shopee_api_serves(&self, marketplace: Marketplace) -> bool {
        self.shopee_api && marketplace == Marketplace::Shopee
    }
}

async fn run(cli: Cli, hints: &mut Hints) -> Result<(), Failure> {
    let marketplaces = match &cli.command {
        Command::Search { marketplace, .. } => selected(marketplace),
        Command::Product { url: Some(url), .. } => vec![ProductId::from_url(url)?.marketplace()],
        Command::Product { marketplace, .. } => marketplace.iter().copied().collect(),
    };
    let catalog = Catalog::new(config(&cli, &marketplaces, hints)?);

    let (text, table) = match cli.command {
        Command::Search {
            query,
            limit,
            page,
            sort,
            min_price,
            max_price,
            ..
        } => {
            let search = Search::new(Query::try_new(&query)?)
                .limit(Limit::new(limit)?)
                .page(Page::new(page)?)
                .sort(sort)
                .price_range(
                    min_price.map(Idr::from_rupiah),
                    max_price.map(Idr::from_rupiah),
                )?;
            for marketplace in &marketplaces {
                if let Some(parts) = catalog.left_to_the_page(*marketplace, &search) {
                    eprintln!(
                        "note: {marketplace} is not asked for the {parts}, which then apply only within the page it returns"
                    );
                }
            }
            let mut hits = Vec::new();
            let mut failures = Vec::new();
            for (marketplace, result) in catalog.search_many(&marketplaces, &search).await {
                match result {
                    Ok(found) => hits.extend(found),
                    Err(err) => failures.push((marketplace, err)),
                }
            }
            // One shop failing is fatal only when it was the only shop asked.
            if failures.len() == marketplaces.len()
                && let Some((_, err)) = failures.pop()
            {
                if marketplaces.len() > 1 {
                    eprintln!("no marketplace answered; the last error follows");
                }
                return Err(err.into());
            }
            for (marketplace, err) in &failures {
                eprintln!("warning: skipped {marketplace}: {err}");
                if let Some(hint) = hints.for_error(err) {
                    eprintln!("hint: {hint}");
                }
            }
            sort_hits(&mut hits, sort);
            (
                output::hits(&hits, cli.format)?,
                output::hits(&hits, Format::Table)?,
            )
        }
        Command::Product {
            url,
            marketplace,
            id,
        } => {
            let id = match (url, marketplace, id) {
                (Some(url), ..) => ProductId::from_url(&url)?,
                (None, Some(marketplace), Some(id)) => ProductId::try_new(marketplace, &id)?,
                _ => return Err("pass --url, or --marketplace with --id".into()),
            };
            let product = catalog.product(&id).await?;
            (
                output::product(&product, cli.format)?,
                output::product(&product, Format::Table)?,
            )
        }
    };

    match &cli.output {
        Some(path) => std::fs::write(path, format!("{text}\n"))
            .map_err(|err| format!("cannot write {}: {err}", path.display()))?,
        None => println!("{text}"),
    }
    if cli.pretty {
        eprintln!("{table}");
    }
    Ok(())
}

fn config(cli: &Cli, marketplaces: &[Marketplace], hints: &mut Hints) -> Result<Config, Failure> {
    let interval = Duration::from_millis(cli.rate_limit_ms);
    if !cli.live {
        return Ok(Config::fixture(OFFLINE_USER_AGENT, interval)?);
    }
    let agent = cli.user_agent.as_deref().unwrap_or(BROWSER_USER_AGENT);
    let mut config = Config::live(agent, interval)?.retries(cli.retries);

    // Shopee's credentials matter only to a command that reaches Shopee.
    if marketplaces.contains(&Marketplace::Shopee) {
        let credentials = [SHOPEE_APP_ID, SHOPEE_SECRET].map(|name| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
        });
        config = match credentials {
            [Some(app_id), Some(secret)] => {
                hints.shopee_api = true;
                config.with_shopee_affiliate(&app_id, &secret)?
            }
            [None, None] => config,
            _ => {
                return Err(
                    format!("set both {SHOPEE_APP_ID} and {SHOPEE_SECRET}, or neither").into(),
                );
            }
        };
    }

    if let Some(path) = &cli.cookie_file {
        config = with_cookie_file(config, path, marketplaces, hints)?;
    }
    Ok(config)
}

fn with_cookie_file(
    mut config: Config,
    path: &Path,
    marketplaces: &[Marketplace],
    hints: &mut Hints,
) -> Result<Config, Failure> {
    let cookies = std::fs::read_to_string(path)
        .map_err(|err| format!("cannot read cookie file {}: {err}", path.display()))?;
    // A browser export names the site of every cookie. A bare Cookie header does not.
    let is_export = cookies.contains('\t');
    if !is_export && marketplaces.len() > 1 {
        return Err(
            "a Cookie header belongs to one shop; name one --marketplace, or use a cookies.txt export"
                .into(),
        );
    }
    for marketplace in marketplaces {
        config = match config.clone().with_cookies(*marketplace, &cookies) {
            // An export of one shop's cookies is still fine for a search of several.
            Err(ScrapeError::NoCookies { .. }) if is_export => {
                eprintln!(
                    "note: {} has no {marketplace} cookies; {marketplace} is asked without a session",
                    path.display()
                );
                config
            }
            other => {
                hints.cookies.push(*marketplace);
                other?
            }
        };
    }
    Ok(config)
}
