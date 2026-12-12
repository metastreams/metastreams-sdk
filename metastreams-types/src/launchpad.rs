//! The launchpads read: launches, graduations and USD volume per launchpad over whole UTC days.
//! <https://docs.metastreams.io> documents `GET /v1/launchpads`.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::chain::SpotChain;
use crate::decimal::Decimal;
use crate::time::UnixMilliseconds;

/// Query for `GET /v1/launchpads`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchpadsQuery {
    /// Chains to cover, as comma-separated chain slugs. Absent means every spot chain.
    #[serde(default, with = "crate::csv::chains", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "solana")]
    pub chains: Option<Vec<SpotChain>>,
    /// Window to cover: `1d`, `7d` or `30d`. `7d` when absent.
    #[serde(default)]
    pub period: LaunchpadPeriod,
}

/// Window a launchpads read covers: whole UTC days that end at the start of the current UTC day.
/// The prior window is the same length, immediately before it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum LaunchpadPeriod {
    /// The last whole UTC day. Its volume bars are one hour each.
    #[serde(rename = "1d")]
    OneDay,
    /// The last 7 whole UTC days. Its volume bars are one day each.
    #[default]
    #[serde(rename = "7d")]
    SevenDays,
    /// The last 30 whole UTC days. Its volume bars are one day each.
    #[serde(rename = "30d")]
    ThirtyDays,
}

/// Launches, graduations and USD volume per launchpad (`GET /v1/launchpads`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiLaunchpads {
    /// The chains the figures cover. A launchpad on several of them is one entry.
    pub chains: Vec<SpotChain>,
    /// The window the figures cover.
    pub period: LaunchpadPeriod,
    /// Tokens created off a launchpad in the window.
    pub off_launchpad_launches: u64,
    /// Each launchpad that launched or traded in the window or the prior window,
    /// largest `volumeUsd` first.
    pub launchpads: Vec<UiLaunchpad>,
}

/// One launchpad's launches, graduations and USD volume over the window. The volume counts only
/// trades on the launchpad's own venues, so a graduated token's trades on another DEX are not in it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiLaunchpad {
    /// The launchpad, as a token's `launchpad` names it. A new launchpad can appear at any time.
    #[schema(examples("pumpfun", "bonk"))]
    pub launchpad: String,
    /// Tokens created in the window.
    pub launches: u64,
    /// Tokens that graduated in the window, whenever they were created.
    pub graduations: u64,
    /// Graduations as a percent of launches; `null` when nothing launched. A graduation can come
    /// from a token created before the window, so the ratio can exceed 100.
    #[schema(value_type = Option<Decimal>, examples("1.75"))]
    pub graduation_ratio_pct: Option<Decimal>,
    /// The same ratio over the prior window; `null` when nothing launched in it.
    #[schema(value_type = Option<Decimal>, examples("1.64"))]
    pub prev_graduation_ratio_pct: Option<Decimal>,
    /// USD value traded on its venues in the window, summed over the chains.
    #[schema(value_type = Decimal, examples("1512880829.39"))]
    pub volume_usd: Decimal,
    /// USD value traded on its venues in the prior window.
    #[schema(value_type = Decimal, examples("1720112003.10"))]
    pub prev_volume_usd: Decimal,
    /// USD volume per bar, oldest first: one bar per UTC hour for `1d`, one per UTC day otherwise.
    /// Every launchpad has a bar for each hour or day of the window, `"0"` when it traded nothing.
    pub volume_bars: Vec<UiLaunchpadBar>,
}

/// One launchpad's USD volume in one bar.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiLaunchpadBar {
    /// The instant the bar starts.
    pub starts_at: UnixMilliseconds,
    /// USD value traded on its venues in the bar.
    #[schema(value_type = Decimal, examples("284200000.00"))]
    pub volume_usd: Decimal,
}
