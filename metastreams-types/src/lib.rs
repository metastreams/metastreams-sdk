//! The Metastreams wire objects.
//!
//! The API server serves the responses and reads the requests; `metastreams-sdk` reads the
//! responses and writes the requests.
//! <https://docs.metastreams.io> documents the contract they implement.

pub mod address;
pub mod balance;
pub mod candle;
pub mod chain;
pub mod condition;
pub mod connect;
mod csv;
pub mod decimal;
pub mod discovery;
pub mod error;
pub mod fast_swap;
pub mod filter;
pub mod launchpad;
pub mod money;
pub mod native_price;
pub mod order;
pub mod perps;
pub mod portfolio;
pub mod position;
pub mod rwa;
pub mod schema;
pub mod search;
pub mod session;
pub mod signer;
pub mod sort;
pub mod strategy;
pub mod stream;
pub mod thesis;
pub mod time;
pub mod token;
pub mod trade;
pub mod transfer;
pub mod trending;
pub mod x;
