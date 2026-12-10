mod bulk;
mod fit;
mod grid;
mod mapp;
mod quality;
mod suggestions;
mod types;
mod view;

use crate::batch::{self, Undo};
use crate::{
    editor::{
        TaxonGroup, VerifiedSheet, WikidataResolutions, draft_findings, lookup_terms,
        review_export_with_text_columns,
    },
    import,
    sample_sheet::{self, UNDETERMINED, amount_companions},
    sheet::{Finding, Sheet},
    wikidata,
};
use futures::{
    future::{AbortHandle, Abortable, Either, select},
    pin_mut,
};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlAnchorElement, HtmlElement, HtmlTextAreaElement};
use yew::prelude::*;

const VALIDATION_DEBOUNCE_MS: u32 = 350;
const HEADERS: [&str; 3] = ["filename", "sample_type", "taxon_scientific_name"];

fn headers() -> Vec<String> {
    HEADERS.map(String::from).into()
}
fn initial() -> Sheet {
    vec![headers()]
}
fn example() -> Sheet {
    let mut sheet = initial();
    for row in [
        ["snail.mzML", "sample", "Tonna galea"],
        ["solvent.mzXML", "blank", "NA"],
        ["unknown_pool.mzML", "QC", "ND"],
    ] {
        sheet.push(row.map(String::from).into());
    }
    sheet
}

fn initial_sample() -> Sheet {
    vec![sample_sheet::HEADERS.map(String::from).into()]
}

fn sample_example() -> Sheet {
    import::text(include_str!("../examples/sample-sheet.tsv"), Some(b'\t'))
        .expect("the bundled sample example is TSV")
}

enum BatchUndo {
    Cells(Undo),
    Wikidata(String),
}

#[derive(Default)]
struct Job {
    number: u64,
    handle: Option<AbortHandle>,
}

impl Job {
    fn start<Work: Future<Output = ()> + 'static>(&mut self, work: impl FnOnce(u64) -> Work) {
        self.cancel();
        self.number += 1;
        let (handle, registration) = AbortHandle::new_pair();
        self.handle = Some(handle);
        let future = work(self.number);
        spawn_local(async move {
            let _ = Abortable::new(future, registration).await;
        });
    }

    fn is_current(&self, number: u64) -> bool {
        self.number == number && self.handle.is_some()
    }

    fn finish(&mut self, number: u64) -> bool {
        self.number == number && self.handle.take().is_some()
    }

    fn cancel(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn column_style(base: usize, zoom: usize) -> String {
    format!("width:{}px", (base * zoom + 50) / 100)
}

struct ColumnDrag {
    pointer: i32,
    origin: i32,
    initial_width: usize,
    preview_width: usize,
    original_style: String,
    original_value: String,
    zoom: usize,
    column: usize,
    track: web_sys::Element,
    handle: web_sys::Element,
}

impl ColumnDrag {
    fn width_at(&self, position: i32) -> usize {
        let distance = usize::try_from(position.abs_diff(self.origin)).unwrap_or(usize::MAX);
        let delta = distance.saturating_mul(100).saturating_add(self.zoom / 2) / self.zoom;
        if position >= self.origin {
            self.initial_width.saturating_add(delta)
        } else {
            self.initial_width.saturating_sub(delta)
        }
        .clamp(grid::MIN_WIDTH, grid::MAX_WIDTH.max(self.initial_width))
    }

    fn show(&self, width: usize) {
        let _ = self
            .track
            .set_attribute("style", &column_style(width, self.zoom));
        let _ = self
            .handle
            .set_attribute("aria-valuenow", &width.to_string());
    }

    fn preview(&mut self, position: i32) {
        let width = self.width_at(position);
        if width != self.preview_width {
            self.show(width);
            self.preview_width = width;
        }
    }
}

impl Drop for ColumnDrag {
    fn drop(&mut self) {
        if self.preview_width != self.initial_width {
            let _ = self.track.set_attribute("style", &self.original_style);
            let _ = self
                .handle
                .set_attribute("aria-valuenow", &self.original_value);
        }
        let _ = self.handle.release_pointer_capture(self.pointer);
    }
}

pub struct Workbench {
    sheet: Sheet,
    quality: quality::Review,
    findings: Vec<Finding>,
    wikidata_groups: Vec<TaxonGroup>,
    wikidata_cache: WikidataResolutions,
    choices: std::collections::BTreeMap<String, String>,
    batch: bulk::Draft,
    undo: Option<BatchUndo>,
    download: Option<VerifiedSheet>,
    submission: Option<mapp::Submission>,
    paste: NodeRef,
    book: Option<(Vec<u8>, Vec<String>)>,
    filters: grid::Filters,
    sort: Option<crate::sorting::Sort>,
    fitted_widths: Vec<usize>,
    manual_widths: Vec<Option<usize>>,
    text_columns: Vec<bool>,
    type_column: Option<usize>,
    generated_width: Option<usize>,
    drag: Option<ColumnDrag>,
    visible_rows: Vec<usize>,
    pinned: Option<usize>,
    viewport: NodeRef,
    zoom: usize,
    bucket: usize,
    scroll_after_render: Option<i32>,
    focus: Option<(usize, usize)>,
    notice: String,
    import_notice: String,
    file_read: Job,
    validation: Job,
    dirty: bool,
}

pub enum Message {
    Set(usize, usize, String),
    SelectTypeColumn(usize),
    DeclareText(usize, bool),
    BatchColumn(usize),
    BatchCurrent(String),
    BatchReplacement(String),
    ReplaceBatch,
    ChooseWikidata(String, String),
    UndoBatch,
    AddRow,
    AddColumn,
    RemoveRow(usize),
    RemoveColumn(usize),
    FilenameFirst(usize),
    Clear,
    Example,
    SampleExample,
    Files(Vec<String>),
    Open(File),
    Loaded(u64, String, Result<Vec<u8>, String>),
    Worksheet(String),
    Paste,
    Verify,
    WikidataVerified(u64, WikidataResolutions),
    WikidataWaiting(u64, u32, usize),
    Cancel,
    Download,
    SendToMapp,
    DownloadLabels,
    BatchLoaded(u64, Option<crate::submission::LoadReply>),
    SheetSent(u64, Option<crate::submission::SendReply>),
    RegistrationChecked(u64, Option<crate::submission::LoadReply>),
    Filter(usize, String),
    SortColumn(usize),
    ClearFilters,
    Zoom(usize),
    FitColumns,
    SetWidth(usize, Option<usize>),
    StartResize(usize, PointerEvent),
    MoveResize(i32, i32),
    EndResize(i32, i32),
    CancelResize(i32),
    Scroll(usize),
    LeaveCell(usize),
    PairPage {
        left: usize,
        right: usize,
        page: Option<usize>,
    },
    Focus(usize, usize),
}

fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}
fn confirm(message: &str) -> bool {
    web_sys::window().is_some_and(|window| window.confirm_with_message(message).unwrap_or(false))
}
fn cell_id(row: usize, column: usize) -> String {
    format!("cell-{row}-{column}")
}
fn tsv_blob(text: &str) -> Result<web_sys::Blob, wasm_bindgen::JsValue> {
    let parts = js_sys::Array::new();
    parts.push(&text.into());
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/tab-separated-values;charset=utf-8");
    web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
}

fn download(text: &str, filename: &str) -> Result<(), wasm_bindgen::JsValue> {
    let blob = tsv_blob(text)?;
    let anchor: HtmlAnchorElement = document().create_element("a")?.dyn_into()?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    anchor.click();
    spawn_local(async move {
        TimeoutFuture::new(1000).await;
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    Ok(())
}

impl Workbench {
    fn importing(&self) -> bool {
        self.file_read.handle.is_some() || self.book.is_some()
    }

    fn is_sample(&self) -> bool {
        sample_sheet::is_sample_header(&self.sheet[0])
    }

    fn checking(&self) -> bool {
        self.validation.handle.is_some()
    }

    fn changed(&mut self, context: &Context<Self>) {
        self.fitted_widths = grid::fitted_widths(&self.sheet);
        self.manual_widths.resize(self.fitted_widths.len(), None);
        self.text_columns.resize(self.fitted_widths.len(), false);
        self.choices.clear();
        self.undo = None;
        self.quality.refresh(&self.sheet);
        self.dirty = true;
        self.import_notice.clear();
        self.validate(context);
    }
    fn replace(&mut self, context: &Context<Self>, sheet: Sheet) {
        self.batch = bulk::Draft::default();
        self.quality.close_differences();
        self.manual_widths.clear();
        self.text_columns.clear();
        self.type_column = None;
        self.generated_width = None;
        self.sheet = if sheet.is_empty() { initial() } else { sheet };
        self.filters = grid::Filters::default();
        self.sort = None;
        self.pinned = None;
        self.scroll_to(0);
        if let Some(viewport) = self.viewport.cast::<web_sys::HtmlElement>() {
            viewport.set_scroll_left(0);
        }
        self.book = None;
        self.wikidata_cache.clear();
        self.changed(context);
    }
    fn can_replace(&self) -> bool {
        !self.dirty
            || confirm(
                "Replace the current sheet? Download any validated changes you want to keep first.",
            )
    }
    fn validate(&mut self, context: &Context<Self>) {
        self.drag = None;
        self.check_sheet(context);
        self.project();
    }

    fn check_sheet(&mut self, context: &Context<Self>) {
        self.validation.cancel();
        self.download = None;
        self.wikidata_groups.clear();
        self.findings = draft_findings(&self.sheet, &self.text_columns);
        if !self.findings.is_empty() {
            self.notice = "Correct the highlighted fields to continue.".into();
            return;
        }
        let names: Vec<String> = lookup_terms(&self.sheet)
            .into_iter()
            .filter(|name| !self.wikidata_cache.contains_key(name))
            .collect();
        if names.is_empty() {
            self.finish_validation();
            return;
        }
        self.notice = match names.len() {
            1 => "Checking 1 scientific name against Wikidata taxon name (P225)…".into(),
            count => {
                format!("Checking {count} scientific names against Wikidata taxon name (P225)…")
            }
        };
        let link = context.link().clone();
        self.validation.start(move |number| async move {
            TimeoutFuture::new(VALIDATION_DEBOUNCE_MS).await;
            let mut results = WikidataResolutions::new();
            for batch in names.chunks(wikidata::BATCH_SIZE) {
                let terms: Vec<&str> = batch.iter().map(String::as_str).collect();
                let answer = wikidata::lookup(&terms, |seconds, retry| {
                    link.send_message(Message::WikidataWaiting(number, seconds, retry));
                })
                .await;
                match answer {
                    Ok(matches) => results.extend(
                        matches
                            .into_iter()
                            .map(|(name, identifiers)| (name, Ok(identifiers))),
                    ),
                    Err(message) => results.extend(
                        batch
                            .iter()
                            .map(|name| (name.clone(), Err(message.clone()))),
                    ),
                }
            }
            link.send_message(Message::WikidataVerified(number, results));
        });
    }

    fn finish_validation(&mut self) {
        match review_export_with_text_columns(
            &self.sheet,
            &self.wikidata_cache,
            &self.choices,
            &self.text_columns,
        ) {
            Ok(output) => {
                self.download = Some(output);
                self.notice = "Validation complete. The verified TSV is ready to download.".into();
            }
            Err(review) => {
                self.findings = review.findings;
                self.wikidata_groups = review.wikidata_groups;
                self.notice = if self.wikidata_groups.is_empty() {
                    "Review the findings below."
                } else {
                    "Review the taxon matches below."
                }
                .into();
            }
        }
    }
    fn ordinal(&self, row: usize) -> Option<usize> {
        self.visible_rows.iter().position(|&source| source == row)
    }

    fn project(&mut self) {
        let width = self.width();
        let supplied = self.sheet[0]
            .iter()
            .position(|header| header == "taxon_wikidata_qid");
        let verified = self
            .download
            .as_ref()
            .map(|output| (supplied.unwrap_or(width), output.qids.as_slice()));
        let columns = width + usize::from(supplied.is_none() && verified.is_some());
        self.filters.retain_columns(columns);
        self.sort = self.sort.filter(|sort| sort.column < columns);
        let previous = self.pinned.and_then(|row| self.ordinal(row));
        self.filters
            .project(&self.sheet, verified, self.pinned, &mut self.visible_rows);
        if let Some(sort) = self.sort {
            let text = self.cell_is_text(sort.column);
            sort.apply(&self.sheet, verified, text, &mut self.visible_rows);
        }
        if let (Some(previous), Some(row)) = (previous, self.pinned)
            && let Some(current) = self.ordinal(row)
            && current != previous
        {
            let target = previous.min(self.visible_rows.len() - 1);
            if current < target {
                self.visible_rows[current..=target].rotate_left(1);
            } else if current > target {
                self.visible_rows[target..=current].rotate_right(1);
            }
            if target < previous {
                self.scroll_to(
                    self.first_visible_ordinal()
                        .saturating_sub(previous - target),
                );
            }
        }
    }

    fn first_visible_ordinal(&self) -> usize {
        let top = self
            .viewport
            .cast::<web_sys::HtmlElement>()
            .map_or(0, |element| element.scroll_top());
        usize::try_from(top).unwrap_or(0) / grid::row_height(self.zoom)
    }

    fn scroll_to(&mut self, ordinal: usize) {
        let top = ordinal.saturating_mul(grid::row_height(self.zoom));
        self.bucket = grid::bucket(top, self.zoom);
        self.scroll_after_render = Some(i32::try_from(top).unwrap_or(i32::MAX));
    }

    fn reveal(&mut self, row: usize, column: usize) {
        if self.pinned.take().is_some() {
            self.project();
        }
        if row > 0 {
            let position = self.ordinal(row).or_else(|| {
                self.filters = grid::Filters::default();
                self.project();
                self.ordinal(row)
            });
            if let Some(position) = position {
                self.scroll_to(position.saturating_sub(2));
            }
        }
        self.focus = Some((row, column));
    }

    fn width(&self) -> usize {
        self.fitted_widths.len()
    }

    fn base_width(&self, column: usize) -> usize {
        match self.fitted_widths.get(column) {
            Some(&fitted) => self.manual_widths[column].unwrap_or(fitted),
            None => self.generated_width.unwrap_or(grid::QID_WIDTH),
        }
    }

    fn set_width(&mut self, column: usize, width: Option<usize>) {
        *self
            .manual_widths
            .get_mut(column)
            .unwrap_or(&mut self.generated_width) = width;
    }
}

/// Handlers for importing files and replacing the sheet. Every handler returns whether the
/// workbench needs to render again.
impl Workbench {
    fn cancel_import(&mut self) -> bool {
        if !self.importing() {
            return false;
        }
        self.file_read.cancel();
        self.book = None;
        self.import_notice = "Import cancelled. Your sheet is unchanged.".into();
        true
    }

    fn open_file(&mut self, context: &Context<Self>, file: File) -> bool {
        if !self.can_replace() {
            return false;
        }
        self.drag = None;
        self.import_notice = "Reading the file locally…".into();
        let link = context.link().clone();
        self.file_read.start(move |number| async move {
            let filename = file.name();
            let blob = file.into();
            let read = gloo_file::futures::read_as_bytes(&blob);
            let timeout = TimeoutFuture::new(30_000);
            pin_mut!(read, timeout);
            let result = match select(read, timeout).await {
                Either::Left((result, _)) => {
                    result.map_err(|_| "The browser could not read this file.".into())
                }
                Either::Right(_) => {
                    Err("File read timed out. Try selecting the file again.".into())
                }
            };
            link.send_message(Message::Loaded(number, filename, result));
        });
        true
    }

    fn finish_file_read(
        &mut self,
        context: &Context<Self>,
        number: u64,
        filename: &str,
        result: Result<Vec<u8>, String>,
    ) -> bool {
        if !self.file_read.finish(number) {
            return false;
        }
        let sheet = match result {
            Ok(bytes) => {
                let extension = filename
                    .rsplit_once('.')
                    .map_or("", |(_, extension)| extension);
                if extension.eq_ignore_ascii_case("xlsx") {
                    self.open_workbook(bytes)
                } else {
                    self.read_delimited(extension, &bytes)
                }
            }
            Err(error) => {
                self.import_notice = error;
                None
            }
        };
        if let Some(sheet) = sheet {
            self.replace(context, sheet);
        }
        true
    }

    /// Returns the only worksheet of an `XLSX` workbook, or keeps a workbook with several
    /// worksheets until the user chooses one.
    fn open_workbook(&mut self, bytes: Vec<u8>) -> Option<Sheet> {
        let names = self.imported(import::workbook_names(&bytes))?;
        match names.as_slice() {
            [name] => self.imported(import::workbook(&bytes, name)),
            [] => {
                self.import_notice = "This workbook has no worksheets.".into();
                None
            }
            _ => {
                self.book = Some((bytes, names));
                self.import_notice = "Choose the worksheet containing the sample metadata.".into();
                None
            }
        }
    }

    /// Reads `UTF-8` delimited text, taking the delimiter from the filename `extension` when it
    /// is `tsv` or `csv` in any case.
    fn read_delimited(&mut self, extension: &str, bytes: &[u8]) -> Option<Sheet> {
        let Ok(content) = std::str::from_utf8(bytes) else {
            self.import_notice =
                "Save delimited text as UTF-8 or import the original XLSX workbook.".into();
            return None;
        };
        let delimiter = if extension.eq_ignore_ascii_case("tsv") {
            Some(b'\t')
        } else if extension.eq_ignore_ascii_case("csv") {
            Some(b',')
        } else {
            None
        };
        self.imported(import::text(content, delimiter))
    }

    /// Returns the imported value, or shows the import error and returns `None`.
    fn imported<Value>(&mut self, result: Result<Value, import::ImportError>) -> Option<Value> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.import_notice = error.to_string();
                None
            }
        }
    }

    fn choose_worksheet(&mut self, context: &Context<Self>, name: &str) -> bool {
        let Some((bytes, _)) = &self.book else {
            return false;
        };
        let result = import::workbook(bytes, name);
        if let Some(sheet) = self.imported(result) {
            self.replace(context, sheet);
        }
        true
    }

    fn use_paste(&mut self, context: &Context<Self>) -> bool {
        let value = self.paste.cast::<HtmlTextAreaElement>().unwrap().value();
        if value.trim().is_empty() {
            self.import_notice = "Paste a table including its header row.".into();
        } else if self.can_replace()
            && let Some(sheet) = self.imported(import::text(&value, None))
        {
            self.replace(context, sheet);
            if let Some(panel) = self
                .paste
                .cast::<HtmlTextAreaElement>()
                .and_then(|area| area.parent_element())
            {
                let _ = panel.remove_attribute("open");
            }
        }
        true
    }

    /// Replaces the sheet with the one `build` returns once the user agrees to discard edits.
    fn start_over(&mut self, context: &Context<Self>, build: fn() -> Sheet) -> bool {
        if !self.can_replace() {
            return false;
        }
        self.replace(context, build());
        self.dirty = false;
        true
    }

    fn add_files(&mut self, context: &Context<Self>, names: Vec<String>) -> bool {
        if names.is_empty() {
            return false;
        }
        let first = self.sheet[0].iter().position(|name| name == "filename");
        let Some(column) = first else {
            self.import_notice = "Add a filename header before selecting acquisitions.".into();
            return true;
        };
        let width = self.width();
        self.pinned = None;
        for name in names {
            let mut row = vec![String::new(); width];
            row[column] = name;
            self.sheet.push(row);
        }
        self.changed(context);
        true
    }
}

/// Handlers for editing cells, rows and columns.
impl Workbench {
    fn set_cell(
        &mut self,
        context: &Context<Self>,
        row: usize,
        column: usize,
        value: String,
    ) -> bool {
        let companions = if row > 0 {
            amount_companions(&self.sheet[0], column, &value)
        } else {
            [None; 2]
        };
        if self.sheet[row].get(column) == Some(&value)
            && companions.into_iter().flatten().all(|column| {
                self.sheet[row]
                    .get(column)
                    .is_some_and(|cell| cell == UNDETERMINED)
            })
        {
            return false;
        }
        if row > 0
            && (!self.filters.is_empty() || self.sort.is_some())
            && document()
                .active_element()
                .is_some_and(|element| element.id() == cell_id(row, column))
        {
            self.pinned = Some(row);
        }
        if row == 0 && column == self.batch.column {
            self.batch = bulk::Draft {
                column,
                ..bulk::Draft::default()
            };
        }
        let fields = &mut self.sheet[row];
        if fields.len() <= column {
            fields.resize(column + 1, String::new());
        }
        fields[column] = value;
        for companion in companions.into_iter().flatten() {
            if fields.len() <= companion {
                fields.resize_with(companion + 1, String::new);
            }
            if fields[companion] != UNDETERMINED {
                fields[companion] = UNDETERMINED.into();
            }
        }
        self.changed(context);
        true
    }

    fn move_filename_first(&mut self, context: &Context<Self>, column: usize) -> bool {
        self.quality.close_differences();
        self.filters = grid::Filters::default();
        self.pinned = None;
        self.manual_widths[..=column].rotate_right(1);
        self.text_columns[..=column].rotate_right(1);
        let moved = |selected: usize| match selected.cmp(&column) {
            std::cmp::Ordering::Less => selected + 1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => selected,
        };
        self.type_column = self.type_column.map(moved);
        if let Some(sort) = &mut self.sort {
            sort.column = moved(sort.column);
        }
        self.batch = bulk::Draft::default();
        for row in &mut self.sheet {
            if row.len() <= column {
                row.resize(column + 1, String::new());
            }
            row[..=column].rotate_right(1);
        }
        self.changed(context);
        true
    }

    fn add_row(&mut self, context: &Context<Self>) -> bool {
        self.pinned = None;
        self.sheet.push(vec![String::new(); self.width()]);
        self.changed(context);
        self.reveal(self.sheet.len() - 1, 0);
        true
    }

    fn add_column(&mut self, context: &Context<Self>) -> bool {
        self.filters = grid::Filters::default();
        let width = self.width();
        self.pinned = None;
        if let Some(sort) = &mut self.sort
            && sort.column == width
        {
            sort.column += 1;
        }
        for row in &mut self.sheet {
            row.resize(width + 1, String::new());
        }
        self.focus = Some((0, width));
        self.changed(context);
        true
    }

    fn remove_row(&mut self, context: &Context<Self>, row: usize) -> bool {
        self.pinned = None;
        self.sheet.remove(row);
        self.changed(context);
        true
    }

    fn remove_column(&mut self, context: &Context<Self>, column: usize) -> bool {
        if !confirm("Remove this column and its values from every row?") {
            return false;
        }
        self.quality.close_differences();
        self.batch = bulk::Draft::default();
        self.filters = grid::Filters::default();
        self.pinned = None;
        self.manual_widths.remove(column);
        self.text_columns.remove(column);
        let retained = |selected: usize| {
            (selected != column).then(|| selected - usize::from(selected > column))
        };
        self.type_column = self.type_column.and_then(retained);
        self.sort = self.sort.and_then(|mut sort| {
            sort.column = retained(sort.column)?;
            Some(sort)
        });
        for row in &mut self.sheet {
            if row.len() > column {
                row.remove(column);
            }
        }
        self.changed(context);
        true
    }
}

/// Handlers for validation, Wikidata choices, batch edits and column types.
impl Workbench {
    fn wait_for_wikidata(&mut self, number: u64, seconds: u32, retry: usize) -> bool {
        if !self.validation.is_current(number) {
            return false;
        }
        self.notice = format!(
            "Wikidata is busy. Retry {retry} of {} in {seconds} seconds…",
            wikidata::RETRIES
        );
        true
    }

    fn finish_lookup(&mut self, number: u64, results: WikidataResolutions) -> bool {
        if !self.validation.finish(number) {
            return false;
        }
        self.wikidata_cache.extend(results);
        self.finish_validation();
        self.project();
        true
    }

    fn retry_lookup(&mut self, context: &Context<Self>) -> bool {
        if self.checking() {
            return false;
        }
        self.wikidata_cache
            .retain(|_, result| result.as_ref().is_ok_and(|items| !items.is_empty()));
        self.validate(context);
        true
    }

    fn choose_wikidata(
        &mut self,
        context: &Context<Self>,
        name: String,
        identifier: String,
    ) -> bool {
        if !self.wikidata_groups.iter().any(|group| group.term == name)
            || !self
                .wikidata_cache
                .get(&name)
                .and_then(|result| result.as_ref().ok())
                .is_some_and(|candidates| candidates.contains(&identifier))
        {
            return false;
        }
        self.undo = Some(BatchUndo::Wikidata(name.clone()));
        self.choices.insert(name, identifier);
        self.dirty = true;
        self.validate(context);
        true
    }

    fn download_verified(&mut self) -> bool {
        if let Some(text) = &self.download {
            if download(&text.tsv, "mapp_metadata.tsv").is_err() {
                self.notice = "The browser could not start the download.".into();
            } else {
                self.dirty = false;
            }
        }
        true
    }

    fn declare_text(&mut self, context: &Context<Self>, column: usize, declared: bool) -> bool {
        if self.is_sample()
            || !self.is_study_column(column)
            || self.text_columns[column] == declared
        {
            return false;
        }
        self.text_columns[column] = declared;
        self.validate(context);
        true
    }

    fn replace_batch(&mut self, context: &Context<Self>) -> bool {
        if let Some(undo) = batch::replace(
            &mut self.sheet,
            self.batch.column,
            &self.batch.current,
            &self.batch.replacement,
        ) {
            self.changed(context);
            self.undo = Some(BatchUndo::Cells(undo));
        }
        true
    }

    fn undo_batch(&mut self, context: &Context<Self>) -> bool {
        match self.undo.take() {
            Some(BatchUndo::Cells(undo)) => {
                undo.restore(&mut self.sheet);
                self.changed(context);
            }
            Some(BatchUndo::Wikidata(name)) => {
                self.choices.remove(&name);
                self.dirty = true;
                self.validate(context);
            }
            None => return false,
        }
        true
    }
}

/// Handlers for the grid view, covering scrolling, filters, sorting, zoom and column widths.
impl Workbench {
    fn scroll(&mut self, bucket: usize) -> bool {
        if self.bucket == bucket {
            return false;
        }
        self.bucket = bucket;
        if let Some(row) = self.pinned
            && let Some(position) = self.ordinal(row)
            && !grid::window(bucket, self.visible_rows.len(), self.zoom).contains(&position)
        {
            self.pinned = None;
            self.project();
        }
        true
    }

    fn leave_cell(&mut self, row: usize) -> bool {
        if self.pinned != Some(row) {
            return false;
        }
        self.pinned = None;
        self.project();
        true
    }

    fn sort_column(&mut self, column: usize) -> bool {
        self.sort = crate::sorting::Sort::cycle(self.sort, column);
        self.reorder_from_top()
    }

    fn filter_column(&mut self, column: usize, text: String) -> bool {
        self.filters.set(column, text);
        self.reorder_from_top()
    }

    fn clear_filters(&mut self) -> bool {
        self.filters = grid::Filters::default();
        self.reorder_from_top()
    }

    /// Releases the pinned row, projects the rows again and scrolls back to the first one.
    fn reorder_from_top(&mut self) -> bool {
        self.pinned = None;
        self.project();
        self.scroll_to(0);
        true
    }

    fn zoom_to(&mut self, zoom: usize) -> bool {
        self.drag = None;
        let position = self.first_visible_ordinal();
        self.zoom = zoom;
        self.scroll_to(position);
        true
    }

    fn fit_columns(&mut self) -> bool {
        self.drag = None;
        self.fit_contents(None);
        true
    }

    /// Sets the width of `column`, or fits it to its contents when `width` is `None`.
    fn choose_width(&mut self, column: usize, width: Option<usize>) -> bool {
        self.drag = None;
        if width.is_some() {
            self.set_width(column, width);
        } else {
            self.fit_contents(Some(column));
        }
        true
    }

    fn start_resize(&mut self, column: usize, event: &PointerEvent) -> bool {
        if self.drag.is_some() || !event.is_primary() || event.button() != 0 {
            return false;
        }
        let handle = event.target_unchecked_into::<web_sys::Element>();
        let Some(track) = document().get_element_by_id(&format!("grid-column-{column}")) else {
            return false;
        };
        let pointer = event.pointer_id();
        if handle.set_pointer_capture(pointer).is_ok() {
            let initial_width = self.base_width(column);
            self.drag = Some(ColumnDrag {
                pointer,
                origin: event.client_x(),
                initial_width,
                preview_width: initial_width,
                original_style: column_style(initial_width, self.zoom),
                original_value: initial_width.to_string(),
                zoom: self.zoom,
                column,
                track,
                handle,
            });
        }
        false
    }

    fn move_resize(&mut self, pointer: i32, position: i32) -> bool {
        if let Some(drag) = self.drag.as_mut().filter(|drag| drag.pointer == pointer) {
            drag.preview(position);
        }
        false
    }

    fn end_resize(&mut self, pointer: i32, position: i32) -> bool {
        let Some(drag) = self.drag.take_if(|drag| drag.pointer == pointer) else {
            return false;
        };
        let width = drag.width_at(position);
        if width == drag.initial_width {
            return false;
        }
        self.set_width(drag.column, Some(width));
        true
    }

    fn cancel_resize(&mut self, pointer: i32) -> bool {
        self.drag.take_if(|drag| drag.pointer == pointer);
        false
    }
}

impl Component for Workbench {
    type Message = Message;
    type Properties = ();
    fn create(context: &Context<Self>) -> Self {
        let submission = mapp::Submission::from_location();
        let sheet = if submission.is_some() {
            initial_sample()
        } else {
            initial()
        };
        let fitted_widths = grid::fitted_widths(&sheet);
        let mut workbench = Self {
            manual_widths: vec![None; fitted_widths.len()],
            text_columns: vec![false; fitted_widths.len()],
            type_column: None,
            fitted_widths,
            generated_width: None,
            drag: None,
            sheet,
            quality: quality::Review::default(),
            findings: vec![],
            wikidata_groups: Vec::new(),
            wikidata_cache: WikidataResolutions::new(),
            choices: std::collections::BTreeMap::default(),
            batch: bulk::Draft::default(),
            undo: None,
            download: None,
            submission,
            paste: NodeRef::default(),
            book: None,
            filters: grid::Filters::default(),
            sort: None,
            visible_rows: Vec::new(),
            pinned: None,
            viewport: NodeRef::default(),
            zoom: 100,
            bucket: 0,
            scroll_after_render: None,
            focus: None,
            notice: String::new(),
            import_notice: String::new(),
            file_read: Job::default(),
            validation: Job::default(),
            dirty: false,
        };
        workbench.validate(context);
        if let Some(submission) = &mut workbench.submission {
            submission.load(context);
        }
        workbench
    }
    fn update(&mut self, context: &Context<Self>, message: Message) -> bool {
        match message {
            Message::BatchLoaded(number, reply) => self.finish_mapp_load(context, number, reply),
            Message::SheetSent(number, reply) => self.finish_mapp_send(context, number, reply),
            Message::RegistrationChecked(number, reply) => {
                self.finish_mapp_poll(context, number, reply)
            }
            Message::DownloadLabels => self.download_labels(),
            Message::Cancel => self.cancel_import(),
            Message::Loaded(number, filename, result) => {
                self.finish_file_read(context, number, &filename, result)
            }
            Message::WikidataVerified(number, results) => self.finish_lookup(number, results),
            Message::WikidataWaiting(number, seconds, retry) => {
                self.wait_for_wikidata(number, seconds, retry)
            }
            Message::Worksheet(name) => self.choose_worksheet(context, &name),
            Message::Scroll(bucket) => self.scroll(bucket),
            Message::LeaveCell(row) => self.leave_cell(row),
            _ if self.importing() || self.submission_inert() => false,
            Message::SendToMapp => self.send_to_mapp(context),
            Message::SelectTypeColumn(column) => {
                self.type_column = Some(column);
                true
            }
            Message::DeclareText(column, declared) => self.declare_text(context, column, declared),
            Message::BatchColumn(column) => {
                self.batch = bulk::Draft {
                    column,
                    ..bulk::Draft::default()
                };
                true
            }
            Message::BatchCurrent(value) => {
                self.batch.current = value;
                true
            }
            Message::BatchReplacement(value) => {
                self.batch.replacement = value;
                true
            }
            Message::ReplaceBatch => self.replace_batch(context),
            Message::UndoBatch => self.undo_batch(context),
            Message::ChooseWikidata(name, identifier) => {
                self.choose_wikidata(context, name, identifier)
            }
            Message::Set(row, column, value) => self.set_cell(context, row, column, value),
            Message::FilenameFirst(column) => self.move_filename_first(context, column),
            Message::AddRow => self.add_row(context),
            Message::AddColumn => self.add_column(context),
            Message::RemoveRow(row) => self.remove_row(context, row),
            Message::RemoveColumn(column) => self.remove_column(context, column),
            Message::Example => self.start_over(context, example),
            Message::SampleExample => self.start_over(context, sample_example),
            Message::Clear => self.start_over(
                context,
                if self.is_sample() {
                    initial_sample
                } else {
                    initial
                },
            ),
            Message::Files(names) => self.add_files(context, names),
            Message::Open(file) => self.open_file(context, file),
            Message::Paste => self.use_paste(context),
            Message::Verify => self.retry_lookup(context),
            Message::Download => self.download_verified(),
            Message::SortColumn(column) => self.sort_column(column),
            Message::Filter(column, text) => self.filter_column(column, text),
            Message::ClearFilters => self.clear_filters(),
            Message::Zoom(zoom) => self.zoom_to(zoom),
            Message::FitColumns => self.fit_columns(),
            Message::SetWidth(column, width) => self.choose_width(column, width),
            Message::StartResize(column, event) => self.start_resize(column, &event),
            Message::MoveResize(pointer, position) => self.move_resize(pointer, position),
            Message::EndResize(pointer, position) => self.end_resize(pointer, position),
            Message::CancelResize(pointer) => self.cancel_resize(pointer),
            Message::PairPage { left, right, page } => {
                self.quality.show_page(&self.sheet, left, right, page);
                true
            }
            Message::Focus(row, column) => {
                self.reveal(row, column);
                true
            }
        }
    }
    fn rendered(&mut self, _: &Context<Self>, _: bool) {
        if let Some(top) = self.scroll_after_render.take()
            && let Some(viewport) = self.viewport.cast::<web_sys::HtmlElement>()
        {
            viewport.set_scroll_top(top);
        }
        if let Some((row, column)) = self.focus.take()
            && let Some(input) = document()
                .get_element_by_id(&cell_id(row, column))
                .and_then(|element| element.dyn_into::<HtmlElement>().ok())
        {
            let _ = input.focus();
        }
    }
    fn view(&self, context: &Context<Self>) -> Html {
        self.workbench(context)
    }
}
