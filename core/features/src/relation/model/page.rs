//! Ported from `src/features/relation/model/page.ts`
//! What a Relationship diagram tab keeps and asks (`relation.diagram`): **Sample**, **Keys only**, the boxes the user
//! moved and the scale, kept with the tab as one choice, `diagram`, in the text of JSON and read back made valid, so
//! that a restored tab draws as it was left (`tab.restore`).

use crate::relation::read::DIAGRAM_SAMPLES;
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::state::Record;
use serde::{Deserialize, Serialize};

/// The name of the tab's choice that keeps the page's options.
pub const DIAGRAM_CHOICE: &str = "diagram";

/// The app action that samples the collections of a diagram's database (`relation.read`).
pub const SAMPLE_ACTION: &str = "relation.sample";

/// A box the user moved: the collection, and where its top left corner is.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MovedBox {
    /// The collection.
    pub name: String,
    /// Its left edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub left: f64,
    /// Its top edge.
    #[serde(serialize_with = "serialize_js_number")]
    pub top: f64,
}

/// What the tab keeps.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptDiagram {
    /// **Sample**: one of [`DIAGRAM_SAMPLES`].
    pub sample: u64,
    /// **Keys only**.
    pub keys_only: bool,
    /// The boxes the user moved.
    pub moved: Vec<MovedBox>,
    /// The scale.
    #[serde(serialize_with = "serialize_js_number")]
    pub scale: f64,
}

/// What a tab keeps before the user changes anything.
#[must_use]
pub fn first_diagram() -> KeptDiagram {
    KeptDiagram { sample: 100, keys_only: false, moved: Vec::new(), scale: 1.0 }
}

fn moved_of(value: Option<&Json>) -> Vec<MovedBox> {
    let Some(Json::Array(list)) = value else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|each| {
            let each = each.as_object()?;
            let name = each.get("name")?.as_str()?;
            let left = each.get("left").filter(|left| left.is_number())?.as_f64()?;
            let top = each.get("top").filter(|top| top.is_number())?.as_f64()?;
            (left.is_finite() && top.is_finite()).then(|| MovedBox { name: name.to_owned(), left, top })
        })
        .collect()
}

/// The options from what was kept, each part that is missing or not valid as it starts.
#[must_use]
pub fn diagram_of(value: &Json) -> KeptDiagram {
    let Json::Object(value) = value else {
        return first_diagram();
    };
    let sample = value.get("sample").and_then(Json::as_f64);
    #[allow(clippy::cast_precision_loss)]
    let sample =
        DIAGRAM_SAMPLES.into_iter().find(|size| Some(*size as f64) == sample).unwrap_or(first_diagram().sample);
    let scale = value.get("scale").and_then(Json::as_f64).filter(|scale| scale.is_finite() && *scale > 0.0);
    KeptDiagram {
        sample,
        keys_only: value.get("keysOnly") == Some(&Json::Bool(true)),
        moved: moved_of(value.get("moved")),
        scale: scale.unwrap_or(1.0),
    }
}

/// The options a tab kept in its choices; those of the first time when it kept none.
#[must_use]
pub fn kept_diagram(choices: Option<&Record<String>>) -> KeptDiagram {
    let Some(kept) = choices.and_then(|choices| choices.get(DIAGRAM_CHOICE)) else {
        return first_diagram();
    };
    // A choice that is not JSON was not written by this page: the page starts as it does the first time.
    serde_json::from_str::<Json>(kept).map_or_else(|_| first_diagram(), |value| diagram_of(&value))
}

/// The choices that keep the options with the tab.
#[must_use]
pub fn diagram_choices(kept: &KeptDiagram) -> Record<String> {
    Record::new().with(DIAGRAM_CHOICE, json_text(&to_json(&diagram_of(&to_json(kept)))))
}

#[cfg(test)]
mod tests {
    mod relation_diagram {
        use super::super::*;
        use serde_json::json;

        /// The part of the test of `test/unit/relation/page.test.ts` on what the tab keeps; what it checks of the
        /// plan of `relation.diagram` is ported with `diagram.ts`.
        #[test]
        fn keeps_sample_keys_only_the_moved_boxes_and_the_scale_with_the_tab_read_back_made_valid() {
            let kept = KeptDiagram {
                sample: 2000,
                keys_only: true,
                moved: vec![MovedBox { name: "orders".to_owned(), left: 200.0, top: 40.0 }],
                scale: 0.5,
            };
            let choices = diagram_choices(&kept);
            assert_eq!(choices.keys().collect::<Vec<_>>(), ["diagram"]);
            assert_eq!(
                choices.get("diagram").map(String::as_str),
                Some(r#"{"sample":2000,"keysOnly":true,"moved":[{"name":"orders","left":200,"top":40}],"scale":0.5}"#)
            );
            assert_eq!(kept_diagram(Some(&choices)), kept);
            assert_eq!(kept_diagram(None), first_diagram());
            assert_eq!(kept_diagram(Some(&Record::new().with("diagram", "{".to_owned()))), first_diagram());
            assert_eq!(
                diagram_of(&json!({ "sample": 7, "scale": -1, "moved": [{ "name": "x" }, "y"] })),
                first_diagram()
            );
        }
    }
}
