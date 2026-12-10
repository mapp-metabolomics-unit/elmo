use super::{Message, Workbench, cell_id, column_style, grid, suggestions};
use crate::column_types::{CellType, classify};
use crate::sample_sheet::{Field, UNDETERMINED};
use crate::sheet::{Finding, FindingKind};
use crate::sorting::Direction;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use wasm_bindgen::JsCast;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::html::Scope;
use yew::prelude::*;

/// Severity class of each marked cell, keyed by sheet row and column.
type Marks = HashMap<(usize, usize), &'static str>;

impl Workbench {
    pub(super) fn workbench(&self, context: &Context<Self>) -> Html {
        let keep_fragment = self.submission.is_some();
        let show_editor = self.show_editor();
        let inert = self.submission_inert().then_some("");
        html! { <>
            if show_editor {
                <a class="skip-link" href="#editor" onclick={section_link("editor", keep_fragment)}>{"Skip to sheet"}</a>
            }
            {app_bar(keep_fragment, show_editor)}
            <main id="workspace">
                {self.submission_panel(context)}
                if show_editor {
                    {self.import_panel(context)}
                    <div class="work-area" {inert}>
                        {self.sheet_panel(context)}
                        {self.validation_panel(context)}
                    </div>
                    {field_guide(self.is_sample())}
                }
                <footer>{"MAPP metabolomics unit"}<span>{"elmo / "}<i>{"Tonna galea"}</i></span></footer>
            </main>
        </> }
    }

    fn import_panel(&self, context: &Context<Self>) -> Html {
        let link = context.link();
        let busy = self.importing();
        let import_file = link.batch_callback(|event: Event| {
            let input = event.target_unchecked_into::<HtmlInputElement>();
            let file = input.files().and_then(|files| files.get(0));
            input.set_value("");
            file.map(Message::Open)
        });
        let files = link.callback(|event: Event| {
            let input = event.target_unchecked_into::<HtmlInputElement>();
            let names = input
                .files()
                .into_iter()
                .flat_map(|files| {
                    (0..files.length())
                        .filter_map(move |index| files.get(index).map(|file| file.name()))
                })
                .collect();
            input.set_value("");
            Message::Files(names)
        });
        html! {
            <section class="intake" aria-labelledby="import-heading" inert={self.submission_inert().then_some("")}>
                <div class="import-strip"><div class="import-title"><h2 id="import-heading">{"Start a sheet"}</h2><p>{"TSV, CSV or XLSX"}</p></div>
                    <div class="actions">
                        <label class={classes!("upload", "primary",busy.then_some("disabled"))}>{"Import metadata"}<input aria-label="Import metadata" type="file" accept=".tsv,.csv,.xlsx" onchange={import_file} disabled={busy}/></label>
                        if !self.is_sample() {
                            <label class={classes!("upload",busy.then_some("disabled"))}>{"Add acquisition filenames"}<input aria-label="Add acquisition filenames" type="file" accept=".mzML,.mzXML" multiple=true onchange={files} disabled={busy}/></label>
                        }
                        <button disabled={busy} onclick={link.callback(|_|Message::Example)}>{"Load acquisition example"}</button>
                        <button disabled={busy} onclick={link.callback(|_|Message::SampleExample)}>{"Load sample example"}</button>
                    </div>
                </div>
                if !self.import_notice.is_empty() {
                    <p class="import-notice" role="status">{&self.import_notice}</p>
                }
                if busy {<button onclick={link.callback(|_|Message::Cancel)}>{"Cancel import"}</button>}
                if let Some((_,names))=&self.book {
                    <label class="sheet-choice">{"Worksheet"}<select aria-label="Worksheet" onchange={link.callback(|event:Event|Message::Worksheet(event.target_unchecked_into::<HtmlSelectElement>().value()))}>
                        <option value="" selected=true disabled=true>{"Choose a worksheet"}</option>
                        {for names.iter().map(|name|html!{<option value={name.clone()}>{name}</option>})}
                    </select></label>
                }
                <details class="paste-panel"><summary>{"Paste a spreadsheet selection or delimited text"}</summary>
                    <textarea ref={self.paste.clone()} aria-label="Paste metadata" placeholder="Paste the header and data rows here" disabled={busy}/>
                    <button disabled={busy} onclick={link.callback(|_|Message::Paste)}>{"Use pasted table"}</button>
                </details>
            </section>
        }
    }

    fn sheet_panel(&self, context: &Context<Self>) -> Html {
        let sample = self.is_sample();
        let count = self.sheet.len().saturating_sub(1);
        let append_qids = self.download.is_some()
            && !self.sheet[0]
                .iter()
                .any(|header| header == "taxon_wikidata_qid");
        let display_width = self.width() + usize::from(append_qids);
        let shown = self.visible_rows.len();
        html! {
            <section class="panel sheet-panel" id="editor" aria-labelledby="sheet-heading">
                <header class="panel-heading"><h2 id="sheet-heading">{if sample {"Sample sheet"} else {"Acquisition sheet"}}</h2><span class="sheet-size">{format!("{count} {} · {display_width} {}", if count==1 {"row"} else {"rows"}, if display_width==1 {"column"} else {"columns"})}</span></header>
                {self.sheet_actions(context)}
                {self.grid_tools(context)}
                <datalist id="sample-types"><option value="blank"/><option value="sample"/><option value="QC"/></datalist>
                <span class="sr" id="column-sizing-help">{"Use Left and Right arrows to adjust by 16 pixels at 100% zoom. Press Enter or double-click to fit this column."}</span>
                {self.grid(context, append_qids)}
                if count == 0 {
                    <div class="sheet-empty">
                        <strong>{if sample {"No samples yet"} else {"No acquisitions yet"}}</strong>
                        <p>{if sample {"Add a row for each tube, or import a sheet above."} else {"Add a row to enter a filename, or import a sheet above."}}</p>
                    </div>
                }
                if count > 0 && shown == 0 {<p class="sheet-empty">{"No rows match these filters."}</p>}
                <div class="sheet-foot">{"Edit headers and cells directly. Filters show matching rows. Downloads include the entire sheet."}</div>
                <div class="type-key" aria-label="Cell types"><strong>{"Cell types"}</strong><span class="type-number">{"Number"}</span><span class="type-boolean">{"Boolean"}</span><span class="type-date">{"Date"}</span><span class="type-datetime">{"Timestamp"}</span><span>{"Text"}</span><span class="type-missing">{"Missing"}</span></div>
                if !sample { {self.type_controls(context)} }
                {self.batch_editor(context)}
            </section>
        }
    }

    fn sheet_actions(&self, context: &Context<Self>) -> Html {
        let link = context.link();
        let busy = self.importing();
        html! {
            <div class="sheet-tools"><div class="actions">
                <button disabled={busy} onclick={link.callback(|_|Message::AddRow)}>{"+ Row"}</button>
                <button disabled={busy} onclick={link.callback(|_|Message::AddColumn)}>{"+ Column"}</button>
                if let Some(column)=self.sheet[0].iter().position(|name|name=="filename").filter(|column|*column>0 && !self.is_sample()) {
                    <button disabled={busy} onclick={link.callback(move |_|Message::FilenameFirst(column))}>{"Move filename first"}</button>
                }
            </div><button disabled={busy} onclick={link.callback(|_|Message::Clear)}>{"New sheet"}</button></div>
        }
    }

    fn grid_tools(&self, context: &Context<Self>) -> Html {
        let link = context.link();
        let busy = self.importing();
        let count = self.sheet.len().saturating_sub(1);
        let shown = self.visible_rows.len();
        let zoom = self.zoom;
        html! {
            <div class="sheet-tools grid-tools">
                <label>{"Grid zoom "}<select aria-label="Grid zoom" disabled={busy}
                    onchange={link.batch_callback(|event:Event|event.target_unchecked_into::<HtmlSelectElement>().value().parse().ok().map(Message::Zoom))}>
                    {for grid::ZOOMS.into_iter().map(|percent|html!{<option value={percent.to_string()} selected={zoom==percent}>{format!("{percent}%")}</option>})}
                </select></label>
                <button disabled={busy} onclick={link.callback(|_|Message::FitColumns)}>{"Fit columns"}</button>
                <span role="status">{format!("Showing {shown} of {count} rows")}</span>
                <button disabled={busy||self.filters.is_empty()} onclick={link.callback(|_|Message::ClearFilters)}>{"Clear filters"}</button>
            </div>
        }
    }

    fn grid(&self, context: &Context<Self>, append_qids: bool) -> Html {
        let link = context.link();
        let zoom = self.zoom;
        let bucket = self.bucket;
        let height = grid::row_height(zoom);
        let shown = self.visible_rows.len();
        let viewport = self.viewport.clone();
        let onscroll = link.batch_callback(move |_| {
            let top = viewport.cast::<web_sys::HtmlElement>()?.scroll_top();
            let next = grid::bucket(usize::try_from(top).unwrap_or(0), zoom);
            (next != bucket).then_some(Message::Scroll(next))
        });
        let table = Grid::new(self, link, append_qids);
        html! {
            <div class="table-scroll" role="region" aria-label={if self.is_sample() {"Sample sheet grid"} else {"Acquisition sheet grid"}} tabindex="0" ref={self.viewport.clone()} {onscroll}
                style={format!("--row-height:{height}px;--grid-scale:{zoom}%;--grid-max:{}px", grid::MAX_VIEWPORT)}>
                <table id="acquisition-grid" aria-labelledby="sheet-heading" aria-rowcount={(shown+1).to_string()}>
                    {table.columns()}
                    {table.header()}
                    {table.body()}
                </table>
            </div>
        }
    }

    /// Returns the severity class of every finding and taxon match on the header row or on one of
    /// the rendered `rows`.
    fn marks(&self, rows: &[usize]) -> Marks {
        let mut marked = HashMap::new();
        let visible_sources: HashSet<_> =
            if self.wikidata_groups.is_empty() && self.findings.is_empty() {
                HashSet::default()
            } else {
                rows.iter().copied().collect()
            };
        for group in &self.wikidata_groups {
            for &row in &group.rows {
                if visible_sources.contains(&row) {
                    marked.insert((row, group.column), "warning");
                }
            }
        }
        for finding in &self.findings {
            if finding.row == 0 || visible_sources.contains(&finding.row) {
                let severity = marked
                    .entry((finding.row, finding.column))
                    .or_insert("warning");
                if finding.kind != FindingKind::Warning {
                    *severity = "error";
                }
            }
        }
        marked
    }

    fn validation_panel(&self, context: &Context<Self>) -> Html {
        let link = context.link();
        let busy = self.importing();
        html! {
            <section class="panel review" id="review" aria-labelledby="validation-heading">
                <header class="panel-heading"><h2 id="validation-heading">{"Validation"}</h2></header>
                <div class="review-controls"><p>{if self.submission.is_some() {
                    "Cells are checked as you edit. After you pause, the workbench checks each distinct scientific name on Wikidata. Use Send to MAPP to submit the verified sheet."
                } else {
                    "Cells are checked as you edit. After you pause, the workbench checks each distinct scientific name on Wikidata. Only taxon queries leave this browser."
                }}</p>
                    <div class="actions"><button class="primary" disabled={busy||self.download.is_none()} onclick={link.callback(|_|Message::Download)}>{"Download TSV"}</button>
                        if self.findings.iter().any(|finding| finding.kind == FindingKind::Warning) {
                            <button disabled={self.checking() || busy} onclick={link.callback(|_|Message::Verify)}>{"Retry lookup"}</button>
                        }
                    </div>
                </div>
                <div class={classes!("review-status", self.review_severity())}
                    role="status" aria-live="polite">{&self.notice}</div>
                <div class="review-results">
                    {self.taxon_review(context)}
                    {self.findings_list(context)}
                    {self.quality_review(context)}
                </div>
            </section>
        }
    }

    /// Returns `error` when a finding is an error, `warning` when only warnings or taxon matches
    /// remain, and `None` when nothing needs review.
    fn review_severity(&self) -> Option<&'static str> {
        if self
            .findings
            .iter()
            .any(|finding| finding.kind != FindingKind::Warning)
        {
            Some("error")
        } else if !(self.findings.is_empty() && self.wikidata_groups.is_empty()) {
            Some("warning")
        } else {
            None
        }
    }

    fn findings_list(&self, context: &Context<Self>) -> Html {
        if self.findings.is_empty() {
            return Html::default();
        }
        let link = context.link();
        let busy = self.importing();
        html! { <>
            <h3 class="finding-title">{format!("{} {}",self.findings.len(),if self.findings.len()==1 {"finding"} else {"findings"})}</h3>
            <ol class="findings">{for self.findings.iter().take(40).map(|finding| self.finding_item(link, busy, finding))}</ol>
            if self.findings.len()>40 {<p class="findings-limit">{"Showing the first 40 findings. Correct these cells to reveal the rest."}</p>}
        </> }
    }

    fn finding_item(&self, link: &Scope<Self>, busy: bool, finding: &Finding) -> Html {
        let row = finding.row;
        let column = finding.column;
        let action = if row >= self.sheet.len() {
            link.callback(|_| Message::AddRow)
        } else if column >= self.width() {
            link.callback(|_| Message::AddColumn)
        } else {
            link.callback(move |_| Message::Focus(row, column))
        };
        let correction = self.sample_type_correction(row, column);
        let warning = finding.kind == FindingKind::Warning;
        let severity = if warning { "Warning" } else { "Error" };
        let helper = self.spelling_helper(link, finding);
        html! {<li class={if warning {"warning"} else {"error"}}><button class="cell-location" disabled={busy} onclick={action}>{format!("{severity} · Row {} · col {}",row+1,column+1)}</button><span>{&finding.message}</span>{helper}if let Some(value)=correction {<button disabled={busy} onclick={link.callback(move |_|Message::Set(row,column,value.into()))}>{format!("Use {value}")}</button>}</li>}
    }

    /// Returns the canonical `sample_type` value that differs from the cell only in case or
    /// surrounding whitespace.
    fn sample_type_correction(&self, row: usize, column: usize) -> Option<&'static str> {
        (!self.is_sample()
            && row > 0
            && self.sheet[0]
                .get(column)
                .is_some_and(|name| name == "sample_type"))
        .then(|| self.sheet.get(row)?.get(column))
        .flatten()
        .and_then(|value| {
            ["blank", "sample", "QC"].into_iter().find(|candidate| {
                *candidate != value && candidate.eq_ignore_ascii_case(value.trim())
            })
        })
    }

    /// Returns the scientific name suggestions for a spelling finding, and nothing otherwise.
    fn spelling_helper(&self, link: &Scope<Self>, finding: &Finding) -> Html {
        let FindingKind::Spelling { entered, search } = &finding.kind else {
            return Html::default();
        };
        let row = finding.row;
        let column = finding.column;
        let entered = entered.clone();
        let cell_value = self.sheet[row][column].clone();
        let onchoose = link.batch_callback(move |name: String| {
            crate::editor::replace_name(&cell_value, &entered, &name)
                .map(|value| Message::Set(row, column, value))
        });
        html! {<suggestions::Suggestions key={format!("{row}/{column}/{search}")} term={search.clone()} {onchoose}/>}
    }
}

/// One render of the sheet grid, holding what its header and body cells share.
struct Grid<'view> {
    workbench: &'view Workbench,
    link: &'view Scope<Workbench>,
    busy: bool,
    width: usize,
    append_qids: bool,
    sample_amount: Option<usize>,
    window: Range<usize>,
    marks: Marks,
}

impl<'view> Grid<'view> {
    fn new(workbench: &'view Workbench, link: &'view Scope<Workbench>, append_qids: bool) -> Self {
        let window = grid::window(
            workbench.bucket,
            workbench.visible_rows.len(),
            workbench.zoom,
        );
        let marks = workbench.marks(&workbench.visible_rows[window.clone()]);
        Self {
            workbench,
            link,
            busy: workbench.importing(),
            width: workbench.width(),
            append_qids,
            sample_amount: workbench
                .is_sample()
                .then(|| {
                    workbench.sheet[0]
                        .iter()
                        .position(|header| header == Field::AMOUNT.name())
                })
                .flatten(),
            window,
            marks,
        }
    }

    fn display_width(&self) -> usize {
        self.width + usize::from(self.append_qids)
    }

    fn columns(&self) -> Html {
        let count = self.workbench.sheet.len().saturating_sub(1);
        let zoom = self.workbench.zoom;
        html! {
            <colgroup>
                <col style={format!("width:max(4em,calc({}ch + 1.2em))",(count+1).ilog10()+1)}/>
                {for (0..self.display_width()).map(|column|html!{<col id={format!("grid-column-{column}")} style={column_style(self.workbench.base_width(column),zoom)}/>})}
                <col class="row-action-track"/>
            </colgroup>
        }
    }

    fn header(&self) -> Html {
        let width = self.width;
        html! {
            <thead><tr><th scope="col" class="row-index">{"Row"}</th>
                {for (0..width).map(|column| self.header_cell(column))}
                if self.append_qids {<th scope="col" class="data-header" aria-sort={self.aria_sort(width)}><code>{"taxon_wikidata_qid"}</code>{self.column_tools(width,"taxon_wikidata_qid")}{self.separator(width,"taxon_wikidata_qid")}</th>}
                <th scope="col" class="row-action"><span class="sr">{"Row actions"}</span></th>
            </tr></thead>
        }
    }

    fn header_cell(&self, column: usize) -> Html {
        let name = self.workbench.sheet[0]
            .get(column)
            .map_or("", String::as_str);
        html! {<th scope="col" class="data-header" aria-sort={self.aria_sort(column)}><div class="header-cell">{self.cell(0,column)}<button class="remove" title="Remove column" aria-label={format!("Remove column {}",column+1)} disabled={self.busy} onclick={self.link.callback(move |_|Message::RemoveColumn(column))}>{"×"}</button></div>{self.column_tools(column,name)}{self.separator(column,name)}</th>}
    }

    fn body(&self) -> Html {
        let shown = self.workbench.visible_rows.len();
        let rows = &self.workbench.visible_rows[self.window.clone()];
        html! {
            <tbody>
                {self.spacer("before",self.window.start)}
                {for rows.iter().enumerate().map(|(offset,&row)| self.row(offset,row))}
                {self.spacer("after",shown-self.window.end)}
            </tbody>
        }
    }

    fn row(&self, offset: usize, row: usize) -> Html {
        html! {<tr key={row} aria-rowindex={(self.window.start+offset+2).to_string()}><th scope="row" class="row-index">{row+1}</th>{for (0..self.width).map(|column|html!{<td>{self.cell(row,column)}</td>})}
        {self.qid_cell(row)}
        <td class="row-action"><button class="remove" aria-label={format!("Remove row {}",row+1)} title="Remove row" disabled={self.busy} onclick={self.link.callback(move |_|Message::RemoveRow(row))}>{"×"}</button></td></tr>}
    }

    /// Returns the verified `taxon_wikidata_qid` cell appended to `row`, or nothing when the sheet
    /// supplies that column itself or has no verified output.
    fn qid_cell(&self, row: usize) -> Html {
        let Some(output) = self
            .workbench
            .download
            .as_ref()
            .filter(|_| self.append_qids)
        else {
            return Html::default();
        };
        let value = &output.qids[row - 1];
        let kind = classify(value, true);
        html! {<td><output class={kind.class()} aria-description={kind.label()} title={value.clone()} aria-label={format!("Row {} taxon_wikidata_qid",row+1)}>{value}</output></td>}
    }

    fn cell(&self, row: usize, column: usize) -> Html {
        let workbench = self.workbench;
        let field = workbench.sheet[0].get(column).map_or("", String::as_str);
        let label = if row == 0 {
            format!("Column {} header", column + 1)
        } else {
            format!("Row {} {}", row + 1, field)
        };
        let severity = self.marks.get(&(row, column)).copied();
        let verified = (field == "taxon_wikidata_qid")
            .then(|| workbench.download.as_ref()?.qids.get(row.checked_sub(1)?))
            .flatten();
        let value = verified
            .or_else(|| workbench.sheet[row].get(column))
            .cloned()
            .unwrap_or_default();
        let datatype = (row > 0).then(|| classify(&value, workbench.cell_is_text(column)));
        let title = datatype.map_or_else(
            || field.to_owned(),
            |kind| format!("{} · {value}", kind.label()),
        );
        let onblur = (workbench.pinned == Some(row))
            .then(|| self.link.callback(move |_| Message::LeaveCell(row)));
        let busy = self.busy;
        if row > 0
            && workbench.is_sample()
            && let Some(field) = Field::from_header(field)
        {
            let amount_is_nd = self
                .sample_amount
                .and_then(|column| workbench.sheet[row].get(column))
                .is_some_and(|value| value == UNDETERMINED);
            if let Some(options) = field.choices(amount_is_nd) {
                let listed = options.clone().any(|option| option == value);
                let onchange = self.link.callback(move |event: Event| {
                    Message::Set(
                        row,
                        column,
                        event.target_unchecked_into::<HtmlSelectElement>().value(),
                    )
                });
                return html! {
                    <select id={cell_id(row,column)} aria-label={label} aria-invalid={severity.is_some().to_string()}
                        class={classes!(datatype.map(CellType::class), severity)} {title}
                        {onchange} {onblur} disabled={busy}>
                        if !listed {
                            <option value={value.clone()} selected=true disabled=true>{if value.is_empty() {"Choose…"} else {&value}}</option>
                        }
                        {for options.map(|option| html!{<option value={option} selected={option == value}>{option}</option>})}
                    </select>
                };
            }
        }
        let suggestions =
            (row > 0 && !workbench.is_sample() && field == "sample_type").then_some("sample-types");
        let oninput = self.link.callback(move |event: InputEvent| {
            Message::Set(
                row,
                column,
                event.target_unchecked_into::<HtmlInputElement>().value(),
            )
        });
        html! {
            <input id={cell_id(row,column)} aria-label={label} aria-invalid={severity.is_some().to_string()}
                class={classes!(datatype.map(CellType::class), severity)} {title} aria-description={datatype.map(CellType::label)} type="text" list={suggestions}
                {value} {oninput} {onblur} disabled={busy} autocomplete="off" spellcheck="false" />
        }
    }

    fn direction(&self, column: usize) -> Option<Direction> {
        self.workbench
            .sort
            .filter(|sort| sort.column == column)
            .map(|sort| sort.direction)
    }

    fn aria_sort(&self, column: usize) -> Option<&'static str> {
        self.direction(column).map(|order| match order {
            Direction::Ascending => "ascending",
            Direction::Descending => "descending",
        })
    }

    fn column_tools(&self, column: usize, name: &str) -> Html {
        let fallback;
        let name = if name.is_empty() {
            fallback = format!("column {}", column + 1);
            &fallback
        } else {
            name
        };
        let (icon, action): (_, yew::AttrValue) = match self.direction(column) {
            None => ("↕", format!("Sort {name} ascending").into()),
            Some(Direction::Ascending) => ("↑", format!("Sort {name} descending").into()),
            Some(Direction::Descending) => ("↓", "Restore original row order".into()),
        };
        let busy = self.busy;
        let link = self.link;
        html! {<div class="column-tools">
            <input class="column-filter" type="search" aria-label={format!("Filter {name}")} placeholder="Filter…"
                value={self.workbench.filters.text(column).to_owned()} disabled={busy}
                oninput={link.callback(move |event: InputEvent| Message::Filter(column, event.target_unchecked_into::<HtmlInputElement>().value()))} />
            <button class="column-sort" type="button" aria-label={action.clone()} title={action}
                disabled={busy} onclick={link.callback(move |_| Message::SortColumn(column))}>{icon}</button>
        </div>}
    }

    fn separator(&self, column: usize, name: &str) -> Html {
        let base = self.workbench.base_width(column);
        let maximum = grid::MAX_WIDTH.max(base);
        let label = if name.is_empty() {
            format!("Resize column {}", column + 1)
        } else {
            format!("Resize {name} column")
        };
        let link = self.link;
        let busy = self.busy;
        let onkeydown = link.batch_callback(move |event: KeyboardEvent| {
            let width = match event.key().as_str() {
                "ArrowLeft" => Some(base.saturating_sub(16).max(grid::MIN_WIDTH)),
                "ArrowRight" => Some(base.saturating_add(16).min(maximum)),
                "Enter" => None,
                _ => return None,
            };
            event.prevent_default();
            (width != Some(base)).then_some(Message::SetWidth(column, width))
        });
        let cancel = link.callback(|event: PointerEvent| Message::CancelResize(event.pointer_id()));
        html! {<span class="column-resizer" role="separator" aria-orientation="vertical"
        tabindex={if busy {"-1"} else {"0"}} aria-disabled={busy.to_string()}
        aria-label={label} aria-describedby="column-sizing-help" aria-controls="acquisition-grid"
        aria-valuemin={grid::MIN_WIDTH.to_string()} aria-valuemax={maximum.to_string()}
        aria-valuenow={base.to_string()} title="Drag to resize. Double-click or press Enter to fit."
        {onkeydown} ondblclick={link.callback(move |_|Message::SetWidth(column,None))}
        onpointerdown={link.callback(move |event|Message::StartResize(column,event))}
        onpointermove={link.callback(|event: PointerEvent|Message::MoveResize(event.pointer_id(),event.client_x()))}
        onpointerup={link.callback(|event: PointerEvent|Message::EndResize(event.pointer_id(),event.client_x()))}
        onpointercancel={cancel.clone()} onlostpointercapture={cancel} />}
    }

    fn spacer(&self, key: &'static str, count: usize) -> Html {
        let height = grid::row_height(self.workbench.zoom);
        html! {
            <tr {key} aria-hidden="true" class="grid-spacer">
                <td colspan={(self.display_width() + 2).to_string()} style={format!("height:{}px",count * height)}></td>
            </tr>
        }
    }
}

fn section_link(section: &'static str, keep_fragment: bool) -> Option<Callback<MouseEvent>> {
    keep_fragment.then(|| {
        Callback::from(move |event: MouseEvent| {
            event.prevent_default();
            if let Some(target) = super::document().get_element_by_id(section) {
                target.scroll_into_view();
                if let Ok(element) = target.dyn_into::<web_sys::HtmlElement>()
                    && element.set_attribute("tabindex", "-1").is_ok()
                {
                    let _ = element.focus();
                }
            }
        })
    })
}

fn app_bar(keep_fragment: bool, show_editor: bool) -> Html {
    html! {
        <header class="app-bar"><div class="app-bar-inner">
            <a href="#workspace" onclick={section_link("workspace", keep_fragment)} class="wordmark"><svg aria-hidden="true" width="25" height="25" viewBox="0 0 24 24" fill="none"><rect x="2" y="3" width="20" height="20" rx="3" fill="currentColor"/><path d="M5 8h14M9 8v10M5 13h14" stroke="white" stroke-width="1.5"/></svg>{"elmo"}</a>
            <h1>{"Sample sheet workbench"}</h1>
            if show_editor {
                <nav aria-label="Workbench sections">
                    <a href="#editor" onclick={section_link("editor", keep_fragment)}>{"Sheet"}</a>
                    <a href="#review" onclick={section_link("review", keep_fragment)}>{"Validation"}</a>
                    <a href="#guide" onclick={section_link("guide", keep_fragment)}>{"Field guide"}</a>
                </nav>
            }
        </div></header>
    }
}

fn field_guide(sample: bool) -> Html {
    html! {
        <section class="guide" id="guide" aria-labelledby="guide-heading"><h2 id="guide-heading">{"Field guide"}</h2><dl>
            if sample {
                <dt><code>{"sample_label"}</code></dt><dd>{"Use one unique client label per tube, with no leading or trailing spaces."}</dd>
                <dt><code>{"material"}</code>{" and "}<code>{"sample_form"}</code></dt><dd>{"Choose what the material is and how it arrives, such as leaf and dry extract."}</dd>
                <dt><code>{"amount"}</code></dt><dd>{"Enter a positive decimal, choose a unit, and mark the amount measured or estimated. Enter ND when the amount is undetermined."}</dd>
            } else {
                <dt><code>{"filename"}</code></dt><dd>{"The first column. Use a unique acquisition filename ending in .mzML or .mzXML, including the exact capitalization. Adding files reads only their names."}</dd>
                <dt><code>{"sample_type"}</code></dt><dd>{"Choose blank, sample, or QC. For an imported code such as BK, confirm the acquisition role before changing it."}</dd>
            }
            <dt><code>{"taxon_scientific_name"}</code></dt><dd>{"Enter the scientific name recorded on Wikidata. For mixed sources, separate the names with commas."}</dd>
            <dt><code>{"taxon_wikidata_qid"}</code></dt><dd>{"Validation fills this column using Wikidata’s taxon name property (P225). Mixed sources keep the same order. If several items match the exact name, inspect their Wikidata records and choose one. An identifier supplied in the sheet must match."}</dd>
            if sample {
                <dt>{"Missing biological context"}</dt><dd><strong>{"NA · not applicable. "}</strong>{"No source organism applies. "}<strong>{"ND · not determined. "}</strong>{"The source organism is unknown."}</dd>
            } else {
                <dt>{"Missing biological context"}</dt><dd><strong>{"NA · not applicable. "}</strong>{"No source organism applies, as in a solvent blank. "}<strong>{"ND · not determined. "}</strong>{"A biological source exists but its identity is unknown. Choose the value deliberately. A pooled QC with known source organisms should list them."}</dd>
            }
            <dt>{"Other columns"}</dt><dd>{if sample {"Keep study factors such as treatment. Give each column a unique name and a value for every tube."} else {"Keep study factors such as treatment or injection order. Every included column needs a unique name and a value for every acquisition. Remove unused columns explicitly."}}</dd>
        </dl></section>
    }
}
