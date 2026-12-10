# elmo

[![Check](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/check.yml/badge.svg)](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/check.yml)
[![Pages](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/pages.yml/badge.svg)](https://mapp-metabolomics-unit.github.io/elmo/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

`elmo` checks metadata for the MAPP metabolomics unit. Use a sample sheet for tubes submitted for analysis or an acquisition sheet for mass spectrometry files. The workbench runs in the browser as Rust compiled to WebAssembly. The native Rust library is available from this repository.

## Use the workbench

Open **[mapp-metabolomics-unit.github.io/elmo](https://mapp-metabolomics-unit.github.io/elmo/)** in a current browser. Nothing needs installing.

Import an `XLSX`, `CSV` or `TSV` sheet, paste a table with its headers, or select acquisition files to add their names. Load either synthetic example to explore the workbench. **Download TSV** becomes available when the sheet passes.

A sample sheet link from MAPP opens the same workbench with a **Send to MAPP** button for your batch. Send the sheet after validation to see the registration result and optionally download labels.

### Sample sheet

Use one row per tube. See the [synthetic leaf extract example](examples/sample-sheet.tsv).

| Column | Rule |
| --- | --- |
| `sample_label` | First column. Use a unique, non-empty label with no leading or trailing space |
| `taxon_scientific_name` | A Wikidata scientific name, comma-separated names for mixed sources, `NA` or `ND` |
| `taxon_wikidata_qid` | Filled by exact Wikidata name matches |
| `material` and `sample_form` | Choose what the sample is and how it arrives |
| `amount` | A positive decimal or `ND` |
| `amount_unit` | `mg`, `g`, `µL` or `mL`. Use `ND` when the amount is `ND` |
| `amount_basis` | `measured` or `estimated`. Use `ND` when the amount is `ND` |
| Study columns | A unique header, a value in every cell and one consistent type |

Native callers can run `elmo::sample_sheet::check` on the downloaded `TSV`. The [vocabularies](vocabulary) include annotations from the [EBI Ontology Lookup Service](https://www.ebi.ac.uk/ols4/).

### Acquisition sheet

| Column | Rule |
| --- | --- |
| `filename` | First column, one unique `.mzML` or `.mzXML` file per row |
| `sample_type` | `blank`, `sample` or `QC` |
| `taxon_scientific_name` | A name recorded on Wikidata, with commas between mixed sources. `NA` when no organism applies, `ND` when it is undetermined |
| `taxon_wikidata_qid` | Filled by an exact match on Wikidata’s [taxon name (`P225`)](https://www.wikidata.org/wiki/Property:P225), for example [`Q10998`](https://www.wikidata.org/wiki/Q10998) for *Solanum tuberosum* |
| Study columns | A unique header, a value in every cell and one consistent type |

In the standalone checker, sheets stay in the browser. Only scientific names are sent to Wikidata.

Sorting, filters, zoom and column widths change the view. The download keeps every row in its original order. Suggestions for similar taxon names, duplicated columns, composite columns and rare spellings wait for your decision before anything changes.

## Run locally

```sh
cargo install trunk --version 0.21.14 --locked
trunk serve
```

Open the address printed by `trunk`. `rustup` reads the toolchain and the WebAssembly target from `rust-toolchain.toml`. For static hosting, run `trunk build --release` and serve `dist/`.

## Behind the name

*Elmo* is an Italian name for the marine snail [*Tonna galea*](https://www.catalogueoflife.org/data/taxon/7CHZS) (Catalogue of Life `7CHZS`, [Wikidata `Q1548480`](https://www.wikidata.org/wiki/Q1548480)). The Latin *galea* means “helmet”, or *elmo* in Italian.

Sold in Italy as *tonna*, the species belongs to the family Tonnidae. Under the name *Buccinum galea*, it is the type species of the genus *Tonna*. [Italian Wikipedia](https://it.wikipedia.org/wiki/Tonna_galea) describes the common names and their history.

The [`colonizer`](https://crates.io/crates/colonizer) Rust crate, a client for the Catalogue of Life, inspired the connection between the project and its namesake.

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.
