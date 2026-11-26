//! Ported from `src/features/gridfs/show.ts`
//! Feature: gridfs.show
//!
//! The page of a bucket, in a tab of its own, one per bucket: the toolbar (the filter, the summary of the files that
//! match, **Upload…**, **Refresh**), the table of a page of 100 files sorted by the server, and the pager. `view` says
//! what is shown; the page reads `gridfs.list` when it opens, 300 ms after the filter was last typed in, when the sort
//! or the page changes, on **Refresh** and after every change, and drops a reply older than its last request. `plan` is
//! what the tree, **Open** of an upload's notification and Go to start: the tab of the bucket. Ported from
//! Mongoster's `GridFSPanel` and its view.
//!
//! The TypeScript wrote the upload dates in the local time of its process; here the zone is given in
//! [`GridFsPageState::zone`].

use super::list::{FilesPage, FilesSort, PAGE_FILES, SortField};
use super::size_text::size_text;
use super::text;
use super::types::{
    BucketPlace, ControlIds, GridControl, GridFile, JsonRecord, bucket_place, file_args, one_line, start_control,
};
use crate::key::format_expiry::local_date_text;
use crate::nav::types::app_plan;
use crate::tab::open::{OpenRequest, plan_of};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::js::{iso_string, js_entries, js_trim};
use datardo_shared::json::Json;
use datardo_shared::state::tabs::TabShows;
use datardo_shared::zone::LocalZone;
use serde::Serialize;

/// How long the page waits after the filter was last typed in before it reads, in milliseconds.
pub const FILTER_WAIT_MS: u64 = 300;

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct GridFsPageState {
    /// The bucket.
    pub place: BucketPlace,
    /// The text of the filter.
    pub filter: String,
    /// The sort.
    pub sort: FilesSort,
    /// The page, counting from 0.
    pub page: f64,
    /// What was read (kept while it is read again), or the message that takes the place of the table.
    pub read: Option<FilesPage>,
    /// Whether it is being read.
    pub loading: bool,
    /// The message that takes the place of the table.
    pub error: Option<String>,
    /// The local time zone the upload dates are written in.
    pub zone: LocalZone,
}

/// The key of a column of the table.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ColumnKey {
    /// **Name**.
    Filename,
    /// **Size**.
    Length,
    /// **Uploaded**.
    UploadDate,
    /// **Type**.
    Type,
    /// **Metadata**.
    Metadata,
    /// **_id**.
    Id,
}

/// The direction a column is sorted in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Sorted {
    /// The smallest first.
    Ascending,
    /// The largest first.
    Descending,
}

/// A column of the table, and whether a click on it sorts.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ColumnView {
    /// The column.
    pub key: ColumnKey,
    /// Its head.
    pub label: String,
    /// Whether a click on it sorts.
    pub sorts: bool,
    /// The direction it is sorted in, when the files are sorted by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sorted: Option<Sorted>,
}

/// A row of the table.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    /// The `_id`, as canonical Extended JSON.
    pub id: Json,
    /// The name.
    pub name: String,
    /// The size: `717 KB`.
    pub size: String,
    /// `734,003 bytes · chunks of 255 KB`.
    pub size_tooltip: String,
    /// `2026-11-18 14:02:11`, in the local time.
    pub uploaded: String,
    /// The date as the server holds it.
    pub uploaded_tooltip: String,
    /// The content type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The metadata without its `contentType`, on one line.
    pub metadata: String,
    /// The `_id` in mongosh syntax.
    pub id_text: String,
    /// **Open**, **Download…**, and **Rename…** and **Delete** when the connection is not read-only.
    pub menu: Vec<GridControl>,
}

/// The filter of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FilterView {
    /// Its placeholder.
    pub placeholder: String,
    /// What is typed in it.
    pub value: String,
}

/// A button with its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LabelView {
    /// Its label.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ToolbarView {
    /// The filter.
    pub filter: FilterView,
    /// `12 files · 3.4 MB`, once files were read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// **Upload…**, on a connection that is not read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<GridControl>,
    /// **Refresh**.
    pub refresh: LabelView,
}

/// A button of the pager.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PagerButton {
    /// Its label.
    pub label: String,
    /// Whether it can be clicked.
    pub enabled: bool,
}

/// The pager: `‹ Previous`, `101–200 of 1,234`, `Next ›`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct PagerView {
    /// **‹ Previous**.
    pub previous: PagerButton,
    /// `101–200 of 1,234`.
    pub range: String,
    /// **Next ›**.
    pub next: PagerButton,
}

/// What the page shows.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GridFsPageView {
    /// The name of the bucket.
    pub title: String,
    /// The toolbar.
    pub toolbar: ToolbarView,
    /// The columns of the table.
    pub columns: Vec<ColumnView>,
    /// Its rows.
    pub rows: Vec<FileRow>,
    /// Whether the table is dimmed while it is read again.
    pub dimmed: bool,
    /// The message in place of the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What an empty bucket or filter shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The pager, when more than 100 files match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pager: Option<PagerView>,
    /// The badge of a read-only connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<LabelView>,
}

/// The sort after a click on a column: the other direction on the same column, else its first direction.
#[must_use]
pub fn next_sort(sort: FilesSort, field: SortField) -> FilesSort {
    if sort.field == field {
        FilesSort { field, descending: !sort.descending }
    } else {
        FilesSort { field, descending: field != SortField::Filename }
    }
}

/// The metadata without its `contentType`, on one line; empty when nothing else is there.
#[must_use]
pub fn metadata_text(metadata: Option<&Json>) -> String {
    let Some(metadata) = metadata else {
        return String::new();
    };
    let Json::Object(fields) = metadata else {
        return one_line(metadata);
    };
    let rest: JsonRecord = js_entries(fields)
        .into_iter()
        .filter(|(key, _)| key.as_str() != "contentType")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if rest.is_empty() { String::new() } else { one_line(&Json::Object(rest)) }
}

/// Where the controls of a file are: the menu of its row, or the inspector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileControlsAt {
    /// The menu of its row.
    RowMenu,
    /// The inspector.
    Inspector,
}

/// The identifiers of the controls of a file, written whole: open, download, rename, delete.
fn file_elements(at: FileControlsAt) -> [&'static str; 4] {
    match at {
        FileControlsAt::RowMenu => {
            ["gridfs.open@row-menu", "gridfs.download@row-menu", "gridfs.rename@row-menu", "gridfs.delete@row-menu"]
        }
        FileControlsAt::Inspector => {
            ["gridfs.open@inspector", "gridfs.download@inspector", "gridfs.rename@inspector", "gridfs.delete@inspector"]
        }
    }
}

/// The controls of a file: **Open**, **Download…**, and on a connection that is not read-only **Rename…** and **Delete**.
#[must_use]
pub fn file_controls(place: &BucketPlace, file: &GridFile, at: FileControlsAt) -> Vec<GridControl> {
    let [open, download, rename, delete] = file_elements(at);
    let mut controls = vec![
        start_control(
            text::menu::OPEN,
            ControlIds { element: open, feature: "gridfs.open", tooltip: Some(text::menu::OPEN_TOOLTIP) },
            &place.at,
            file_args(file),
        ),
        start_control(
            text::menu::DOWNLOAD,
            ControlIds { element: download, feature: "gridfs.download", tooltip: Some(text::menu::DOWNLOAD_TOOLTIP) },
            &place.at,
            file_args(file),
        ),
    ];
    if place.read_only {
        return controls;
    }
    controls.push(start_control(
        text::menu::RENAME,
        ControlIds { element: rename, feature: "gridfs.rename", tooltip: None },
        &place.at,
        file_args(file),
    ));
    controls.push(start_control(
        text::menu::DELETE,
        ControlIds { element: delete, feature: "gridfs.delete", tooltip: Some(text::menu::DELETE_TOOLTIP) },
        &place.at,
        file_args(file),
    ));
    controls
}

fn row_of(place: &BucketPlace, file: &GridFile, zone: &LocalZone) -> FileRow {
    FileRow {
        id: file.id.clone(),
        name: file.filename.clone(),
        size: size_text(file.length),
        size_tooltip: text::page::size_tooltip(file.length, &size_text(file.chunk_size)),
        uploaded: file.upload_date.map(|date| local_date_text(date, zone)).unwrap_or_default(),
        uploaded_tooltip: file.upload_date.and_then(iso_string).unwrap_or_default(),
        type_: file.content_type.clone().unwrap_or_default(),
        metadata: metadata_text(file.metadata.as_ref()),
        id_text: file.id_text.clone(),
        menu: file_controls(place, file, FileControlsAt::RowMenu),
    }
}

fn columns_of(sort: FilesSort) -> Vec<ColumnView> {
    let sortable = |key: ColumnKey, field: SortField, label: &str| ColumnView {
        key,
        label: label.to_owned(),
        sorts: true,
        sorted: (sort.field == field).then_some(if sort.descending { Sorted::Descending } else { Sorted::Ascending }),
    };
    let fixed = |key: ColumnKey, label: &str| ColumnView { key, label: label.to_owned(), sorts: false, sorted: None };
    vec![
        sortable(ColumnKey::Filename, SortField::Filename, text::page::columns::NAME),
        sortable(ColumnKey::Length, SortField::Length, text::page::columns::SIZE),
        sortable(ColumnKey::UploadDate, SortField::UploadDate, text::page::columns::UPLOADED),
        fixed(ColumnKey::Type, text::page::columns::TYPE),
        fixed(ColumnKey::Metadata, text::page::columns::METADATA),
        fixed(ColumnKey::Id, text::page::columns::ID),
    ]
}

/// The pager, only when more than 100 files match: `101–200 of 1,234`.
#[must_use]
pub fn pager_of(page: f64, total: f64) -> Option<PagerView> {
    #[allow(clippy::cast_precision_loss)]
    let page_files = PAGE_FILES as f64;
    if total <= page_files {
        return None;
    }
    let first = page * page_files + 1.0;
    let last = total.min((page + 1.0) * page_files);
    Some(PagerView {
        previous: PagerButton { label: text::page::PREVIOUS.to_owned(), enabled: page > 0.0 },
        range: text::page::range(first, last, total),
        next: PagerButton { label: text::page::NEXT.to_owned(), enabled: last < total },
    })
}

fn empty_text(state: &GridFsPageState) -> &'static str {
    if !js_trim(&state.filter).is_empty() {
        return text::page::NO_MATCH;
    }
    if state.place.read_only { text::page::EMPTY_READ_ONLY } else { text::page::EMPTY }
}

/// Feature: gridfs.show — what the page of the bucket shows.
#[must_use]
#[allow(clippy::float_cmp)]
pub fn view(state: &GridFsPageState) -> GridFsPageView {
    let place = &state.place;
    let read = state.read.as_ref();
    let files: &[GridFile] = read.map_or(&[], |read| read.files.as_slice());
    let shows_empty = state.error.is_none() && !state.loading && read.is_some() && files.is_empty();
    let pager = if state.error.is_none() { read.and_then(|read| pager_of(state.page, read.total)) } else { None };
    let mut upload_args = JsonRecord::new();
    upload_args.insert("from".to_owned(), Json::from("page"));
    GridFsPageView {
        title: place.at.bucket.clone(),
        toolbar: ToolbarView {
            filter: FilterView { placeholder: text::page::FILTER.to_owned(), value: state.filter.clone() },
            summary: read
                .filter(|read| read.total != 0.0)
                .map(|read| text::page::summary(read.total, &size_text(read.bytes))),
            upload: (!place.read_only).then(|| {
                start_control(
                    text::page::UPLOAD,
                    ControlIds {
                        element: "gridfs.upload@toolbar",
                        feature: "gridfs.upload",
                        tooltip: Some(text::page::UPLOAD_TOOLTIP),
                    },
                    &place.at,
                    upload_args,
                )
            }),
            refresh: LabelView {
                label: text::page::REFRESH.to_owned(),
                tooltip: text::page::REFRESH_TOOLTIP.to_owned(),
            },
        },
        columns: columns_of(state.sort),
        rows: if state.error.is_none() {
            files.iter().map(|file| row_of(place, file, &state.zone)).collect()
        } else {
            Vec::new()
        },
        dimmed: state.loading,
        error: state.error.clone(),
        empty: shows_empty.then(|| empty_text(state).to_owned()),
        pager,
        read_only: place.read_only.then(|| LabelView {
            label: text::page::READ_ONLY.to_owned(),
            tooltip: text::page::READ_ONLY_TOOLTIP.to_owned(),
        }),
    }
}

/// Feature: gridfs.show — the tab of the bucket: made active when it is open, opened otherwise.
///
/// # Errors
/// When the feature is started on no bucket.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = bucket_place(context, answers)?;
    let is_mongodb = context
        .state
        .connections
        .saved
        .iter()
        .any(|each| each.saved.id == place.at.connection && each.saved.engine == EngineName::Mongodb);
    if !is_mongodb {
        return Ok(run(app_plan(text::page::OPEN_PLAN, Vec::new(), Vec::new())));
    }
    Ok(plan_of(
        &context.state,
        &OpenRequest {
            shows: TabShows::Page {
                connection: place.at.connection,
                title: place.at.bucket.clone(),
                page: "gridfs".to_owned(),
                database: Some(place.at.database),
                of: Some(vec![place.at.bucket]),
            },
            background: false,
            section: None,
            memory: None,
            draft: None,
        },
    ))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "gridfs.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::list::STARTING_SORT;
    use crate::gridfs::testing::{assert_match, context, fs, grid_file, on_fs, plan_of};
    use datardo_shared::json::to_json;
    use serde_json::json;

    fn read_only_fs() -> BucketPlace {
        BucketPlace { connection_name: "Production".to_owned(), read_only: true, ..fs() }
    }

    fn files(count: u32) -> Vec<GridFile> {
        (0..count)
            .map(|index| {
                grid_file(json!({ "_id": { "$numberInt": index.to_string() }, "filename": format!("f{index}.png") }))
            })
            .collect()
    }

    fn page_state() -> GridFsPageState {
        GridFsPageState {
            place: fs(),
            filter: String::new(),
            sort: STARTING_SORT,
            page: 0.0,
            read: None,
            loading: false,
            error: None,
            zone: LocalZone::UTC,
        }
    }

    fn read_of(files: Vec<GridFile>, total: f64, bytes: f64) -> Option<FilesPage> {
        Some(FilesPage { files, total, bytes })
    }

    fn elements_of(controls: &[GridControl]) -> Vec<String> {
        controls
            .iter()
            .filter_map(|control| match control {
                GridControl::Start { element, .. } => Some(element.clone()),
                GridControl::Copy { .. } => None,
            })
            .collect()
    }

    mod gridfs_show {
        use super::*;

        #[test]
        fn shows_1_234_files_2_1_gb_the_first_100_files_and_the_pager_1_100_of_1_234() {
            let view = view(&GridFsPageState { read: read_of(files(100), 1234.0, 2_254_857_830.0), ..page_state() });
            assert_eq!(view.toolbar.summary.as_deref(), Some("1,234 files · 2.1 GB"));
            assert_eq!(view.rows.len(), 100);
            assert_eq!(
                to_json(&view.pager),
                json!({
                    "previous": { "label": "‹ Previous", "enabled": false },
                    "range": "1–100 of 1,234",
                    "next": { "label": "Next ›", "enabled": true },
                })
            );
            assert_eq!(
                view.columns.iter().find(|column| column.key == ColumnKey::UploadDate).and_then(|column| column.sorted),
                Some(Sorted::Descending)
            );
        }

        #[test]
        fn shows_101_200_on_the_second_page_disables_next_on_the_last_and_has_no_pager_for_100_files() {
            assert_eq!(pager_of(1.0, 1234.0).map(|pager| pager.range).as_deref(), Some("101–200 of 1,234"));
            assert_match(
                &pager_of(12.0, 1234.0),
                &json!({ "range": "1,201–1,234 of 1,234", "next": { "enabled": false } }),
            );
            assert_eq!(pager_of(0.0, 100.0), None);
            let one = view(&GridFsPageState { read: read_of(files(1), 1.0, 734_003.0), ..page_state() });
            assert_eq!(one.toolbar.summary.as_deref(), Some("1 file · 717 KB"));
        }

        #[test]
        fn sorts_by_name_ascending_first_then_descending_and_by_size_the_largest_first() {
            let by_name = next_sort(STARTING_SORT, SortField::Filename);
            assert_eq!(by_name, FilesSort { field: SortField::Filename, descending: false });
            assert_eq!(
                next_sort(by_name, SortField::Filename),
                FilesSort { field: SortField::Filename, descending: true }
            );
            assert_eq!(next_sort(by_name, SortField::Length), FilesSort { field: SortField::Length, descending: true });
            assert_eq!(FILTER_WAIT_MS, 300);
        }

        #[test]
        fn shows_717_kb_and_its_tooltip_for_a_file_of_734_003_bytes_with_the_driver_chunk_size() {
            let view =
                view(&GridFsPageState { read: read_of(vec![grid_file(json!({}))], 1.0, 734_003.0), ..page_state() });
            let row = &view.rows[0];
            assert_match(row, &json!({ "size": "717 KB", "sizeTooltip": "734,003 bytes · chunks of 255 KB" }));
            assert_eq!(row.uploaded_tooltip, "2026-11-18T13:02:11.000Z");
            assert!(row.uploaded.starts_with("2026-11-18 ") && row.uploaded.ends_with(":11"));
            assert_eq!(row.uploaded.len(), "2026-11-18 13:02:11".len());
        }

        #[test]
        fn shows_the_type_and_the_metadata_without_its_content_type() {
            let ada = grid_file(json!({ "metadata": { "contentType": "image/png", "owner": "ada" } }));
            let view =
                view(&GridFsPageState { read: read_of(vec![ada, grid_file(json!({}))], 2.0, 0.0), ..page_state() });
            assert_match(&view.rows[0], &json!({ "type": "image/png", "metadata": "{ owner: \"ada\" }" }));
            assert_eq!(metadata_text(Some(&json!({ "contentType": "image/png" }))), "");
        }

        #[test]
        fn shows_the_error_of_a_filter_that_cannot_be_read_in_place_of_the_table() {
            let view = view(&GridFsPageState {
                filter: "{ length: ".to_owned(),
                error: Some("Filter: unexpected end".to_owned()),
                read: read_of(files(3), 3.0, 0.0),
                ..page_state()
            });
            assert_match(&view, &json!({ "error": "Filter: unexpected end", "rows": [] }));
            assert_eq!(view.pager, None);
        }

        #[test]
        fn says_what_an_empty_bucket_or_filter_shows() {
            let empty = || read_of(Vec::new(), 0.0, 0.0);
            assert_eq!(
                view(&GridFsPageState { read: empty(), ..page_state() }).empty.as_deref(),
                Some("The bucket is empty: Upload… adds files.")
            );
            assert_eq!(
                view(&GridFsPageState { read: empty(), filter: "logo".to_owned(), ..page_state() }).empty.as_deref(),
                Some("No file matches the filter.")
            );
            assert_eq!(
                view(&GridFsPageState { place: read_only_fs(), read: empty(), ..page_state() }).empty.as_deref(),
                Some("The bucket is empty.")
            );
        }

        #[test]
        fn lists_and_downloads_on_a_read_only_connection_without_upload_rename_or_delete() {
            let view_ =
                view(&GridFsPageState { place: read_only_fs(), read: read_of(files(1), 1.0, 0.0), ..page_state() });
            assert_eq!(view_.toolbar.upload, None);
            assert_eq!(elements_of(&view_.rows[0].menu), ["gridfs.open@row-menu", "gridfs.download@row-menu"]);
            assert_eq!(
                to_json(&view_.read_only),
                json!({
                    "label": "Read-only",
                    "tooltip": "The connection is read-only: files can't be uploaded, renamed or deleted",
                })
            );
            let writable = view(&GridFsPageState { read: read_of(files(1), 1.0, 0.0), ..page_state() });
            assert_eq!(
                elements_of(&writable.rows[0].menu),
                [
                    "gridfs.open@row-menu",
                    "gridfs.download@row-menu",
                    "gridfs.rename@row-menu",
                    "gridfs.delete@row-menu"
                ]
            );
            assert_match(
                &writable.toolbar.upload,
                &json!({ "element": "gridfs.upload@toolbar", "args": { "from": "page" } }),
            );
        }

        #[test]
        fn opens_the_tab_of_the_bucket() {
            let plan = plan_of(plan(&context("gridfs.show"), &on_fs(json!({}), json!({}))));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "action": "tab.open",
                    "args": {
                        "shows": { "kind": "page", "connection": "c-local", "page": "gridfs", "title": "fs", "database": "shop", "of": ["fs"] },
                    },
                }),
            );
        }
    }
}
