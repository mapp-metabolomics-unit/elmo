use super::{Workbench, document, grid};
use crate::sample_sheet::Field;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, CssStyleDeclaration, HtmlCanvasElement};

fn font(style: &CssStyleDeclaration) -> Option<String> {
    Some(format!(
        "{} {} {}",
        style.get_property_value("font-weight").ok()?,
        style.get_property_value("font-size").ok()?,
        style.get_property_value("font-family").ok()?
    ))
}

fn pixels(style: &CssStyleDeclaration, property: &str) -> Option<f64> {
    style
        .get_property_value(property)
        .ok()?
        .strip_suffix("px")?
        .parse()
        .ok()
}

/// Rounds up so that the last glyph is visible even at fractional zoom.
fn whole_pixels(width: f64) -> Option<usize> {
    let rounded = width.ceil();
    if !(0.0..=f64::from(u32::MAX)).contains(&rounded) {
        return None;
    }
    // Quantize the checked, integral CSS pixel count to the browser's index type.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the range check above returns early unless `rounded` is integral and within `0..=u32::MAX`"
    )]
    let pixels = rounded as u32;
    usize::try_from(pixels).ok()
}

impl Workbench {
    pub(super) fn fit_contents(&mut self, selected: Option<usize>) {
        if self.measure_contents(selected).is_none() {
            self.notice =
                "The browser could not measure these columns. Drag a header edge to set its width."
                    .into();
        }
    }

    fn measure_contents(&mut self, selected: Option<usize>) -> Option<()> {
        let document = document();
        let window = web_sys::window()?;
        let table = document.get_element_by_id("acquisition-grid")?;
        let header = table.query_selector(".data-header").ok()??;
        let table_style = window.get_computed_style(&table).ok()??;
        let header_style = window.get_computed_style(&header).ok()??;
        let canvas: HtmlCanvasElement = document.create_element("canvas").ok()?.dyn_into().ok()?;
        let measure: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        let body_font = font(&table_style)?;
        let heading_font = font(&header_style)?;
        let em = pixels(&table_style, "font-size")?;
        let edge = pixels(&header_style, "padding-right")?;
        let scale = 100.0 / f64::from(u32::try_from(self.zoom).ok()?);
        let width = self.width();
        let supplied = self.sheet[0]
            .iter()
            .position(|name| name == "taxon_wikidata_qid");
        let identifier_column = supplied.unwrap_or(width);
        let display_width = width + usize::from(self.download.is_some() && supplied.is_none());
        let range = selected.map_or(0..display_width, |column| {
            column..(column + 1).min(display_width)
        });
        for column in range {
            let generated = column >= width;
            let name = if generated {
                "taxon_wikidata_qid"
            } else {
                self.sheet[0].get(column).map_or("", String::as_str)
            };
            measure.set_font(&heading_font);
            let heading = measure.measure_text(name).ok()?.width();
            // Header controls and input padding scale with text. The resize handle uses fixed pixels.
            let mut fitted =
                (heading + 2.0 * em + 5.0) * scale + (edge * scale).max(edge * 100.0 / 75.0);
            measure.set_font(&body_font);
            let verified = self
                .download
                .as_ref()
                .filter(|_| column == identifier_column);
            let mut widest = 0.0_f64;
            for (index, row) in self.sheet[1..].iter().enumerate() {
                if let Some(value) = verified
                    .and_then(|output| output.qids.get(index))
                    .or_else(|| row.get(column))
                {
                    widest = widest.max(measure.measure_text(value).ok()?.width());
                }
            }
            let dropdown = self.is_sample()
                && Field::from_header(name).is_some_and(|field| field.choices(false).is_some());
            let adornment = if dropdown || name == "sample_type" {
                24.0
            } else {
                0.0
            };
            fitted = fitted.max((widest + 1.3 * em + 5.0 + adornment) * scale);
            self.set_width(column, Some(grid::MIN_WIDTH.max(whole_pixels(fitted)?)));
        }
        Some(())
    }
}
