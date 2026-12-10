#![doc = include_str!("../README.md")]

#[cfg(any(target_arch = "wasm32", test))]
mod batch;
#[cfg(any(target_arch = "wasm32", test))]
mod column_pairs;
pub mod column_types;
#[cfg(any(target_arch = "wasm32", test))]
mod composite;
#[cfg(any(target_arch = "wasm32", test))]
mod discrepancy;
pub mod editor;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "web/grid.rs"]
mod grid;
pub mod import;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "web/quality/differences.rs"]
mod pair_differences;
pub mod sample_sheet;
pub mod sheet;
#[cfg(any(target_arch = "wasm32", test))]
mod sorting;
pub mod submission;
#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "web/suggestion_names.rs"]
mod suggestion_names;
pub mod vocabulary;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(any(target_arch = "wasm32", test))]
mod wikidata;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    yew::Renderer::<web::Workbench>::new().render();
}
