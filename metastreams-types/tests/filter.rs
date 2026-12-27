//! The bounds of the stream filters, through their public parse and `validate`.

use metastreams_types::filter::{TokenFilter, TradeFilter};
use serde_json::{Value, json};

/// The filter refuses a launchpad or venue list over its bound. The refusal names that bound.
#[test]
fn a_filter_refuses_a_venue_list_over_its_bound() {
    let token = |filter| serde_json::from_value::<TokenFilter>(filter).expect("parses").validate();
    let trade = |filter| serde_json::from_value::<TradeFilter>(filter).expect("parses").validate();
    let over = vec!["x"; TokenFilter::MAX_VENUE_NAMES + 1];
    let lists = json!({ "protocols": over, "dexes": over, "graduatedToDexes": over });
    let mut both_sides = lists.clone();
    both_sides["exclude"] = lists;
    let venues = "Name at most 1000 values.";
    let cases: [(_, &[(&str, &str)]); 3] = [
        (
            token(both_sides),
            &[
                ("protocols", venues),
                ("dexes", venues),
                ("graduatedToDexes", venues),
                ("exclude.protocols", venues),
                ("exclude.dexes", venues),
                ("exclude.graduatedToDexes", venues),
            ],
        ),
        (
            trade(json!({ "dexes": over, "launchpads": over })),
            &[("dexes", venues), ("launchpads", venues)],
        ),
        (
            token(json!({ "protocols": over, "socials": vec!["twitter"; 101] })),
            &[("protocols", venues), ("socials", "Name at most 100 values.")],
        ),
    ];
    for (verdict, refused) in cases {
        let details = verdict.expect_err("over").details.expect("details");
        let refused: Vec<Value> = refused
            .iter()
            .map(|(field, message)| json!({ "field": field, "message": message }))
            .collect();
        assert_eq!(details, json!(refused));
    }
}
