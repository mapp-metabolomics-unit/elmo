use super::{Message, Workbench};
use crate::column_types::is_study_field;
use crate::sample_sheet::Field;
use web_sys::{HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

impl Workbench {
    pub(super) fn is_study_column(&self, column: usize) -> bool {
        self.sheet[0]
            .get(column)
            .is_some_and(|header| is_study_field(header))
    }

    pub(super) fn cell_is_text(&self, column: usize) -> bool {
        if self.is_sample() {
            return self.sheet[0].get(column).is_none_or(|header| {
                !is_study_field(header)
                    || Field::from_header(header).is_some_and(|field| field != Field::AMOUNT)
            });
        }
        !self.is_study_column(column) || self.text_columns.get(column) == Some(&true)
    }

    pub(super) fn type_controls(&self, context: &Context<Self>) -> Html {
        let columns = self.sheet[0]
            .iter()
            .enumerate()
            .filter(|(_, header)| is_study_field(header));
        let selected = self
            .type_column
            .filter(|&column| self.is_study_column(column))
            .or_else(|| columns.clone().next().map(|(column, _)| column));
        let link = context.link();
        html! {
            <details class="bulk-edit column-types"><summary>{"Column types"}</summary>
                <p>{"Study columns use automatic type checks. Declare a text identifier to allow mixed values such as 1 and 5n. Declarations apply only to the open sheet. Reapply them after import."}</p>
                if let Some(selected) = selected {
                    <label>{"Study column"}<select disabled={self.importing()} onchange={link.batch_callback(|event: Event| {
                        event.target_unchecked_into::<HtmlSelectElement>().value().parse().ok().map(Message::SelectTypeColumn)
                    })}>
                        {for columns.map(|(column, header)| html! {
                            <option value={column.to_string()} selected={selected == column}>{format!("{header} (column {})", column + 1)}</option>
                        })}
                    </select></label>
                    <label><input type="checkbox" disabled={self.importing()} checked={self.text_columns[selected]} onchange={link.callback(move |event: Event| {
                        Message::DeclareText(selected, event.target_unchecked_into::<HtmlInputElement>().checked())
                    })}/>{"Treat as text identifier"}</label>
                } else {
                    <p>{"No study columns to declare."}</p>
                }
            </details>
        }
    }
}
