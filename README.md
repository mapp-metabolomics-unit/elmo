# elmo

[![Check](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/check.yml/badge.svg)](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/check.yml)
[![Pages](https://github.com/mapp-metabolomics-unit/elmo/actions/workflows/pages.yml/badge.svg)](https://mapp-metabolomics-unit.github.io/elmo/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

`elmo` checks the sample sheet that links each mass spectrometry file to its sample metadata, for the MAPP metabolomics unit. It runs in the browser as Rust compiled to WebAssembly. It is not published on `crates.io`.

## Use the workbench

Open **[mapp-metabolomics-unit.github.io/elmo](https://mapp-metabolomics-unit.github.io/elmo/)** in a current browser. Nothing needs installing.

Import an `XLSX`, `CSV` or `TSV` sheet, paste a table with its headers, or select acquisition files to add their names. **Load example** opens a synthetic batch. Cells are checked as you edit, and **Download TSV** becomes available when the sheet passes.

| Column | Rule |
| --- | --- |
| `filename` | First column, one unique `.mzML` or `.mzXML` file per row |
| `sample_type` | `blank`, `sample` or `QC` |
| `taxon_scientific_name` | A name recorded on Wikidata, with commas between mixed sources. `NA` when no organism applies, `ND` when it is undetermined |
| `taxon_wikidata_qid` | Filled by an exact match on Wikidata’s [taxon name (`P225`)](https://www.wikidata.org/wiki/Property:P225), for example [`Q10998`](https://www.wikidata.org/wiki/Q10998) for *Solanum tuberosum* |
| Study columns | A unique header, a value in every cell and one consistent type |

Sheets stay in the browser. Only scientific names are sent to Wikidata.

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
