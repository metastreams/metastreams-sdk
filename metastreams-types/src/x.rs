//! The X read and stream: the post object, its parts, the author list and the query.
//! <https://docs.metastreams.io> documents `GET /v1/x` and the `x.posts` channel.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};
use utoipa::openapi::schema::Object;
use utoipa::{IntoParams, ToSchema};

use crate::schema::{enum_values, open_enumeration};
use crate::time::UnixMilliseconds;

/// Posts per page when a query names no `limit`.
pub const X_LIMIT_DEFAULT: u32 = 50;

/// Most posts one page holds.
pub const X_LIMIT_MAX: u32 = 100;

/// Longest X handle, without the `@`.
const HANDLE_MAX: usize = 15;

/// Most digits an X user id has: the digits of `u64::MAX`.
const ID_MAX_DIGITS: usize = 20;

/// One X account a request names: its numeric user id, or its handle.
/// [`XQuery::authors`] says how a value reads as one or the other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum XAuthor {
    /// The numeric X user id.
    Id(String),
    /// The handle, in lower case and without `@`.
    Handle(String),
}

impl FromStr for XAuthor {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let raw = raw.trim();
        let handle = match raw.strip_prefix('@') {
            Some(handle) => handle,
            None if is_id(raw) => return Ok(Self::Id(raw.to_owned())),
            None => raw,
        };
        let valid = (1..=HANDLE_MAX).contains(&handle.len())
            && handle.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return Err(format!("`{raw}` is not an X user id or handle"));
        }
        Ok(Self::Handle(handle.to_ascii_lowercase()))
    }
}

/// Whether `raw` is digits only, as many as an X user id has.
fn is_id(raw: &str) -> bool {
    (1..=ID_MAX_DIGITS).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_digit())
}

impl fmt::Display for XAuthor {
    /// Writes the value [`XAuthor::from_str`] reads back: an id bare, a handle behind `@`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => f.write_str(id),
            Self::Handle(handle) => write!(f, "@{handle}"),
        }
    }
}

impl Serialize for XAuthor {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for XAuthor {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// Query for `GET /v1/x`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct XQuery {
    /// The accounts to read, CSV of 1 to 100 values.
    /// A value of digits only is a numeric X user id. Any other value is a handle, with or without `@`.
    /// A handle of digits only therefore needs its `@`.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = String, required = true, example = "elonmusk,@jack,44196397")]
    pub authors: Option<Vec<XAuthor>>,
    /// Kinds to keep, CSV. Absent keeps every kind.
    #[serde(default, with = "crate::csv", skip_serializing_if = "Option::is_none")]
    #[param(value_type = Option<String>, example = "post,quote")]
    pub kinds: Option<Vec<UiXPostKind>>,
    /// Earliest `createdAt` kept, inclusive. A post with no `createdAt` uses the time it was fetched.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_at: Option<UnixMilliseconds>,
    /// Posts per page, clamped to 1-100; 50 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
    /// Opaque cursor from the previous page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl XQuery {
    /// Posts per page.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit.unwrap_or(X_LIMIT_DEFAULT).clamp(1, X_LIMIT_MAX)
    }
}

/// One page of `GET /v1/x`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXPosts {
    /// The posts, newest first.
    pub posts: Vec<UiXPost>,
    /// Each named handle that no tracked account has posted under, in lower case without `@`,
    /// sorted.
    pub unresolved: Vec<String>,
    /// Cursor for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
    /// Whether a next page exists.
    pub has_more: bool,
}

/// What an X post is.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    Display,
    EnumString,
    ToSchema,
)]
#[serde(rename_all = "camelCase")]
#[strum(serialize_all = "camelCase")]
pub enum UiXPostKind {
    /// An original post.
    Post,
    /// A reply. `referencedPost` is the post it answers.
    Reply,
    /// A repost. `referencedPost` is the reposted post.
    Repost,
    /// A quote. `referencedPost` is the quoted post.
    Quote,
    /// The account followed another. `followedAccount` is that account.
    Follow,
    /// The account pinned a post. `referencedPost` is the pinned post.
    Pin,
    /// The account deleted a post. `referencedPost` is the deleted post.
    Delete,
}

/// One X post, or one follow, pin or deletion by its author.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXPost {
    /// The X post id, or a stable id for a follow, pin or deletion.
    pub id: String,
    /// What the post is.
    pub kind: UiXPostKind,
    /// When X says the post was created; `null` when X did not say.
    pub created_at: Option<UnixMilliseconds>,
    /// The account that posted.
    pub author: UiXAuthor,
    /// The post text.
    pub text: String,
    /// The language code, when X reports one.
    pub lang: Option<String>,
    /// The attached media.
    pub media: Vec<UiXMedia>,
    /// The engagement counts.
    pub metrics: UiXMetrics,
    /// The token addresses that the text names, or that a quoted or reposted post's text names.
    pub tokens: Vec<String>,
    /// The post that `kind` points at; `null` for a `post` or a `follow`.
    pub referenced_post: Option<UiXReferencedPost>,
    /// The account a `follow` followed; `null` for every other kind.
    pub followed_account: Option<UiXAccount>,
}

/// The account that wrote a post.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXAuthor {
    /// The numeric X user id. It never changes.
    pub id: String,
    /// The handle without `@`. The account can change it.
    pub handle: String,
    /// The display name.
    pub name: String,
    /// The avatar image URL, when set.
    pub avatar_url: Option<String>,
    /// Whether X shows the account as verified.
    pub verified: bool,
}

/// An account a post points at. Each field is `null` where X did not say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXAccount {
    /// The numeric X user id.
    pub id: Option<String>,
    /// The handle without `@`.
    pub handle: Option<String>,
    /// The display name.
    pub name: Option<String>,
    /// The avatar image URL.
    pub avatar_url: Option<String>,
    /// Whether X shows the account as verified.
    pub verified: Option<bool>,
}

/// A post another post points at. Each field is empty where X did not say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXReferencedPost {
    /// The X post id.
    pub id: Option<String>,
    /// The account that wrote it.
    pub author: UiXAccount,
    /// The post text.
    pub text: Option<String>,
    /// When X says the post was created.
    pub created_at: Option<UnixMilliseconds>,
    /// The attached media.
    pub media: Vec<UiXMedia>,
}

/// The engagement counts of one X post; `null` when X reports none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXMetrics {
    /// Likes.
    pub likes: Option<u64>,
    /// Reposts.
    pub reposts: Option<u64>,
    /// Replies.
    pub replies: Option<u64>,
    /// Quote posts.
    pub quotes: Option<u64>,
    /// Views.
    pub views: Option<u64>,
    /// Bookmarks.
    pub bookmarks: Option<u64>,
}

/// The kind of one media attachment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiXMediaKind {
    /// A picture.
    Image,
    /// A video.
    Video,
    /// An animated GIF.
    Gif,
    /// A media kind this build does not name.
    #[serde(other)]
    Unknown,
}

/// One media attachment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiXMedia {
    /// The kind of media.
    #[schema(schema_with = open_media_kind)]
    pub kind: UiXMediaKind,
    /// The media URL.
    pub url: String,
    /// The preview image URL, when X gives one.
    pub preview_url: Option<String>,
}

/// The published media `kind` schema: an open string, since X adds media kinds.
fn open_media_kind() -> Object {
    open_enumeration(
        "The kind of media. This is an open enumeration: keep a value you do not recognize.",
        enum_values::<UiXMediaKind>(),
    )
}

/// `x.posts` filter. Each key narrows; an absent key keeps every post.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct XPostsFilter {
    /// The accounts to keep, each a numeric X user id or a handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authors: Option<Vec<XAuthor>>,
    /// The kinds to keep.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<UiXPostKind>>,
    /// Keep a post whose `tokens` holds one of these addresses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<String>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_read_as_an_id_and_everything_else_as_a_handle() {
        let parse = |raw: &str| raw.parse::<XAuthor>();
        assert_eq!(parse("44196397"), Ok(XAuthor::Id("44196397".into())));
        assert_eq!(parse("@ElonMusk"), Ok(XAuthor::Handle("elonmusk".into())));
        assert_eq!(parse("ElonMusk"), Ok(XAuthor::Handle("elonmusk".into())));
        assert_eq!(parse("@12345"), Ok(XAuthor::Handle("12345".into())));
        for bad in ["", "@", "a-b", "@sixteen_chars_xx", "123456789012345678901"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for value in [XAuthor::Id("1".into()), XAuthor::Handle("12345".into())] {
            assert_eq!(parse(&value.to_string()), Ok(value));
        }
    }
}
