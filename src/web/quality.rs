mod differences;

use super::{Message, Workbench};
use crate::{column_pairs, composite, discrepancy, sheet::Sheet};
use differences::DifferencePage;
use std::borrow::Cow;
use yew::prelude::*;

#[derive(Default)]
pub(super) struct Review {
    composites: Vec<composite::Composite>,
    spellings: Vec<discrepancy::Discrepancy>,
    pairs: Vec<column_pairs::Pair>,
    open: Option<DifferencePage>,
}

impl Review {
    pub(super) fn refresh(&mut self, sheet: &Sheet) {
        self.composites = composite::detect(sheet);
        self.spellings = discrepancy::detect(sheet);
        self.pairs = column_pairs::detect(sheet);
        if let Some(open) = &mut self.open {
            if self.pairs.iter().any(|pair| {
                (pair.left, pair.right) == (open.left, open.right) && pair.exact < pair.compared
            }) {
                open.refresh(sheet);
            } else {
                self.open = None;
            }
        }
    }

    pub(super) fn close_differences(&mut self) {
        self.open = None;
    }

    pub(super) fn show_page(
        &mut self,
        sheet: &Sheet,
        left: usize,
        right: usize,
        page: Option<usize>,
    ) {
        if let Some(page) = page {
            let open = match &mut self.open {
                Some(open) if (open.left, open.right) == (left, right) => open,
                _ => self.open.insert(DifferencePage::new(sheet, left, right)),
            };
            open.set_page(page);
        } else {
            self.close_differences();
        }
    }
}

fn column_label(header: &[String], column: usize, other: usize) -> Cow<'_, str> {
    let name = header.get(column).map_or("", String::as_str);
    if name.trim().is_empty() {
        format!("Column {}", column + 1).into()
    } else if header.get(other).is_some_and(|other| other == name) {
        format!("{name} (column {})", column + 1).into()
    } else {
        name.into()
    }
}

fn cell_evidence(row: &[String], column: usize) -> Html {
    match row.get(column).map(String::as_str) {
        None => html! {<em>{"Absent cell"}</em>},
        Some("") => html! {<em>{"Empty cell"}</em>},
        Some(value) => html! {<code>{value}</code>},
    }
}

impl Workbench {
    pub(super) fn quality_review(&self, context: &Context<Self>) -> Html {
        let review = &self.quality;
        let count = review.spellings.len() + review.composites.len() + review.pairs.len();
        if count == 0 {
            return Html::default();
        }
        let header = &self.sheet[0];
        let busy = self.importing();
        html! {
            <details class="bulk-edit quality-review">
                <summary>{format!("Data quality suggestions ({count})")}</summary>
                <p>{"Optional checks across the whole sheet. These suggestions do not block download."}</p>
                <ul class="findings">{for review.spellings.iter().map(|finding| {
                    let row = finding.row;
                    let column = finding.column;
                    let rows = if finding.occurrences == 1 { "row" } else { "rows" };
                    let replacement = finding.candidate.clone();
                    html! {<li class="warning"><strong>{"Possible spelling discrepancy"}</strong><code>{&header[column]}</code>
                        <span>{format!("‘{}’ occurs in {} {rows}. ‘{}’ occurs in {} rows.",finding.observed,finding.occurrences,finding.candidate,finding.candidate_count)}</span>
                        <button disabled={busy} onclick={context.link().callback(move |_|Message::Focus(row,column))}>{format!("Inspect row {}",row+1)}</button>
                        <button disabled={busy} onclick={context.link().callback(move |_|Message::Set(row,column,replacement.clone()))}>{format!("Use ‘{}’ in row {}",finding.candidate,row+1)}</button>
                    </li>}
                })}
                {for review.composites.iter().map(|finding| {
                    let column = finding.column;
                    let row = finding.example_row;
                    let example = &self.sheet[row];
                    let parts = finding.parts.iter().map(|&index| html!{<li><code>{&header[index]}</code>{" = "}<code>{&example[index]}</code></li>});
                    html! {<li class="warning"><strong>{"Possible composite column"}</strong><code>{&header[column]}</code>
                        <span>{format!("Joining these fields with ‘{}’ reproduces the value in all {} non-missing rows. Example from row {}: {}",finding.separator,finding.support,row+1,example[column])}</span>
                        <ol>{for parts}</ol>
                        <button disabled={busy} onclick={context.link().callback(move |_|Message::Focus(row,column))}>{format!("Inspect row {}",row+1)}</button>
                    </li>}
                })}
                {for review.pairs.iter().map(|pair| self.pair_finding(context, pair))}
                </ul>
            </details>
        }
    }

    fn pair_finding(&self, context: &Context<Self>, pair: &column_pairs::Pair) -> Html {
        let (left, right) = (pair.left, pair.right);
        let left_label = column_label(&self.sheet[0], left, right);
        let right_label = column_label(&self.sheet[0], right, left);
        let difference_count = pair.compared - pair.exact;
        let difference_label = match difference_count {
            0 => "No differing rows.".to_owned(),
            1 => "1 row differs.".to_owned(),
            count => format!("{count} rows differ."),
        };
        let open = self
            .quality
            .open
            .as_ref()
            .filter(|open| (open.left, open.right) == (left, right));
        let navigate = |page| {
            context
                .link()
                .callback(move |_| Message::PairPage { left, right, page })
        };
        let busy = self.importing();
        html! {
            <li class="warning pair-finding">
                <strong>{"Similar columns"}</strong>
                <span><code>{left_label.as_ref()}</code>{" and "}<code>{right_label.as_ref()}</code></span>
                <span>{format!("{} of {} compared rows match exactly. {difference_label}", pair.exact, pair.compared)}</span>
                if let Some(affix) = &pair.affix {
                    <span><code>{if affix.column == left { left_label.as_ref() } else { right_label.as_ref() }}</code>
                        {if affix.prefix { " has the extra prefix " } else { " has the extra suffix " }}
                        <code>{&affix.text}</code>{" in every differing row."}</span>
                }
                <span>{"Before keeping just one column, check whether they have distinct meanings or downstream links depend on either one."}</span>
                if difference_count > 0 {
                    <button disabled={busy} aria-expanded={open.is_some().to_string()} onclick={navigate(open.is_none().then_some(0))}>
                        {if open.is_some() { "Hide differing rows" } else { "Show differing rows" }}
                    </button>
                }
                if let Some(open) = open {
                    <table class="pair-differences">
                        <caption class="sr">{"Differing rows with original sheet row numbers"}</caption>
                        <thead><tr><th scope="col">{"Row"}</th><th scope="col">{left_label.as_ref()}</th><th scope="col">{right_label.as_ref()}</th></tr></thead>
                        <tbody>{for open.visible_rows().iter().map(|&row| html! {
                            <tr key={row}><th scope="row">
                                <button disabled={busy} aria-label={format!("Inspect row {}", row + 1)}
                                    onclick={context.link().callback(move |_| Message::Focus(row, left))}>{row + 1}</button>
                            </th><td>{cell_evidence(&self.sheet[row], left)}</td><td>{cell_evidence(&self.sheet[row], right)}</td></tr>
                        })}</tbody>
                    </table>
                    if open.page_count() > 1 {
                        <div class="actions">
                            <button disabled={busy || open.page == 0} onclick={navigate(Some(open.page.saturating_sub(1)))}>{"Previous"}</button>
                            <span role="status">{format!("Page {} of {}", open.page + 1, open.page_count())}</span>
                            <button disabled={busy || open.page + 1 >= open.page_count()} onclick={navigate(Some(open.page + 1))}>{"Next"}</button>
                        </div>
                    }
                }
            </li>
        }
    }
}
