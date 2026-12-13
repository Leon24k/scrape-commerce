use std::time::Duration;

use clap::{Parser, Subcommand};
use scrape_commerce::{
    Catalog, Config, Limit, Marketplace, Product, ProductId, Query, ScrapeError, SearchHit,
};

const DEFAULT_USER_AGENT: &str = "scrape-commerce/0.1";

#[derive(Parser)]
#[command(
    name = "scrape-commerce",
    about = "Search and fetch public product data from Tokopedia, Shopee, and Blibli"
)]
struct Cli {
    /// Send live HTTP. The default reads compiled-in fixtures.
    #[arg(long, global = true)]
    live: bool,

    #[arg(long, global = true, default_value = DEFAULT_USER_AGENT)]
    user_agent: String,

    /// Minimum spacing between live requests for one marketplace, in milliseconds.
    #[arg(long, global = true, default_value_t = 1000)]
    rate_limit_ms: u64,

    /// Your own logged-in browser session for the requested marketplace: a file holding
    /// the Cookie header or a Netscape cookies.txt export. Used with --live.
    #[arg(
        long,
        global = true,
        env = "SCRAPE_COMMERCE_COOKIE_FILE",
        value_name = "PATH"
    )]
    cookie_file: Option<std::path::PathBuf>,

    /// Write a readable table to stderr. JSON still goes to stdout.
    #[arg(long, global = true)]
    pretty: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Search one marketplace.
    Search {
        #[arg(long, value_parser = clap::value_parser!(Marketplace))]
        marketplace: Marketplace,
        #[arg(long)]
        query: String,
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u16).range(1..=100))]
        limit: u16,
    },
    /// Fetch one product by marketplace id.
    Product {
        #[arg(long, value_parser = clap::value_parser!(Marketplace))]
        marketplace: Marketplace,
        #[arg(long)]
        id: String,
    },
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let hints = Hints {
        default_agent: cli.user_agent == DEFAULT_USER_AGENT,
        has_cookies: cli.cookie_file.is_some(),
    };
    if let Err(err) = run(cli).await {
        eprintln!("{err}");
        if let Some(hint) = hints.for_error(err.as_ref()) {
            eprintln!("hint: {hint}");
        }
        std::process::exit(1);
    }
}

struct Hints {
    default_agent: bool,
    has_cookies: bool,
}

impl Hints {
    fn for_error(&self, err: &(dyn std::error::Error + 'static)) -> Option<&'static str> {
        match err.downcast_ref::<ScrapeError>()? {
            ScrapeError::Timeout { .. } if self.default_agent => {
                Some("some shops drop requests without a browser user agent; pass --user-agent")
            }
            ScrapeError::Blocked { .. } if !self.has_cookies => Some(
                "this is usually a bot challenge; a logged-in session may help, see --cookie-file",
            ),
            _ => None,
        }
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let interval = Duration::from_millis(cli.rate_limit_ms);
    let config = if cli.live {
        Config::live(&cli.user_agent, interval)?
    } else {
        Config::fixture(&cli.user_agent, interval)?
    };
    let marketplace = match &cli.command {
        Command::Search { marketplace, .. } | Command::Product { marketplace, .. } => *marketplace,
    };
    let config = match cli.cookie_file.as_deref().filter(|_| cli.live) {
        Some(path) => {
            let cookies = std::fs::read_to_string(path)
                .map_err(|err| format!("cannot read cookie file {}: {err}", path.display()))?;
            match config.clone().with_cookies(marketplace, &cookies) {
                // A browser export covers many sites. One without this shop is not an error.
                Err(ScrapeError::NoCookies { .. }) if cookies.contains('\t') => {
                    eprintln!("note: {} has no {marketplace} cookies", path.display());
                    config
                }
                other => other?,
            }
        }
        None => config,
    };
    let catalog = Catalog::new(config);

    match cli.command {
        Command::Search {
            marketplace,
            query,
            limit,
        } => {
            let query = Query::try_new(&query)?;
            let limit = Limit::new(limit)?;
            let hits = catalog.search(marketplace, &query, limit).await?;
            println!("{}", serde_json::to_string(&hits)?);
            if cli.pretty {
                print_hits(&hits);
            }
        }
        Command::Product { marketplace, id } => {
            let id = ProductId::try_new(marketplace, &id)?;
            let product = catalog.product(&id).await?;
            println!("{}", serde_json::to_string(&product)?);
            if cli.pretty {
                print_product(&product);
            }
        }
    }
    Ok(())
}

fn print_hits(hits: &[SearchHit]) {
    let rows = hits
        .iter()
        .map(|hit| {
            vec![
                hit.id().marketplace().to_string(),
                hit.id().as_str().to_owned(),
                hit.title().to_owned(),
                hit.price().rupiah().to_string(),
            ]
        })
        .collect::<Vec<_>>();
    eprint_table(&["marketplace", "id", "title", "price_idr"], &rows);
}

fn print_product(product: &Product) {
    let rows = vec![vec![
        product.id().marketplace().to_string(),
        product.id().as_str().to_owned(),
        product.title().to_owned(),
        product.price().rupiah().to_string(),
        product.seller().to_owned(),
    ]];
    eprint_table(
        &["marketplace", "id", "title", "price_idr", "seller"],
        &rows,
    );
}

fn eprint_table(header: &[&str], rows: &[Vec<String>]) {
    let mut widths: Vec<usize> = header.iter().map(|cell| cell.chars().count()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            if index < widths.len() {
                widths[index] = widths[index].max(cell.chars().count());
            }
        }
    }
    let render = |cells: &[String]| -> String {
        cells
            .iter()
            .enumerate()
            .map(|(index, cell)| format!("{cell:<width$}", width = widths[index]))
            .collect::<Vec<_>>()
            .join("  ")
    };
    let header_cells: Vec<String> = header.iter().map(|cell| (*cell).to_owned()).collect();
    eprintln!("{}", render(&header_cells));
    for row in rows {
        eprintln!("{}", render(row));
    }
}
