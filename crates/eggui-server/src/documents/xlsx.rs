//! XLSX creation from a structured spec.
//!
//! `rust_xlsxwriter` writes values, number formats, formulas, merged ranges and
//! an autofilter. A formula is written as an `<f>` element with no cached
//! `<v>`, so the sheet is not pre-computed: Excel (or any reader) evaluates it.
//! The output is re-opened with `calamine` before delivery.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::AtomicBool;

use calamine::{Reader, Xlsx};
use rust_xlsxwriter::{Format, Workbook, Worksheet};

use super::safety::{self, ContainerKind};
use super::spec::{CellValue, SheetSpec, XlsxSpec};
use super::{DocumentError, MAX_DOCUMENT_BYTES, cancelled, spec};

/// Create one XLSX workbook. The spec is already bounded by `spec::parse_write`.
pub fn write(
    spec: &XlsxSpec,
    cancel: &AtomicBool,
) -> Result<(Vec<u8>, Vec<String>), DocumentError> {
    if cancelled(cancel) {
        return Err(DocumentError::new(
            "document_cancelled",
            "The run was cancelled before the workbook was written.",
        ));
    }
    let mut workbook = Workbook::new();
    let header_format = Format::new().set_bold();
    let general_format = Format::new();
    let mut warnings = Vec::new();
    for sheet in &spec.sheets {
        if cancelled(cancel) {
            return Err(DocumentError::new(
                "document_cancelled",
                "The run was cancelled while the workbook was written.",
            ));
        }
        write_sheet(
            &mut workbook,
            sheet,
            &header_format,
            &general_format,
            &mut warnings,
        )?;
    }
    let bytes = workbook
        .save_to_buffer()
        .map_err(|_| DocumentError::output("The spreadsheet writer could not produce the file."))?;
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(DocumentError::too_large());
    }
    safety::inspect_output(&bytes, ContainerKind::Xlsx)?;
    // Re-open with an independent reader. This catches a package that the
    // writer accepted but a consumer cannot load.
    let check = Xlsx::new(Cursor::new(&bytes))
        .map_err(|_| DocumentError::output("The generated XLSX could not be re-opened."))?;
    let names = check.sheet_names();
    for sheet in &spec.sheets {
        if !names.iter().any(|name| name == &sheet.name) {
            return Err(DocumentError::output("The generated XLSX lost a sheet."));
        }
    }
    Ok((bytes, warnings))
}

fn write_sheet(
    workbook: &mut Workbook,
    sheet: &SheetSpec,
    header_format: &Format,
    general_format: &Format,
    warnings: &mut Vec<String>,
) -> Result<(), DocumentError> {
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name(sheet.name.as_str())
        .map_err(|_| DocumentError::spec("The sheet name is not valid for XLSX."))?;
    let formats = column_formats(sheet)?;
    for (index, column) in sheet.columns.iter().enumerate() {
        if let Some(width) = column.width {
            worksheet
                .set_column_width(index as u16, width)
                .map_err(|_| DocumentError::spec("A column width is outside the XLSX range."))?;
        }
        worksheet
            .write_string_with_format(0, index as u16, column.header.as_str(), header_format)
            .map_err(|_| DocumentError::output("The spreadsheet header could not be written."))?;
    }
    // Merged ranges are laid down first; a later typed value in the top-left
    // cell overwrites the placeholder string without disturbing the merge.
    for range in &sheet.merged {
        let Some((start, end)) = spec::parse_range(range) else {
            return Err(DocumentError::spec("A merged range is not A1:B2."));
        };
        worksheet
            .merge_range(
                start.1 - 1,
                start.0 as u16 - 1,
                end.1 - 1,
                end.0 as u16 - 1,
                "",
                general_format,
            )
            .map_err(|_| DocumentError::spec("A merged range is outside the XLSX limits."))?;
    }
    for (row_index, row) in sheet.rows.iter().enumerate() {
        for (column_index, value) in row.iter().enumerate() {
            let format = sheet
                .columns
                .get(column_index)
                .and_then(|column| column.format.as_ref())
                .and_then(|key| formats.get(key))
                .unwrap_or(general_format);
            write_value(
                worksheet,
                row_index as u32 + 1,
                column_index as u16,
                value,
                format,
            )?;
        }
    }
    for (cell, formula) in &sheet.formulas {
        let Some((column, row)) = spec::parse_cell_reference(cell) else {
            return Err(DocumentError::spec("A formula key is not an A1 cell."));
        };
        let format = sheet
            .columns
            .get(column as usize - 1)
            .and_then(|column| column.format.as_ref())
            .and_then(|key| formats.get(key))
            .unwrap_or(general_format);
        worksheet
            .write_formula_with_format(row - 1, column as u16 - 1, formula.as_str(), format)
            .map_err(|_| DocumentError::spec("A formula is outside the XLSX limits."))?;
    }
    if sheet.autofilter {
        let last_row = sheet.rows.len() as u32;
        let last_column = (sheet.columns.len().max(1) - 1) as u16;
        worksheet
            .autofilter(0, 0, last_row, last_column)
            .map_err(|_| DocumentError::spec("The autofilter range is not valid."))?;
    }
    if sheet.rows.is_empty() && !sheet.columns.is_empty() {
        warnings.push("The sheet has headers but no data rows.".into());
    }
    Ok(())
}

fn write_value(
    worksheet: &mut Worksheet,
    row: u32,
    column: u16,
    value: &CellValue,
    format: &Format,
) -> Result<(), DocumentError> {
    match value {
        CellValue::Text(text) => worksheet
            .write_string_with_format(row, column, text.as_str(), format)
            .map(|_| ()),
        CellValue::Number(number) => worksheet
            .write_number_with_format(row, column, *number, format)
            .map(|_| ()),
        CellValue::Bool(value) => worksheet
            .write_boolean_with_format(row, column, *value, format)
            .map(|_| ()),
        CellValue::Formula(formula) => worksheet
            .write_formula_with_format(row, column, formula.as_str(), format)
            .map(|_| ()),
    }
    .map_err(|_| DocumentError::output("A cell could not be written to the XLSX."))
}

/// One `Format` per declared column format, constructed once.
fn column_formats(sheet: &SheetSpec) -> Result<HashMap<String, Format>, DocumentError> {
    let mut formats = HashMap::new();
    for column in &sheet.columns {
        let Some(key) = column.format.as_ref() else {
            continue;
        };
        if formats.contains_key(key) {
            continue;
        }
        let excel = spec::column_format(key)?;
        formats.insert(key.clone(), Format::new().set_num_format(excel));
    }
    Ok(formats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::spec::{WriteRequest, parse_write};
    use std::io::Read;

    fn request() -> WriteRequest {
        let spec = serde_json::json!({
            "format": "xlsx",
            "title": "Budget",
            "spec": { "sheets": [{
                "name": "Budget",
                "columns": [
                    { "header": "Item", "width": 24 },
                    { "header": "Amount", "format": "currency" },
                    { "header": "Share", "format": "percent" }
                ],
                "rows": [
                    ["Rent", 1200.5, 0.4],
                    ["Food", 300, 0.1],
                    [true, null, "note"]
                ],
                "formulas": { "B5": "=SUM(B2:B3)" },
                "merged": ["A6:C6"],
                "autofilter": true
            }] }
        });
        parse_write(spec.as_object().unwrap()).unwrap()
    }

    #[test]
    fn a_spec_writes_values_formulas_formats_merges_and_an_autofilter() {
        let request = request();
        let (bytes, _) =
            write(request.xlsx_spec.as_ref().unwrap(), &AtomicBool::new(false)).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(bytes.len() < MAX_DOCUMENT_BYTES);
        safety::inspect_output(&bytes, ContainerKind::Xlsx).unwrap();
        let sheet = sheet_xml(&bytes, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<f>SUM(B2:B3)</f>"));
        assert!(
            !sheet.contains("<v>1500.5</v>"),
            "a formula is not pre-computed"
        );
        assert!(sheet.contains("<mergeCells"));
        assert!(sheet.contains("autoFilter"));
        let mut workbook = Xlsx::new(Cursor::new(&bytes)).unwrap();
        let range = workbook.worksheet_range("Budget").unwrap();
        assert_eq!(
            range.get_value((0, 0)),
            Some(&calamine::Data::String("Item".into()))
        );
        assert_eq!(
            range.get_value((1, 1)),
            Some(&calamine::Data::Float(1200.5))
        );
    }

    #[test]
    fn several_sheets_keep_their_names() {
        let spec = serde_json::json!({
            "format": "xlsx",
            "title": "Two sheets",
            "spec": { "sheets": [
                { "name": "One", "columns": [{ "header": "A" }], "rows": [["x"]] },
                { "name": "Two", "columns": [{ "header": "B" }], "rows": [["y"]] }
            ] }
        });
        let request = parse_write(spec.as_object().unwrap()).unwrap();
        let (bytes, _) =
            write(request.xlsx_spec.as_ref().unwrap(), &AtomicBool::new(false)).unwrap();
        let workbook = Xlsx::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(
            workbook.sheet_names(),
            vec!["One".to_owned(), "Two".to_owned()]
        );
    }

    fn sheet_xml(bytes: &[u8], name: &str) -> String {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }
}
