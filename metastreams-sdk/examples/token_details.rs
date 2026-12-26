//! Reads one token and prints its name, symbol, holder count, security, creator record and pools.
//!
//! `METASTREAMS_API_KEY=... cargo run -p metastreams-sdk --example token_details [address]`

use metastreams_sdk::types::token::TokensQuery;
use metastreams_sdk::{MetastreamsProvider, MultiChainAddress, SpotChain};

const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

#[tokio::main]
async fn main() -> metastreams_sdk::Result<()> {
    let key = std::env::var("METASTREAMS_API_KEY").expect("METASTREAMS_API_KEY is set");
    let address: MultiChainAddress = std::env::args()
        .nth(1)
        .unwrap_or_else(|| USDC.to_owned())
        .parse()
        .expect("a Solana or EVM address");

    let provider = MetastreamsProvider::new(key)?;
    let query = TokensQuery { tokens: vec![address], chains: Some(vec![SpotChain::Solana]) };
    for token in provider.tokens(&query).await? {
        let card = &token.card;
        println!("{} ({}) on {}", card.name, card.symbol, card.chain);
        println!("supply {} across {} pools", token.supply, card.pools.len());
        let holders = &card.holders;
        let proven = if holders.count_proven { "every holder" } else { "a lower bound" };
        println!("{} holders ({proven})", holders.count);
        let scam = if card.security.is_scam { "proven a scam" } else { "not proven a scam" };
        println!("{scam}, {}% of supply held by flagged wallets", card.security.rug_pct);
        if let Some(created) = card.dev_tokens_created {
            let migrated = card.dev_tokens_migrated.map_or("?".to_owned(), |n| n.to_string());
            println!("creator launched {created} tokens, {migrated} migrated");
        }
        for pool in &card.pools {
            println!("  {pool:?}");
        }
    }
    Ok(())
}
