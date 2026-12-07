use super::{Message, Workbench};
use crate::batch;
use web_sys::{FormData, HtmlFormElement, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

#[derive(Default)]
pub(super) struct Draft {
    pub column: usize,
    pub current: String,
    pub replacement: String,
}

impl Workbench {
    pub(super) fn batch_editor(&self, context: &Context<Self>) -> Html {
        let link = context.link();
        let busy = self.importing();
        let count = batch::count(&self.sheet, self.batch.column, &self.batch.current);
        let can_apply = count > 0
            && !self.batch.replacement.trim().is_empty()
            && self.batch.current != self.batch.replacement;
        html! {<>
          <details class="bulk-edit"><summary>{"Batch edit"}</summary>
            <p>{"Replace an exact cell value in one column across the whole sheet, including filtered-out rows. Case and spaces matter."}</p>
            <div class="batch-fields">
            <label>{"Column"}<select aria-label="Batch column" disabled={busy} onchange={link.batch_callback(|event:Event|event.target_unchecked_into::<HtmlSelectElement>().value().parse().ok().map(Message::BatchColumn))}>
              {for self.sheet[0].iter().enumerate().map(|(index,name)| html!{<option value={index.to_string()} selected={self.batch.column==index}>{if name.is_empty(){format!("Unnamed column {}",index+1)}else{name.to_owned()}}</option>})}
            </select></label>
            <label>{"Current value"}<input aria-label="Current value" disabled={busy} value={self.batch.current.clone()} placeholder="Empty cell" oninput={link.callback(|event:InputEvent|Message::BatchCurrent(event.target_unchecked_into::<HtmlInputElement>().value()))}/></label>
            <label>{"Replacement value"}<input aria-label="Replacement value" disabled={busy} value={self.batch.replacement.clone()} oninput={link.callback(|event:InputEvent|Message::BatchReplacement(event.target_unchecked_into::<HtmlInputElement>().value()))}/></label></div>
            <div class="batch-actions"><button disabled={busy || !can_apply} onclick={link.callback(|_|Message::ReplaceBatch)}>{format!("Replace in {count} {}",if count==1{"row"}else{"rows"})}</button></div>
          </details>
          if self.undo.is_some(){<button class="undo-batch" disabled={busy} onclick={link.callback(|_|Message::UndoBatch)}>{"Undo batch edit"}</button>}
        </>}
    }

    pub(super) fn taxon_review(&self, context: &Context<Self>) -> Html {
        let busy = self.importing();
        html! {<>{for self.wikidata_groups.iter().map(|group| {
            let term=group.term.clone();
            let options = self.wikidata_cache.get(&term).and_then(|result| result.as_ref().ok())
                .into_iter().flatten().map(|identifier| {
                    let href = format!("https://www.wikidata.org/wiki/{identifier}");
                    html!{<div class="taxon-option"><label><input required=true type="radio" name="taxon" value={identifier.clone()} aria-label={format!("{term} ({identifier})")}/><i>{&term}</i></label><a {href} title="Open Wikidata record" target="_blank" rel="noopener noreferrer">{identifier}</a></div>}
                }).collect::<Html>();
            let rows=group.rows.len();
            let label=format!("Apply to {rows} {}",if rows==1{"row"}else{"rows"});
            let onsubmit=context.link().batch_callback({let term=term.clone();move |event:SubmitEvent|{
                event.prevent_default();
                let form=event.target_unchecked_into::<HtmlFormElement>();
                let identifier=FormData::new_with_form(&form).ok()?.get("taxon").as_string()?;
                Some(Message::ChooseWikidata(term.clone(), identifier))
            }});
            let row=group.rows[0];let column=group.column;
            html! {<form class="taxon-group" key={term.clone()} {onsubmit}><fieldset disabled={busy}>
                <legend><span class="warning-label">{"Warning"}</span>{" · "}{&term}</legend>
                <p>{format!("Choose the Wikidata record for {rows} matching {}.",if rows==1{"row"}else{"rows"})}</p>
                <div class="taxon-options">{options}</div><div class="batch-actions"><button class="primary" type="submit">{label}</button><button type="button" onclick={context.link().callback(move |_|Message::Focus(row,column))}>{"Inspect first row"}</button></div>
            </fieldset></form>}
        })}</>}
    }
}
