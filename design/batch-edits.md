# Batch edits in the workbench

A Wikidata choice resolves an ambiguous trimmed scientific name for every occurrence in the sheet. It affects the verified export and leaves the editable names untouched. A supplied QID that disagrees with the match stays a cell-level finding. An ordinary batch replacement matches the entire value in one selected column, including case and whitespace.

Structural checks run synchronously. Findings block remote validation until corrected. A structurally valid sheet can finish immediately if every required name is cached. `NA` and `ND` require no lookup. Otherwise validation waits for 350 milliseconds of quiet, then queries the uncached trimmed names exactly as written. Names go to Wikidata in batches of 50, one batch at a time, so a typical sheet needs one request. Each attempt has a 15 second deadline. A throttled, failed or timed-out batch is retried after 5, 15 and 40 seconds, which spans Wikidata's one-minute quota window. After the third retry its names are reported as unverified. Every request identifies the workbench with an `Api-User-Agent` header.

Validation and import have independent operation numbers. The two tables compose when a file is being read or a worksheet is being selected. A file read never interrupts checks on the visible research sheet. Import status appears alongside the import controls.

| Event or job | Idle, findings or downloadable | Waiting for quiet | Resolving Wikidata |
| --- | --- | --- | --- |
| Create workbench | Check the header-only sheet and show the missing acquisition | — | — |
| Edit a cell or header, add or remove rows or columns, move filename, add filenames, apply or undo a batch replacement | Invalidate the export and check the edited sheet | Cancel the timer and check the edit | Abort the batch and check the edit |
| Declare a study column text or reset it to automatic | Invalidate the export and check the sheet with the current declarations | Cancel the timer and recheck | Abort the batch and recheck |
| Apply or undo a Wikidata choice | Accept a candidate from the current review or undo the last choice, keep other choices and check the sheet | Ignore new choices. A current undo cancels the timer and checks the sheet | Ignore new choices. A current undo aborts the batch and checks the sheet |
| Replace with pasted text, either example, a new sheet, an imported file or a worksheet | Check the replacement immediately | Cancel the timer and check the replacement | Abort the batch and check the replacement |
| Retry lookup | Retry failed and empty lookups for the current sheet | Ignore | Ignore |
| Wikidata throttles, fails or times out a batch | Ignore | Ignore | For the current operation, show the wait and retry count, then retry the batch. After the third retry, record its names as unverified |
| Inspect a finding, scroll, zoom, size columns, select a column in the type picker, set or clear header filters, leave an edited cell, type a batch draft or use the independent search helper | Leave validation, undo and download alone | Same | Same |
| Download | Permit only the verified snapshot of the current sheet | Unavailable | Unavailable |
| Timer fires | Ignore | Start the uncached batch for this operation | Ignore |
| Wikidata batch finishes | Ignore | Ignore | Accept only the current operation number. Produce findings, review groups or the verified export |
| Component closes | Release resources | Abort the timer | Abort the batch |

Each unmatched name in the findings searches for similar Wikidata taxon names as soon as its finding appears. Searches across the sheet run one at a time and use the same retry schedule. Removing the finding or changing the name abandons its search, including a queued one. Suggestions never change the sheet until a researcher chooses one.

| Event or job | No import | Reading file | Choosing worksheet |
| --- | --- | --- | --- |
| Open file | Require permission to replace a dirty sheet. Start a numbered local read with a 30 second deadline | Ignore | Ignore |
| File read finishes or times out | Ignore | Accept only its own result. Replace with a parsed sheet, offer the worksheets, or report the error and release the import lock | Ignore |
| Pick worksheet | Ignore | Ignore | Parse the selected worksheet and replace the sheet. On failure report the error and allow another choice |
| Cancel import | Ignore | Abort the read and keep the current sheet | Forget the workbook and keep the current sheet |
| Change sheet, select or declare a column type, apply or undo a choice, undo a replacement, replace, retry, download, zoom, size columns, filter, focus or edit a batch draft | Use the validation table | Disabled | Disabled |
| Scroll or leave an editor | Update the visible rows | Same | Same |
| Validation timer or Wikidata completion | Use the validation table | Same, without changing the import status | Same, without changing the import status |
| Component closes | No import work | Abort the read | Release the workbook |

A sheet edit clears choices, review groups, findings and the downloadable snapshot before checking the new data. Completed lookups remain cached within a sheet. A retry evicts empty or failed results. An import failure, a declined replacement and a cancelled import preserve the current sheet, validation and dirty flag. Successful downloads mark the sheet saved. A new sheet or example starts clean.

A batch replacement or Wikidata choice records one step of undo. Undoing a Wikidata choice restores its review group. Another sheet edit discards the undo record. Filtering, zooming, scrolling, validating and downloading leave undo available.

The editable sheet and the generated QID column are separate. Any data edit invalidates the generated column and its download. A supplied QID remains editable and must verify again. Replacing the sheet clears its lookup cache and all homonym decisions. Explicit Wikidata choices apply to the current sheet until a data edit.

Text declarations belong to physical study columns on the open sheet. Moving or removing a column moves or removes its declaration. A declaration leaves Wikidata choices and batch undo intact. Replacing the sheet clears all declarations, including when reimporting a downloaded TSV. For a browser check, use `1`, `2`, `5`, `n` and `5n` in an otherwise valid study column. Automatic mode blocks download. Declaring the column text permits download with those values unchanged. Returning to automatic mode or reimporting the file blocks download again.

The first header `sample_label` selects sample validation and the sample grid editors. All other first headers use acquisition validation. The table below gives the sample-specific inputs to the validation table. While a file is being read or a worksheet is waiting for selection, these controls are disabled as described in the import table.

| Event or job | Idle, findings or downloadable | Waiting for quiet | Resolving Wikidata |
| --- | --- | --- | --- |
| Choose a label from a controlled dropdown | Check the edit | Cancel the timer and check the edit | Abort the batch and check the edit |
| Enter or batch replace `amount` with `ND` | Set `amount_unit` and `amount_basis` to `ND` in the edited rows before checking | Cancel the timer and check all three values together | Abort the batch and check all three values together |
| Change `amount` from `ND` to a number | Check the edit and ask for unit and basis | Cancel the timer and check the edit | Abort the batch and check the edit |
| Load either example or create a new sheet | Use the selected example or the current kind's headers and check the replacement | Cancel the timer and check the replacement | Abort the batch and check the replacement |
| Import or paste a sheet with inconsistent amount fields | Report the cells to correct | Cancel the timer and check the replacement | Abort the batch and check the replacement |
| Acquisition filename controls or study text declarations | Unavailable | Unavailable | Unavailable |

A sample edit invalidates the same choices, undo and download as any other cell edit. A sample batch edit records the amount and its companion cells in one undo. A sample study column always uses automatic inference so the downloaded TSV can be checked without editor settings. An omitted or empty Wikidata QID is filled during verification. A supplied identifier is checked for form and pairing before lookup.

The visible row list contains source indices. Header filters combine by intersection and match case-insensitive substrings of displayed values, including verified identifiers. The active text editor stays mounted when typing stops its row matching a filter, until focus leaves the cell or the row scrolls outside the rendered window. Inspecting a hidden finding clears filters to reveal the target. Zoom changes cell dimensions and preserves the vertical reading position. Replacing the sheet or changing the column structure clears filters. A generated identifier filter expires when its column disappears. Downloads and batch edits always use the entire sheet.

| Grid event or job | Source order | Sorted | Editing a projected row |
| --- | --- | --- | --- |
| Activate a sort header | Ascend and scroll to the top | Ascending cycles to descending, descending to source order. A different header starts ascending. Scroll to the top | Release the editor and apply the same cycle |
| Edit a cell, change its declaration, batch replace or undo, choose a match, retry or finish validation | Apply current filters | Filter then sort by current displayed values. Forget a generated key when its column disappears | Keep the edited source row at its displayed ordinal while possible |
| Leave the edited cell or scroll beyond its rendered window | Keep source order | Keep sort | Release the row and project again |
| Change filters | Filter and scroll to the top | Filter, sort and scroll to the top | Release the row first |
| Reveal a finding or added row | Locate by source identity, clearing filters if necessary | Locate again in sorted order after clearing filters | Release the editor before locating the target |
| Replace sheet | Clear filters and return to the top | Clear sort as well | Release the editor |
| Add or remove rows, add, move or remove a column | Keep source order | Follow the sorted physical column. Clear its sort on removal | Release the editor on structural changes |
| Scroll, zoom, resize, edit drafts, inspect panels or download | Keep order | Keep order | Keep the pin while the row remains rendered |
| Import read or worksheet selection | Disable sort until replacement, cancellation or failure | Same | Permit scroll and blur |
| Close workbench | Release grid state | Same | Same |

Data quality suggestions are recomputed when sheet values or structure change. Validation jobs, import failures, Wikidata decisions and view controls leave that assessment alone.

Columns open at compact estimated widths. An explicit fit measures the header and displayed values of every row in the current browser font, including filtered rows, off-screen rows and verified identifiers. The fit can exceed the manual sizing limit and affects only the view. Widths are stored in pixels at 100% zoom. Zoom scales the rendered widths of all columns. Removing or moving a column removes or moves its override. Replacing the sheet clears all overrides.

| Event | No drag | Captured pointer drag |
| --- | --- | --- |
| Primary pointer presses the right header edge | Capture the pointer and remember the column, width, zoom and starting coordinate | Ignore additional presses |
| Captured pointer moves | Ignore | Preview only that column at the bounded width calculated from horizontal displacement |
| Captured pointer releases | Ignore | Commit the final width if it changed and release capture |
| Pointer cancellation or lost capture | Ignore | Restore the starting width and end the drag |
| Other pointer moves, releases or cancels | Ignore | Ignore |
| Left or Right arrow on a separator | Decrease or increase the base width by 16 pixels within the sizing bounds | Cancel the preview and apply the key |
| Double-click or Enter on a separator, or Fit columns | Measure and apply the selected column width or all column widths | Cancel the preview and apply the fit |
| Data edit, validation restart, zoom change or accepted file open | Apply the operation | Cancel the preview before applying the operation |
| Scroll, filter, focus, type a batch draft, complete validation or download | Keep the widths | Keep the preview |
| Component closes | Release resources | Release pointer capture |

For a browser check, drag a header edge past its neighbor and release. The neighbor keeps its width. On a focused separator, Right followed by Left returns to the starting width away from the bounds. Enter restores the current fitted width even after the cell contents change. A cancelled drag leaves the previous width in place. At 150% zoom, a 24-pixel drag changes the base width by 16 pixels. The generated identifier supports the same gestures and has no cell editor or remove action.

## Sample sheet submission

A MAPP link opens the sample editor with the batch's last registered sheet, if any. The workbench holds the fragment token in memory and posts it only in request bodies. Section links scroll without changing the fragment. The verified download snapshot is the upload payload.

| Event or job | Standalone | Loading link | Open batch | Sending | Polling | Unavailable |
| --- | --- | --- | --- | --- | --- | --- |
| Open page | Initialize the acquisition checker without contacting MAPP | Initialize sample headers and start a bounded load | — | — | — | — |
| Initial load completes | Ignore | Open the batch and import its registered sheet, or show an invalid link or connection error | Ignore | Ignore | Ignore | Ignore |
| Edit, import or validate | Use the workbench tables | Editor hidden | Use the workbench tables | Editor inert | Editor inert | Editor hidden for link errors. After an uncertain send, allow local edits |
| Download verified sheet or labels | Verified sheet only | Unavailable | Verified sheet and any available labels | Available labels only | Available labels only | With a retained batch, allow local downloads |
| Send | Unavailable | Unavailable | Require no active import, permission from MAPP, sample headers and a verified snapshot | Ignore | Ignore | Unavailable |
| Send reply or deadline | Ignore | Ignore | Ignore | Acceptance starts polling for its job number. Refusal displays its reason and restores the editor. An uncertain send tells the client to reopen the link before sending again | Ignore | Ignore |
| Poll tick or reply | Ignore | Ignore | Ignore | Ignore | Load every two seconds without overlapping requests. Continue for another job, a pending job or a transient error. A matching terminal job refreshes the batch, and success also reloads the registered sheet. Invalid links stop polling and hide the editor | Ignore |
| Poll deadline | Ignore | Ignore | Ignore | Ignore | Keep the visible sheet and labels, restore editing and direct the client to reopen the link for the outcome | Ignore |
| Close workbench | Release editor resources | Cancel the load | Release editor resources | Cancel the request | Cancel the timer and request | Release editor resources |

Opening a batch whose latest job is pending shows its status with sending disabled. A terminal job loaded on open shows its result. A server sheet replacement invalidates the editor caches and resets its dirty flag. A refused or failed job leaves the draft untouched. Operation numbers reject stale UI responses. Polling also matches the server's job number and uses a three-minute monotonic deadline.
