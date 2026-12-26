//! [`UiPlatform`], the terminals and listings attached to a token, a wallet, or a trade.

use serde::{Deserialize, Serialize};
use strum::{EnumIter, IntoEnumIterator, IntoStaticStr};
use utoipa::ToSchema;

use crate::time::UnixMilliseconds;

/// Each platform by the `platform_name` a trade row carries for it.
const PLATFORM_NAMES: [(&str, UiPlatform); 27] = [
    ("Axiom", UiPlatform::Axiom),
    ("Banana Gun", UiPlatform::BananaGun),
    ("Bloom", UiPlatform::Bloom),
    ("BONKbot", UiPlatform::Bonkbot),
    ("BtcTurk", UiPlatform::BtcTurk),
    ("BullX", UiPlatform::BullX),
    ("Click", UiPlatform::Click),
    ("GMGN", UiPlatform::Gmgn),
    ("Lucky Block", UiPlatform::LuckyBlock),
    ("Maestro", UiPlatform::Maestro),
    ("Manifold Trading", UiPlatform::ManifoldTrading),
    ("MEVX", UiPlatform::Mevx),
    ("Mintech", UiPlatform::Mintech),
    ("Nighthawk", UiPlatform::Nighthawk),
    ("Nova", UiPlatform::Nova),
    ("OX.FUN", UiPlatform::OxFun),
    ("Padre", UiPlatform::Padre),
    ("PepeBoost", UiPlatform::PepeBoost),
    ("Phantom", UiPlatform::Phantom),
    ("Photon", UiPlatform::Photon),
    ("SexBotSolana", UiPlatform::SexBotSolana),
    ("Shuriken", UiPlatform::Shuriken),
    ("SOL Sniper Bot", UiPlatform::SolSniperBot),
    ("Sol Trading Bot", UiPlatform::SolTradingBot),
    ("Trojan", UiPlatform::Trojan),
    ("fomo", UiPlatform::Fomo),
    ("pump", UiPlatform::PumpApp),
];

/// A platform attached to a token, a wallet, or a trade.
///
/// The fieldless variants are trading terminals, each described by its display name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema, EnumIter, IntoStaticStr)]
#[serde(tag = "platform", rename_all = "camelCase")]
#[strum(serialize_all = "camelCase")]
pub enum UiPlatform {
    /// fomo.family, the terminal that routed the trade. The trader's profile is the `fomo`
    /// element of `identities`.
    Fomo,
    /// A token's DexScreener listing; present only while its profile is paid.
    #[serde(rename_all = "camelCase")]
    DexScreener {
        /// Whether the token's DexScreener profile is paid.
        is_paid: bool,
        /// Earliest profile payment time.
        paid_at: Option<UnixMilliseconds>,
    },
    /// Axiom.
    Axiom,
    /// "Banana Gun".
    BananaGun,
    /// Bloom.
    Bloom,
    /// "BONKbot".
    Bonkbot,
    /// BtcTurk.
    BtcTurk,
    /// BullX.
    BullX,
    /// "click".
    // Identified by its fee vault.
    Click,
    /// "GMGN".
    Gmgn,
    /// "Lucky Block".
    LuckyBlock,
    /// Maestro.
    Maestro,
    /// "Manifold Trading".
    ManifoldTrading,
    /// "MEVX".
    Mevx,
    /// Mintech.
    Mintech,
    /// Nighthawk.
    Nighthawk,
    /// Nova.
    Nova,
    /// "OX.FUN".
    OxFun,
    /// Padre.
    Padre,
    /// PepeBoost.
    PepeBoost,
    /// Phantom.
    Phantom,
    /// Photon.
    Photon,
    /// Trades placed in the pump.fun app, not on the pump.fun launchpad.
    // Its `platform_name` is `pump`; the tag differs so it cannot read as the launchpad.
    PumpApp,
    /// SexBotSolana.
    SexBotSolana,
    /// Shuriken.
    Shuriken,
    /// "SOL Sniper Bot".
    SolSniperBot,
    /// "Sol Trading Bot".
    SolTradingBot,
    /// Trojan.
    Trojan,
    /// A platform this build does not name. Read-only: the server never sends it.
    #[serde(other, skip_serializing)]
    Unknown,
}

impl UiPlatform {
    /// The platform a trade's `platform_name` names, or `None` for a string no variant covers.
    /// The server produces each name; a new platform appears here when it ships there.
    #[must_use]
    pub fn from_platform_name(name: &str) -> Option<Self> {
        PLATFORM_NAMES
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, platform)| platform.clone())
    }

    /// The `platform_name` a trade row carries for this platform; `None` for `Unknown`.
    #[must_use]
    pub fn platform_name(&self) -> Option<&'static str> {
        PLATFORM_NAMES.iter().find(|(_, platform)| platform == self).map(|(name, _)| *name)
    }

    /// The platform whose wire tag is `tag` in any ASCII case, such as `bullx` for `bullX`.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::iter()
            .find(|platform| platform.tag().is_some_and(|known| known.eq_ignore_ascii_case(tag)))
    }

    /// The platform's wire tag, such as `bullX`; `None` for `Unknown`, which has no tag.
    #[must_use]
    pub fn tag(&self) -> Option<&'static str> {
        match self {
            Self::Unknown => None,
            platform => Some(platform.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_names_its_platform_in_any_ascii_case() {
        for tag in ["axiom", "Axiom", "AXIOM"] {
            assert_eq!(UiPlatform::from_tag(tag), Some(UiPlatform::Axiom), "{tag}");
        }
        for tag in ["bullX", "bullx", "BullX"] {
            assert_eq!(UiPlatform::from_tag(tag), Some(UiPlatform::BullX), "{tag}");
        }
        assert_eq!(UiPlatform::from_tag("not_a_platform"), None);
        assert_eq!(UiPlatform::from_tag("unknown"), None, "the catch-all names no platform");
    }
}
