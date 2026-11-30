//! Ported from `src/features/query/types.ts`
//! What the query area decides from: the query bar of a collection tab, its texts as typed and as last run, its page,
//! and the parts of the tab its cards change together (the error line, the invalid fields, the selection of rows).

use crate::table::types::{Selection, empty_selection};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// How a collection tab queries its collection (`query.mode`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum QueryMode {
    #[default]
    Find,
    Aggregate,
}

/// The fields of the query bar: the five of its row, and **Collation** and **Hint** of the row **Options** opens
/// (`query.find-options`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum QueryField {
    Filter,
    Sort,
    Project,
    Collation,
    Hint,
    Skip,
    Limit,
}

impl QueryField {
    /// The field as its key is written: `filter`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Filter => "filter",
            Self::Sort => "sort",
            Self::Project => "project",
            Self::Collation => "collation",
            Self::Hint => "hint",
            Self::Skip => "skip",
            Self::Limit => "limit",
        }
    }
}

/// The texts of the fields. **Collation** and **Hint** are read as empty where they are missing, as in what was kept
/// before they existed.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
pub struct QueryTexts {
    /// **Filter**.
    pub filter: String,
    /// **Sort**.
    pub sort: String,
    /// **Project**.
    pub project: String,
    /// **Skip**.
    pub skip: String,
    /// **Limit**.
    pub limit: String,
    /// **Collation**, after the five fields of the bar as the window writes them (`emptyTexts`).
    #[serde(default)]
    pub collation: String,
    /// **Hint**.
    #[serde(default)]
    pub hint: String,
}

impl QueryTexts {
    /// The text of one field.
    #[must_use]
    pub fn get(&self, field: QueryField) -> &str {
        match field {
            QueryField::Filter => &self.filter,
            QueryField::Sort => &self.sort,
            QueryField::Project => &self.project,
            QueryField::Collation => &self.collation,
            QueryField::Hint => &self.hint,
            QueryField::Skip => &self.skip,
            QueryField::Limit => &self.limit,
        }
    }

    /// The texts with one field set.
    #[must_use]
    pub fn with(mut self, field: QueryField, text: &str) -> Self {
        let slot = match field {
            QueryField::Filter => &mut self.filter,
            QueryField::Sort => &mut self.sort,
            QueryField::Project => &mut self.project,
            QueryField::Collation => &mut self.collation,
            QueryField::Hint => &mut self.hint,
            QueryField::Skip => &mut self.skip,
            QueryField::Limit => &mut self.limit,
        };
        text.clone_into(slot);
        self
    }
}

/// The fields in the order of the bar: its row, then **Collation** and **Hint**.
pub const QUERY_FIELDS: [QueryField; 7] = [
    QueryField::Filter,
    QueryField::Sort,
    QueryField::Project,
    QueryField::Skip,
    QueryField::Limit,
    QueryField::Collation,
    QueryField::Hint,
];

/// The fields of the row **Options** opens (`query.find-options`).
pub const OPTION_FIELDS: [QueryField; 2] = [QueryField::Collation, QueryField::Hint];

/// Every field empty: every document, in the order of the server, every field.
#[must_use]
pub fn empty_texts() -> QueryTexts {
    QueryTexts::default()
}

/// The page sizes the paging row offers.
pub const PAGE_SIZES: [PageSize; 6] = [10, 20, 50, 100, 200, 500];

/// One of the page sizes.
pub type PageSize = u32;

/// The page size a tab starts with.
pub const DEFAULT_PAGE_SIZE: PageSize = 50;

/// The page size a value is, when it is a number that is one of the page sizes.
#[must_use]
pub fn page_size_of(value: Option<&Json>) -> Option<PageSize> {
    let number = value.and_then(Json::as_f64)?;
    PAGE_SIZES.into_iter().find(|size| f64::from(*size) == number)
}

/// Whether a value is a number that is one of the page sizes.
#[must_use]
pub fn is_page_size(value: Option<&Json>) -> bool {
    page_size_of(value).is_some()
}

/// The error line under the bar: one message, the last; a message of the server has **Details** and **Run again**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorLine {
    /// The message.
    pub message: String,
    /// The server's own text, under **Details**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Whether **Run again** is offered: for a failure of the server or a cancelled query, not for a refusal.
    pub run_again: bool,
}

/// The query bar of a collection tab, and what its cards change with it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryState {
    /// The mode.
    pub mode: QueryMode,
    /// The texts as the bar reads them now, also those typed and never run.
    pub texts: QueryTexts,
    /// The query as it was last run, which paging and **Refresh** use; absent before the first run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<QueryTexts>,
    /// The page shown, from 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub page: f64,
    /// The page size.
    pub page_size: PageSize,
    /// Whether the builder is open.
    pub builder_open: bool,
    /// Whether **Options** opened the row of **Collation** and **Hint**; the row is shown too while one of them has a
    /// text (`query.find-options`).
    #[serde(default)]
    pub options_open: bool,
    /// The error line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorLine>,
    /// The fields outlined as invalid when the query was run.
    pub invalid: Vec<QueryField>,
    /// The selection of rows.
    pub selection: Selection,
}

/// A tab's query when nothing is kept: Find, empty fields, page 1, page size 50, the builder and the options closed.
#[must_use]
pub fn initial_query() -> QueryState {
    QueryState {
        mode: QueryMode::Find,
        texts: empty_texts(),
        ran: None,
        page: 1.0,
        page_size: DEFAULT_PAGE_SIZE,
        builder_open: false,
        options_open: false,
        error: None,
        invalid: Vec::new(),
        selection: empty_selection(),
    }
}
