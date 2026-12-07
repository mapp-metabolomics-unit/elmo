# Atomic values and spelling discrepancies in acquisition metadata

## Decide what a row describes

[Wickham’s Tidy Data](https://www.jstatsoft.org/v59/i10) assigns each variable a column, each observation a row and each kind of observational unit a table. The [ISA-Tab specification](https://isa-specs.readthedocs.io/en/latest/isatab.html) distinguishes material characteristics, experimental factor values and assay files. These distinctions matter when the same plant is sampled several times or the same extract is injected twice. An acquisition sheet can repeat plant metadata without turning each injection into an independent biological replicate.

In an acquisition sheet, a filename is one identifier even if it contains delimiters. Soil treatment, leaf treatment and sampling time answer independent questions. A combined label can be useful as a derived plotting group. Keep its components available and retain the original acquisition record.

## Discover structure and verify it

The example is a MAPP acquisition batch kept in a private study repository, so the counts below cannot be checked without access to that sheet. Among 394 acquisitions, 345 have a non-missing `ATTRIBUTE_treatment_total_timepoint`. In all 345 the recorded soil treatment, leaf treatment and timepoint reproduce the value exactly, in that order, joined by `_`. A value shaped like `soilA_leafB_T0` corresponds to `soilA`, `leafB` and `T0`. The recorded timepoint alone does not establish a duration or unit. The script below repeats the comparison on any sheet with these columns, using Python 3 and its standard library.

```sh
python3 - /path/to/metadata.tsv <<'PY'
import csv
import sys
from collections import Counter

with open(sys.argv[1], encoding="utf-8", newline="") as source:
    rows = list(csv.DictReader(source, delimiter="\t"))
parts = ("ATTRIBUTE_treatment_soil", "ATTRIBUTE_treatment_leaf", "ATTRIBUTE_timepoint")
target = "ATTRIBUTE_treatment_total_timepoint"
populated = [row for row in rows if row[target] not in {"", "NA", "ND"}]
print(len(rows), len(populated), sum(row[target] == "_".join(row[field] for field in parts) for row in populated))
print(Counter(row["ATTRIBUTE_infection_assigned"] for row in rows))
print(sum(row["mapp_sample_id"] == row["sample_id"] for row in rows))
print(sum(row["mapp_sample_id"] != row["sample_id"] and row["mapp_sample_id"].endswith(row["sample_id"]) for row in rows))
PY
```

When the component columns are absent, [`tidyr::separate_wider_delim()`](https://tidyr.tidyverse.org/reference/separate_wider_delim.html) can apply a specified delimiter and report unexpected piece counts. [Gulwani’s programming-by-example method](https://www.microsoft.com/en-us/research/publication/automating-string-processing-spreadsheets-using-input-output-examples/) learns candidate string transformations from examples. Either approach needs a curator to supply the meaning, confirm exceptional rows, and decide whether downstream consumers still require the combined label. Exact reconstruction on one batch supports a suggestion, not a rule for every project.

## Review possible duplicate columns

Compare corresponding cells for every pair of populated columns. Equal missing markers provide no evidence. Different missing markers and one-sided gaps count as differences. A suggestion needs at least three compared rows and two distinct matching values with at least 80% exact agreement, or a consistent extra prefix or suffix that accounts for every difference across varied base values. These are screening rules. Two experimental variables can coincide in one batch and diverge in the next.

In the same batch, `mapp_sample_id` and `sample_id` match exactly on 351 acquisitions. On the other 43, `mapp_sample_id` adds one constant prefix. Inspect those rows and the systems that use each identifier before deciding whether to keep both columns.

## Detect errors at the right confidence level

A declared vocabulary can give a definite answer even in a one-row sheet. [Frictionless Table Schema](https://specs.frictionlessdata.io/table-schema/#constraints) defines field constraints including enumerations and distinguishes physical missing-value markers from logical values. For MAPP, a field dictionary could specify the observational unit, allowed values, units and which missing-value markers apply to blanks, controls and samples. This is a recommendation for domain curation.

When a vocabulary is unknown, [OpenRefine](https://openrefine.org/docs/technical-reference/clustering-in-depth) uses key collisions and edit distances to group similar text and explicitly distinguishes these syntactic comparisons from reconciliation against an authority. Show the frequency of each spelling and the affected rows before applying a change. In the example, `ATTRIBUTE_infection_assigned` contains 327 `yes`, 18 `no` and 49 `NA`. Frequency alone cannot justify changing `no`. Conversely, a consistently misspelled column can look statistically ordinary.

[Akella et al. (EMNLP Industry Track, 2025)](https://aclanthology.org/2025.emnlp-industry.183/) combine statistical screening, language-model rule generation and executable validators. Their evaluation on benchmark tables provides no MAPP-specific accuracy estimate. For this browser-local tool, evaluate any additional method on curator-labelled, held-out batches. Measure precision and recall separately for composite suggestions and spelling discrepancies. Include legitimate rare labels, identifiers, controls and documented exceptions alongside known errors. Split by study or batch so repeated injections do not occur on both sides of the evaluation.
