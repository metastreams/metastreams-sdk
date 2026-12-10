//! Typed client for the Metastreams market-data API; see [`MetastreamsProvider`].
//! [`MetastreamsProvider::connect`] opens the stream socket; [`StreamRoute`] picks its path.
//! [`MetastreamsProvider::connect_signer`] opens a signer socket, which takes the sign requests.

mod constants;
mod error;
mod provider;
mod signer;
mod socket;
mod stream;

pub use metastreams_types as types;
pub use metastreams_types::address::MultiChainAddress;
pub use metastreams_types::candle::{CandleDenomination, CandleMetric, Timeframe};
pub use metastreams_types::chain::SpotChain;
pub use metastreams_types::discovery::SpotSortField;
pub use metastreams_types::discovery::filters::SpotTokenFilters;
pub use metastreams_types::sort::SortOrder;
pub use metastreams_types::time::UnixMilliseconds;
pub use metastreams_types::trending::TrendingWindow;

pub use uuid::Uuid;

pub use constants::BASE_URL;
pub use error::{MetastreamsError, Result};
pub use provider::{MetastreamsProvider, StreamRoute};
pub use signer::{SignerAnswers, SignerConnection, SignerEvent};
pub use socket::{CloseReason, LostCause};
pub use stream::{CandleOptions, Event, StreamConnection, SubscriptionStream};
