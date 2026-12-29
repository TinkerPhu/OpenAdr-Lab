//! Which VENs an object reaches, and the VEN tags it is reached through.
//!
//! OpenADR 3.1 targets are plain strings. A VEN object carries its own targets, granted by the
//! business logic (User Guide, "BL creates ven object with 'allowed' targets"), and the VTN sends
//! a VEN an event when the event has no targets or shares one with the VEN (`openleadr-vtn`,
//! `retrieve_all_with_client_id`). The lab gives every VEN its own name as a target; any further
//! target is a **tag**, a group the operator named (`feeder-east`), so an event targeted at the
//! tag reaches exactly the VENs carrying it.
//!
//! This module is the BFF's one reading of that rule: every place that asks "does this event
//! reach that VEN" (the fleet's signal bands, a signal's before and after) asks here, with the
//! VEN's targets as the VTN holds them. A VEN's resources' targets are not read: the lab gives
//! resources none.

use std::collections::BTreeMap;

use serde_json::Value;

/// Each VEN's targets, by VEN name, as the VTN's VEN objects carry them.
pub type VenTargets = BTreeMap<String, Vec<String>>;

/// Does an object with `targets` reach a VEN whose own targets are `ven_targets`?
///
/// An empty list means "every VEN" in OpenADR 3.1, not "no VEN", which is the reading that
/// silently hides every open program from every site.
pub fn reaches(targets: &[String], ven_targets: &[String]) -> bool {
    targets.is_empty() || targets.iter().any(|t| ven_targets.contains(t))
}

/// A VEN's targets: those its VEN object carries, or its own name when the VTN has no VEN object
/// by that name (the lab convention the VEN objects follow).
pub fn targets_of(map: &VenTargets, ven: &str) -> Vec<String> {
    map.get(ven)
        .cloned()
        .unwrap_or_else(|| vec![ven.to_string()])
}

/// The VENs of `known` an object with `targets` reaches, in `known`'s order.
pub fn reached_vens(targets: &[String], known: &[String], map: &VenTargets) -> Vec<String> {
    known
        .iter()
        .filter(|v| reaches(targets, &targets_of(map, v)))
        .cloned()
        .collect()
}

/// The map from the VTN's `/vens` rows. A row without a name is skipped; a row without targets
/// has none.
pub fn from_vens(rows: &[Value]) -> VenTargets {
    rows.iter()
        .filter_map(|r| {
            let name = r.get("venName")?.as_str()?.to_string();
            let targets = r
                .get("targets")
                .and_then(Value::as_array)
                .map(|ts| {
                    ts.iter()
                        .filter_map(|t| t.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            Some((name, targets))
        })
        .collect()
}

/// The targets a VEN object gets for `tags`: its own name first, then each tag once, trimmed.
///
/// Refused: an empty tag, and a tag that is another VEN's name, because an event addressed to
/// that VEN would then reach this one too.
pub fn targets_for_tags(
    ven: &str,
    tags: &[String],
    vens: &[String],
) -> Result<Vec<String>, String> {
    let mut targets = vec![ven.to_string()];
    for tag in tags {
        let tag = tag.trim();
        if tag.is_empty() {
            return Err("a tag cannot be empty".into());
        }
        if tag != ven && vens.iter().any(|v| v == tag) {
            return Err(format!("\"{tag}\" is a VEN's name, so it cannot be a tag"));
        }
        if !targets.iter().any(|t| t == tag) {
            targets.push(tag.to_string());
        }
    }
    Ok(targets)
}

/// The VEN targets the VTN holds now, through the BFF's VEN cache. A failed read gives an empty
/// map, where every VEN falls back to its own name (`targets_of`): tags are then not honoured,
/// which the caller's log line says.
pub async fn read(ctx: &crate::AppCtx) -> VenTargets {
    match crate::routes::cached_collection(
        &ctx.business,
        ctx,
        "vens",
        "/vens",
        ctx.config.cache_ttl_vens,
        None,
    )
    .await
    {
        Ok(Value::Array(rows)) => from_vens(&rows),
        Ok(_) => VenTargets::new(),
        Err(e) => {
            tracing::warn!(error = %e.0, "VEN targets: could not list VENs, tags are not honoured");
            VenTargets::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn reaches_every_ven_with_no_targets_and_a_ven_sharing_one_otherwise() {
        assert!(reaches(&[], &s(&["ven-1"])));
        assert!(reaches(&s(&["feeder-east"]), &s(&["ven-2", "feeder-east"])));
        assert!(reaches(&s(&["ven-2"]), &s(&["ven-2", "feeder-east"])));
        assert!(!reaches(&s(&["feeder-east"]), &s(&["ven-1"])));
    }

    #[test]
    fn reached_vens_of_a_tag_are_the_vens_carrying_it_and_an_unknown_ven_is_reached_by_its_name() {
        let map = from_vens(&[
            json!({"venName": "ven-1", "targets": ["ven-1"]}),
            json!({"venName": "ven-2", "targets": ["ven-2", "feeder-east"]}),
            json!({"venName": "ven-3", "targets": ["ven-3", "feeder-east"]}),
        ]);
        let known = s(&["ven-1", "ven-2", "ven-3", "ven-4"]);
        assert_eq!(
            reached_vens(&s(&["feeder-east"]), &known, &map),
            s(&["ven-2", "ven-3"])
        );
        assert_eq!(reached_vens(&s(&["ven-4"]), &known, &map), s(&["ven-4"]));
        assert_eq!(reached_vens(&[], &known, &map), known);
    }

    #[test]
    fn from_vens_skips_a_row_without_a_name_and_reads_missing_targets_as_none() {
        let map = from_vens(&[json!({"targets": ["x"]}), json!({"venName": "ven-9"})]);
        assert_eq!(map.len(), 1);
        assert!(map["ven-9"].is_empty());
    }

    #[test]
    fn targets_for_tags_keeps_the_name_first_trims_and_drops_repeats() {
        let vens = s(&["ven-1", "ven-2"]);
        assert_eq!(
            targets_for_tags(
                "ven-2",
                &s(&[" feeder-east ", "feeder-east", "ven-2"]),
                &vens
            ),
            Ok(s(&["ven-2", "feeder-east"]))
        );
        assert_eq!(targets_for_tags("ven-2", &[], &vens), Ok(s(&["ven-2"])));
    }

    #[test]
    fn targets_for_tags_refuses_an_empty_tag_and_another_vens_name() {
        let vens = s(&["ven-1", "ven-2"]);
        assert!(targets_for_tags("ven-2", &s(&[" "]), &vens).is_err());
        assert!(targets_for_tags("ven-2", &s(&["ven-1"]), &vens).is_err());
    }
}
