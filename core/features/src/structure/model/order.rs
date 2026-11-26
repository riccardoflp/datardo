//! Ported from `src/features/structure/model/order.ts`
//! The order in which the steps of differences run (`structure.script`, rule 2): collections to create; collections to
//! create again; options and indexes; shard keys; views, each after the view it is on; search indexes; last, what is
//! only on the right. Within a group, by collection name. And the name of a difference in the script, the
//! confirmation and the notification: `orders index status_1`. Ported from Mongoster's `src/shared/structure.ts ›
//! orderForScript`, `diffTitle`.

use crate::structure::text::objects;
use crate::structure::types::{CollectionType, DifferenceKind, StructureDifference, StructureObject};
use datardo_shared::js::locale_compare;

fn phase(difference: &StructureDifference) -> u8 {
    if difference.kind == DifferenceKind::OnlyRight && difference.object != StructureObject::ShardKey {
        return 6;
    }
    match difference.object {
        StructureObject::Collection => {
            if difference.kind == DifferenceKind::OnlyLeft {
                0
            } else {
                1
            }
        }
        StructureObject::Options | StructureObject::Index => 2,
        StructureObject::ShardKey => 3,
        StructureObject::View => 4,
        StructureObject::SearchIndex => 5,
    }
}

/// The views placed each after the one it is on, when that one is created or changed too.
fn views_in_order<'a>(views: &[&'a StructureDifference]) -> Vec<&'a StructureDifference> {
    fn visit(at: usize, views: &[&StructureDifference], seen: &mut Vec<usize>, placed: &mut Vec<usize>) {
        if placed.contains(&at) || seen.contains(&at) {
            return;
        }
        seen.push(at);
        let Some(view) = views.get(at) else {
            return;
        };
        for (other, each) in views.iter().enumerate() {
            if other != at && view.view_on.as_deref() == Some(each.collection.as_str()) {
                visit(other, views, seen, placed);
            }
        }
        placed.push(at);
    }
    let mut placed: Vec<usize> = Vec::new();
    for at in 0..views.len() {
        visit(at, views, &mut Vec::new(), &mut placed);
    }
    placed.into_iter().filter_map(|at| views.get(at).copied()).collect()
}

/// The differences that have steps, in the order their steps can run.
#[must_use]
pub fn order_for_script(differences: &[StructureDifference]) -> Vec<&StructureDifference> {
    let mut sorted: Vec<&StructureDifference> =
        differences.iter().filter(|difference| !difference.steps.is_empty()).collect();
    sorted.sort_by(|a, b| phase(a).cmp(&phase(b)).then_with(|| locale_compare(&a.collection, &b.collection)));
    let views: Vec<&StructureDifference> = sorted.iter().copied().filter(|difference| phase(difference) == 4).collect();
    let mut ordered: Vec<&StructureDifference> =
        sorted.iter().copied().filter(|difference| phase(difference) < 4).collect();
    ordered.extend(views_in_order(&views));
    ordered.extend(sorted.iter().copied().filter(|difference| phase(difference) > 4));
    ordered
}

/// What a difference is about: `collection`, `view`, `time series`, `options`, `index status_1`, `shard key`.
#[must_use]
pub fn object_text(difference: &StructureDifference) -> String {
    if difference.object == StructureObject::Collection {
        return if difference.collection_type == CollectionType::Timeseries {
            objects::TIMESERIES
        } else {
            objects::word(StructureObject::Collection)
        }
        .to_owned();
    }
    let object = objects::word(difference.object);
    match &difference.name {
        None => object.to_owned(),
        Some(name) => format!("{object} {name}"),
    }
}

/// The name of a difference: `orders index status_1`, `users options`.
#[must_use]
pub fn difference_name(difference: &StructureDifference) -> String {
    format!("{} {}", difference.collection, object_text(difference))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::testing::{case, case_names, differences};
    use datardo_shared::json::Json;

    #[test]
    fn orders_and_names_the_differences_as_the_typescript_did() {
        for name in case_names() {
            let differences = differences(name);
            let order: Vec<Json> = order_for_script(&differences)
                .into_iter()
                .map(|difference| Json::from(difference.id.clone()))
                .collect();
            assert_eq!(Json::Array(order), case(name)["order"], "{name}");
            for (difference, each) in differences.iter().zip(case(name)["each"].as_array().into_iter().flatten()) {
                assert_eq!(difference_name(difference), each["name"], "{name}");
                assert_eq!(object_text(difference), each["object"], "{name}");
            }
        }
    }
}
