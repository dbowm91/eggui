//! Argument and spec parsing for `write_document` and `edit_document`.
//!
//! Every bound in this module is enforced before a writer runs. A spec is a
//! closed shape: unknown keys are refused rather than silently ignored, so a
//! model cannot smuggle an option the writer does not understand.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{DocumentError, DocumentFormat, MAX_EDIT_OPERATIONS, MAX_MARKDOWN_CHARS};

pub const MAX_TITLE_CHARS: usize = 120;
pub const MAX_SHEETS: usize = 8;
pub const MAX_SHEET_ROWS: usize = 1_000;
pub const MAX_SHEET_COLUMNS: usize = 64;
pub const MAX_FORMULAS: usize = 500;
pub const MAX_MERGED_RANGES: usize = 100;
pub const MAX_SLIDES: usize = 200;
pub const MAX_TOKENS_PER_SLIDE: usize = 100;
pub const MAX_TOKEN_CHARS: usize = 120;
pub const MAX_CELL_TEXT_CHARS: usize = 4_000;
pub const MAX_PPTX_SLIDE_INDEX: u64 = 10_000;

/// A validated `write_document` request.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteRequest {
    pub format: DocumentFormat,
    pub title: String,
    pub markdown: Option<String>,
    pub reference_attachment_id: Option<String>,
    pub xlsx_spec: Option<XlsxSpec>,
    pub slide_spec: Option<SlideSpec>,
}

/// One XLSX workbook spec. At most eight worksheets.
#[derive(Debug, Clone, PartialEq)]
pub struct XlsxSpec {
    pub sheets: Vec<SheetSpec>,
}

/// One XLSX worksheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSpec {
    pub name: String,
    pub columns: Vec<ColumnSpec>,
    pub rows: Vec<Vec<CellValue>>,
    pub formulas: BTreeMap<String, String>,
    pub merged: Vec<String>,
    pub autofilter: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    pub header: String,
    pub width: Option<f64>,
    pub format: Option<String>,
}

/// A value the XLSX writer can place in a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Text(String),
    Number(f64),
    Bool(bool),
    Formula(String),
}

/// One PPTX reference-fill spec.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideSpec {
    pub slides: Vec<SlideReplacement>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlideReplacement {
    /// 1-based slide position in presentation order.
    pub index: u64,
    pub replace: BTreeMap<String, String>,
}

/// A validated `edit_document` request.
#[derive(Debug, Clone, PartialEq)]
pub struct EditRequest {
    pub attachment_id: String,
    pub operations: Vec<EditOperation>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditOperation {
    ReplaceText {
        old: String,
        new: String,
        replace_all: bool,
    },
    InsertParagraphAfter {
        anchor: String,
        text: String,
    },
    SetTableCell {
        /// 1-based table position in document order.
        table: usize,
        /// Zero-based row index.
        row: usize,
        /// Zero-based column index.
        column: usize,
        text: String,
    },
    SetCell {
        sheet: String,
        cell: String,
        value: CellValue,
    },
    SetRange {
        sheet: String,
        start: String,
        rows: Vec<Vec<CellValue>>,
    },
}

fn as_object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn only_keys(object: &Map<String, Value>, allowed: &[&str]) -> Option<()> {
    object
        .keys()
        .all(|key| allowed.contains(&key.as_str()))
        .then_some(())
}

fn required_string(object: &Map<String, Value>, key: &str) -> Result<String, DocumentError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| DocumentError::invalid(format!("{key} must be a non-empty string.")))
}

fn bounded_text(value: &str, limit: usize, field: &str) -> Result<String, DocumentError> {
    let characters = value.chars().count();
    if characters > limit {
        return Err(DocumentError::spec(format!(
            "{field} is {characters} characters; the limit is {limit}."
        )));
    }
    Ok(value.to_owned())
}

/// Parse `write_document` arguments. Unknown keys and format/spec mismatches
/// are refused so a stray option never changes the meaning of a document.
pub fn parse_write(arguments: &Map<String, Value>) -> Result<WriteRequest, DocumentError> {
    only_keys(
        arguments,
        &[
            "format",
            "title",
            "markdown",
            "spec",
            "reference_attachment_id",
        ],
    )
    .ok_or_else(|| DocumentError::invalid("write_document received an unknown argument."))?;
    let raw_format = required_string(arguments, "format")?;
    let format = DocumentFormat::parse(&raw_format).ok_or_else(|| {
        DocumentError::new(
            "document_format_unsupported",
            "format must be one of docx, xlsx, pptx or md.",
        )
    })?;
    let title = bounded_text(
        required_string(arguments, "title")?.trim(),
        MAX_TITLE_CHARS,
        "title",
    )?;
    let markdown = match arguments.get("markdown") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            if text.chars().count() > MAX_MARKDOWN_CHARS {
                return Err(DocumentError::new(
                    "document_markdown_too_large",
                    format!("markdown is longer than the {MAX_MARKDOWN_CHARS}-character limit."),
                ));
            }
            Some(text.clone())
        }
        Some(_) => return Err(DocumentError::invalid("markdown must be a string.")),
    };
    let reference_attachment_id = match arguments.get("reference_attachment_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) => Some(bounded_text(id.trim(), 80, "reference_attachment_id")?),
        Some(_) => {
            return Err(DocumentError::invalid(
                "reference_attachment_id must be a string.",
            ));
        }
    }
    .filter(|id| !id.is_empty());

    let spec = arguments.get("spec").filter(|value| !value.is_null());
    let (xlsx_spec, slide_spec) = match format {
        DocumentFormat::Xlsx => {
            if markdown.is_some() {
                return Err(DocumentError::invalid("xlsx takes a spec, not markdown."));
            }
            let spec = spec.ok_or_else(|| DocumentError::spec("xlsx requires a spec."))?;
            (Some(parse_xlsx_spec(spec)?), None)
        }
        DocumentFormat::Pptx => {
            if markdown.is_some() {
                return Err(DocumentError::invalid("pptx takes a spec, not markdown."));
            }
            let spec = spec.ok_or_else(|| DocumentError::spec("pptx requires a spec."))?;
            (None, Some(parse_slide_spec(spec)?))
        }
        DocumentFormat::Docx => {
            if spec.is_some() {
                return Err(DocumentError::invalid("docx takes markdown, not a spec."));
            }
            (None, None)
        }
        DocumentFormat::Md => {
            if spec.is_some() {
                return Err(DocumentError::invalid("md takes markdown, not a spec."));
            }
            if markdown.is_none() {
                return Err(DocumentError::invalid("md requires markdown."));
            }
            (None, None)
        }
    };
    if format == DocumentFormat::Pptx && reference_attachment_id.is_none() {
        return Err(DocumentError::new(
            "document_reference_required",
            "pptx fills an existing deck, so reference_attachment_id is required.",
        ));
    }
    Ok(WriteRequest {
        format,
        title,
        markdown,
        reference_attachment_id,
        xlsx_spec,
        slide_spec,
    })
}

fn parse_xlsx_spec(value: &Value) -> Result<XlsxSpec, DocumentError> {
    let object = as_object(value).ok_or_else(|| DocumentError::spec("spec must be an object."))?;
    only_keys(object, &["sheets"])
        .ok_or_else(|| DocumentError::spec("spec has an unknown key."))?;
    let sheets = object
        .get("sheets")
        .and_then(Value::as_array)
        .ok_or_else(|| DocumentError::spec("spec.sheets must be an array."))?;
    if sheets.is_empty() || sheets.len() > MAX_SHEETS {
        return Err(DocumentError::spec(format!(
            "spec.sheets must contain 1–{MAX_SHEETS} sheets."
        )));
    }
    let mut parsed = Vec::with_capacity(sheets.len());
    let mut seen = std::collections::BTreeSet::new();
    for sheet in sheets {
        let mut sheet = parse_one_sheet(sheet)?;
        sheet.name = sheet_name(&sheet.name)?;
        if !seen.insert(sheet.name.to_ascii_lowercase()) {
            return Err(DocumentError::spec("a sheet name is repeated."));
        }
        parsed.push(sheet);
    }
    Ok(XlsxSpec { sheets: parsed })
}

fn sheet_name(name: &str) -> Result<String, DocumentError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 31 {
        return Err(DocumentError::spec("sheet name must be 1–31 characters."));
    }
    if trimmed
        .chars()
        .any(|character| matches!(character, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
    {
        return Err(DocumentError::spec(
            "sheet name cannot contain [ ] : * ? / \\.",
        ));
    }
    Ok(trimmed.to_owned())
}

fn parse_one_sheet(value: &Value) -> Result<SheetSpec, DocumentError> {
    let object =
        as_object(value).ok_or_else(|| DocumentError::spec("each sheet must be an object."))?;
    only_keys(
        object,
        &[
            "name",
            "columns",
            "rows",
            "formulas",
            "merged",
            "autofilter",
        ],
    )
    .ok_or_else(|| DocumentError::spec("a sheet has an unknown key."))?;
    let name = required_string(object, "name")?;
    let columns = match object.get("columns") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > MAX_SHEET_COLUMNS {
                return Err(DocumentError::spec(format!(
                    "a sheet has at most {MAX_SHEET_COLUMNS} columns."
                )));
            }
            items
                .iter()
                .map(parse_column)
                .collect::<Result<Vec<_>, _>>()?
        }
        Some(_) => return Err(DocumentError::spec("columns must be an array.")),
    };
    let rows = match object.get("rows") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > MAX_SHEET_ROWS {
                return Err(DocumentError::spec(format!(
                    "a sheet has at most {MAX_SHEET_ROWS} rows."
                )));
            }
            let width = columns.len().max(1);
            let mut rows = Vec::with_capacity(items.len());
            for row in items {
                let values = row
                    .as_array()
                    .ok_or_else(|| DocumentError::spec("each row must be an array."))?;
                if values.len() > MAX_SHEET_COLUMNS {
                    return Err(DocumentError::spec(format!(
                        "a row has at most {MAX_SHEET_COLUMNS} values."
                    )));
                }
                if values.len() > width && !columns.is_empty() {
                    return Err(DocumentError::spec(
                        "a row has more values than the sheet has columns.",
                    ));
                }
                rows.push(
                    values
                        .iter()
                        .map(parse_cell_value)
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            rows
        }
        Some(_) => return Err(DocumentError::spec("rows must be an array.")),
    };
    let formulas = match object.get("formulas") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(Value::Object(entries)) => {
            if entries.len() > MAX_FORMULAS {
                return Err(DocumentError::spec(format!(
                    "a sheet has at most {MAX_FORMULAS} formulas."
                )));
            }
            let mut formulas = BTreeMap::new();
            for (cell, formula) in entries {
                let (column, row) = parse_cell_reference(cell)
                    .ok_or_else(|| DocumentError::spec("a formula key is not an A1 cell."))?;
                if column as usize > MAX_SHEET_COLUMNS || row as usize > MAX_SHEET_ROWS {
                    return Err(DocumentError::spec(
                        "a formula cell is outside the 1,000 × 64 sheet bounds.",
                    ));
                }
                let formula = formula
                    .as_str()
                    .map(str::trim)
                    .filter(|text| text.starts_with('=') && text.len() > 1)
                    .ok_or_else(|| {
                        DocumentError::spec("a formula must be a string starting with '='.")
                    })?;
                formulas.insert(
                    cell.trim().replace('$', "").to_ascii_uppercase(),
                    formula.to_owned(),
                );
            }
            formulas
        }
        Some(_) => return Err(DocumentError::spec("formulas must be an object.")),
    };
    let merged = match object.get("merged") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > MAX_MERGED_RANGES {
                return Err(DocumentError::spec(format!(
                    "a sheet has at most {MAX_MERGED_RANGES} merged ranges."
                )));
            }
            let mut merged = Vec::new();
            for item in items {
                let text = item
                    .as_str()
                    .map(str::trim)
                    .ok_or_else(|| DocumentError::spec("a merged range must be a string."))?;
                let (start, end) = parse_range(text)
                    .ok_or_else(|| DocumentError::spec("a merged range is not A1:B2."))?;
                if start.0 > end.0 || start.1 > end.1 {
                    return Err(DocumentError::spec(
                        "a merged range must run from top-left to bottom-right.",
                    ));
                }
                if end.0 as usize > MAX_SHEET_COLUMNS || end.1 as usize > MAX_SHEET_ROWS {
                    return Err(DocumentError::spec(
                        "a merged range is outside the 1,000 × 64 sheet bounds.",
                    ));
                }
                merged.push(text.to_ascii_uppercase());
            }
            merged
        }
        Some(_) => return Err(DocumentError::spec("merged must be an array.")),
    };
    let autofilter = match object.get("autofilter") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(DocumentError::spec("autofilter must be a boolean.")),
    };
    Ok(SheetSpec {
        name,
        columns,
        rows,
        formulas,
        merged,
        autofilter,
    })
}

fn parse_column(value: &Value) -> Result<ColumnSpec, DocumentError> {
    let object =
        as_object(value).ok_or_else(|| DocumentError::spec("each column must be an object."))?;
    only_keys(object, &["header", "width", "format"])
        .ok_or_else(|| DocumentError::spec("a column has an unknown key."))?;
    let header = bounded_text(
        &required_string(object, "header")?,
        MAX_CELL_TEXT_CHARS,
        "a column header",
    )?;
    let width = match object.get("width") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => {
            let width = number.as_f64().unwrap_or(0.0);
            if !(1.0..=255.0).contains(&width) {
                return Err(DocumentError::spec("column width must be 1–255."));
            }
            Some(width)
        }
        Some(_) => return Err(DocumentError::spec("column width must be a number.")),
    };
    let format = match object.get("format") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => {
            column_format(name)?;
            Some(name.trim().to_ascii_lowercase())
        }
        Some(_) => return Err(DocumentError::spec("column format must be a string.")),
    };
    Ok(ColumnSpec {
        header,
        width,
        format,
    })
}

/// The closed number-format vocabulary. A name maps to one Excel number
/// format string; the header stays bold regardless.
pub fn column_format(name: &str) -> Result<String, DocumentError> {
    let format = match name.trim().to_ascii_lowercase().as_str() {
        "general" => "General",
        "text" => "@",
        "integer" | "int" => "0",
        "decimal" => "0.00",
        "currency" | "money" => "$#,##0.00",
        "percent" | "percentage" => "0.00%",
        "date" => "yyyy-mm-dd",
        "datetime" => "yyyy-mm-dd hh:mm",
        "number" | "comma" => "#,##0.00",
        _ => {
            return Err(DocumentError::spec(
                "format must be general, text, integer, decimal, currency, percent, date, datetime or number.",
            ));
        }
    };
    Ok(format.to_owned())
}

fn parse_slide_spec(value: &Value) -> Result<SlideSpec, DocumentError> {
    let object = as_object(value).ok_or_else(|| DocumentError::spec("spec must be an object."))?;
    only_keys(object, &["slides"])
        .ok_or_else(|| DocumentError::spec("spec has an unknown key."))?;
    let slides = object
        .get("slides")
        .and_then(Value::as_array)
        .ok_or_else(|| DocumentError::spec("spec.slides must be an array."))?;
    if slides.is_empty() || slides.len() > MAX_SLIDES {
        return Err(DocumentError::spec(format!(
            "spec.slides must contain 1–{MAX_SLIDES} slides."
        )));
    }
    let mut out = Vec::with_capacity(slides.len());
    let mut seen = std::collections::BTreeSet::new();
    for slide in slides {
        let object =
            as_object(slide).ok_or_else(|| DocumentError::spec("each slide must be an object."))?;
        only_keys(object, &["index", "replace"])
            .ok_or_else(|| DocumentError::spec("a slide has an unknown key."))?;
        let index = object
            .get("index")
            .and_then(Value::as_u64)
            .filter(|index| (1..=MAX_PPTX_SLIDE_INDEX).contains(index))
            .ok_or_else(|| {
                DocumentError::spec(format!(
                    "slide index must be an integer from 1 to {MAX_PPTX_SLIDE_INDEX}."
                ))
            })?;
        if !seen.insert(index) {
            return Err(DocumentError::spec("a slide index is repeated."));
        }
        let replace = object
            .get("replace")
            .and_then(Value::as_object)
            .ok_or_else(|| DocumentError::spec("slide.replace must be an object."))?;
        if replace.is_empty() || replace.len() > MAX_TOKENS_PER_SLIDE {
            return Err(DocumentError::spec(format!(
                "slide.replace must contain 1–{MAX_TOKENS_PER_SLIDE} tokens."
            )));
        }
        let mut tokens = BTreeMap::new();
        for (token, text) in replace {
            if token.trim().is_empty() || token.chars().count() > MAX_TOKEN_CHARS {
                return Err(DocumentError::spec(format!(
                    "a token must be 1–{MAX_TOKEN_CHARS} characters."
                )));
            }
            let text = text
                .as_str()
                .ok_or_else(|| DocumentError::spec("a token replacement must be a string."))?;
            tokens.insert(
                token.clone(),
                bounded_text(text, MAX_CELL_TEXT_CHARS, "a token replacement")?,
            );
        }
        out.push(SlideReplacement {
            index,
            replace: tokens,
        });
    }
    Ok(SlideSpec { slides: out })
}

/// Parse `edit_document` arguments.
pub fn parse_edit(arguments: &Map<String, Value>) -> Result<EditRequest, DocumentError> {
    only_keys(arguments, &["attachment_id", "operations"])
        .ok_or_else(|| DocumentError::invalid("edit_document received an unknown argument."))?;
    let attachment_id = required_string(arguments, "attachment_id")?;
    let operations = arguments
        .get("operations")
        .and_then(Value::as_array)
        .ok_or_else(|| DocumentError::invalid("operations must be an array."))?;
    if operations.is_empty() || operations.len() > MAX_EDIT_OPERATIONS {
        return Err(DocumentError::new(
            "budget_edit_operations",
            format!("operations must contain 1–{MAX_EDIT_OPERATIONS} entries."),
        ));
    }
    let operations = operations
        .iter()
        .map(parse_operation)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EditRequest {
        attachment_id,
        operations,
    })
}

fn parse_operation(value: &Value) -> Result<EditOperation, DocumentError> {
    let object = as_object(value).ok_or_else(|| {
        DocumentError::new(
            "edit_operation_invalid",
            "each operation must be an object.",
        )
    })?;
    let op = required_string(object, "op")?;
    match op.as_str() {
        "replace_text" => {
            only_keys(object, &["op", "old", "new", "replace_all"]).ok_or_else(|| {
                DocumentError::new("edit_operation_invalid", "replace_text has an unknown key.")
            })?;
            let old = bounded_text(&required_string(object, "old")?, MAX_CELL_TEXT_CHARS, "old")?;
            let new = match object.get("new") {
                Some(Value::String(text)) => bounded_text(text, MAX_CELL_TEXT_CHARS, "new")?,
                _ => {
                    return Err(DocumentError::new(
                        "edit_operation_invalid",
                        "replace_text requires a new string.",
                    ));
                }
            };
            let replace_all = match object.get("replace_all") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(value)) => *value,
                Some(_) => {
                    return Err(DocumentError::new(
                        "edit_operation_invalid",
                        "replace_all must be a boolean.",
                    ));
                }
            };
            Ok(EditOperation::ReplaceText {
                old,
                new,
                replace_all,
            })
        }
        "insert_paragraph_after" => {
            only_keys(object, &["op", "anchor", "text"]).ok_or_else(|| {
                DocumentError::new(
                    "edit_operation_invalid",
                    "insert_paragraph_after has an unknown key.",
                )
            })?;
            Ok(EditOperation::InsertParagraphAfter {
                anchor: bounded_text(
                    &required_string(object, "anchor")?,
                    MAX_CELL_TEXT_CHARS,
                    "anchor",
                )?,
                text: bounded_text(
                    &required_string(object, "text")?,
                    MAX_CELL_TEXT_CHARS,
                    "text",
                )?,
            })
        }
        "set_table_cell" => {
            only_keys(object, &["op", "table", "row", "column", "text"]).ok_or_else(|| {
                DocumentError::new(
                    "edit_operation_invalid",
                    "set_table_cell has an unknown key.",
                )
            })?;
            let table = object
                .get("table")
                .and_then(Value::as_u64)
                .filter(|value| (1..=1_000).contains(value))
                .ok_or_else(|| {
                    DocumentError::new(
                        "edit_operation_invalid",
                        "table is a 1-based table number (1–1000).",
                    )
                })?;
            let row = object
                .get("row")
                .and_then(Value::as_u64)
                .filter(|value| *value <= 10_000)
                .ok_or_else(|| {
                    DocumentError::new(
                        "edit_operation_invalid",
                        "row is a zero-based row index (0–10000).",
                    )
                })?;
            let column = object
                .get("column")
                .and_then(Value::as_u64)
                .filter(|value| *value <= 1_000)
                .ok_or_else(|| {
                    DocumentError::new(
                        "edit_operation_invalid",
                        "column is a zero-based column index (0–1000).",
                    )
                })?;
            Ok(EditOperation::SetTableCell {
                table: table as usize,
                row: row as usize,
                column: column as usize,
                text: bounded_text(
                    &required_string(object, "text")?,
                    MAX_CELL_TEXT_CHARS,
                    "text",
                )?,
            })
        }
        "set_cell" => {
            only_keys(object, &["op", "sheet", "cell", "value", "formula"]).ok_or_else(|| {
                DocumentError::new("edit_operation_invalid", "set_cell has an unknown key.")
            })?;
            let sheet = bounded_text(&required_string(object, "sheet")?, 31, "sheet")?;
            let cell = normalize_cell(&required_string(object, "cell")?)?;
            let has_value = object.contains_key("value") && !object["value"].is_null();
            let has_formula = object.contains_key("formula") && !object["formula"].is_null();
            if has_value == has_formula {
                return Err(DocumentError::new(
                    "edit_operation_invalid",
                    "set_cell takes exactly one of value or formula.",
                ));
            }
            let value = if has_formula {
                let formula = object
                    .get("formula")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| text.starts_with('=') && text.len() > 1)
                    .ok_or_else(|| {
                        DocumentError::new(
                            "edit_operation_invalid",
                            "formula must be a string starting with '='.",
                        )
                    })?;
                CellValue::Formula(formula.to_owned())
            } else {
                parse_cell_value(&object["value"])?
            };
            Ok(EditOperation::SetCell { sheet, cell, value })
        }
        "set_range" => {
            only_keys(object, &["op", "sheet", "start", "rows"]).ok_or_else(|| {
                DocumentError::new("edit_operation_invalid", "set_range has an unknown key.")
            })?;
            let sheet = bounded_text(&required_string(object, "sheet")?, 31, "sheet")?;
            let start = normalize_cell(&required_string(object, "start")?)?;
            let rows = object
                .get("rows")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    DocumentError::new("edit_operation_invalid", "rows must be an array.")
                })?;
            if rows.is_empty() || rows.len() > MAX_SHEET_ROWS {
                return Err(DocumentError::new(
                    "edit_operation_invalid",
                    format!("rows must contain 1–{MAX_SHEET_ROWS} rows."),
                ));
            }
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                let values = row.as_array().ok_or_else(|| {
                    DocumentError::new("edit_operation_invalid", "each row must be an array.")
                })?;
                if values.is_empty() || values.len() > MAX_SHEET_COLUMNS {
                    return Err(DocumentError::new(
                        "edit_operation_invalid",
                        format!("a row has 1–{MAX_SHEET_COLUMNS} values."),
                    ));
                }
                out.push(
                    values
                        .iter()
                        .map(parse_cell_value)
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            // The written rectangle must stay inside the bounded sheet.
            let (start_column, start_row) = parse_cell_reference(&start).ok_or_else(|| {
                DocumentError::new("edit_operation_invalid", "start is not an A1 cell.")
            })?;
            let width = out.iter().map(Vec::len).max().unwrap_or(0) as u32;
            let height = out.len() as u32;
            if start_column as usize + width as usize - 1 > MAX_SHEET_COLUMNS
                || start_row as usize + height as usize - 1 > MAX_SHEET_ROWS
            {
                return Err(DocumentError::new(
                    "edit_operation_invalid",
                    "the range is outside the 1,000 × 64 sheet bounds.",
                ));
            }
            Ok(EditOperation::SetRange {
                sheet,
                start,
                rows: out,
            })
        }
        _ => Err(DocumentError::new(
            "edit_operation_invalid",
            "op must be replace_text, insert_paragraph_after, set_table_cell, set_cell or set_range.",
        )),
    }
}

fn parse_cell_value(value: &Value) -> Result<CellValue, DocumentError> {
    match value {
        Value::String(text) => Ok(CellValue::Text(bounded_text(
            text,
            MAX_CELL_TEXT_CHARS,
            "a cell",
        )?)),
        Value::Number(number) => number
            .as_f64()
            .filter(|value| value.is_finite())
            .map(CellValue::Number)
            .ok_or_else(|| DocumentError::spec("a number cell is not finite.")),
        Value::Bool(value) => Ok(CellValue::Bool(*value)),
        Value::Null => Ok(CellValue::Text(String::new())),
        _ => Err(DocumentError::spec(
            "cell values are strings, numbers or booleans.",
        )),
    }
}

/// Parse `A1` (or `$A$1`) into 1-based `(column, row)`.
pub fn parse_cell_reference(value: &str) -> Option<(u32, u32)> {
    let text = value.trim().replace('$', "");
    let mut letters = 0u32;
    let mut column = 0u32;
    let mut digits = String::new();
    for character in text.chars() {
        if character.is_ascii_alphabetic() && digits.is_empty() && letters < 3 {
            column = column
                .checked_mul(26)?
                .checked_add((character.to_ascii_uppercase() as u8 - b'A' + 1) as u32)?;
            letters += 1;
        } else if character.is_ascii_digit() && letters > 0 {
            digits.push(character);
        } else {
            return None;
        }
    }
    if letters == 0 || digits.is_empty() {
        return None;
    }
    let row: u32 = digits.parse().ok()?;
    if row == 0 || column == 0 {
        return None;
    }
    Some((column, row))
}

/// Parse `A1:B2` into two 1-based corners.
pub fn parse_range(value: &str) -> Option<((u32, u32), (u32, u32))> {
    let (start, end) = value.trim().split_once(':')?;
    Some((parse_cell_reference(start)?, parse_cell_reference(end)?))
}

/// Normalize a cell reference to uppercase without `$`.
pub fn normalize_cell(value: &str) -> Result<String, DocumentError> {
    let compact = value.trim().replace('$', "").to_ascii_uppercase();
    parse_cell_reference(&compact)
        .map(|_| compact)
        .ok_or_else(|| DocumentError::new("edit_operation_invalid", "value is not an A1 cell."))
}

/// Render a 1-based column/row pair as `A1`.
pub fn cell_name(column: u32, row: u32) -> String {
    let mut name = String::new();
    let mut column = column;
    while column > 0 {
        let remainder = ((column - 1) % 26) as u8;
        name.insert(0, (b'A' + remainder) as char);
        column = (column - 1) / 26;
    }
    name.push_str(&row.to_string());
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_references_round_trip_and_reject_junk() {
        assert_eq!(parse_cell_reference("A1"), Some((1, 1)));
        assert_eq!(parse_cell_reference("$AB$12"), Some((28, 12)));
        assert_eq!(parse_cell_reference("A0"), None);
        assert_eq!(parse_cell_reference("1A"), None);
        assert_eq!(parse_cell_reference("A"), None);
        assert_eq!(cell_name(28, 12), "AB12");
        assert_eq!(parse_range("A1:B2"), Some(((1, 1), (2, 2))));
    }

    #[test]
    fn write_requires_a_closed_spec() {
        let mut arguments = Map::new();
        arguments.insert("format".into(), Value::String("xlsx".into()));
        arguments.insert("title".into(), Value::String("Budget".into()));
        arguments.insert(
            "spec".into(),
            serde_json::json!({
                "sheets": [{
                    "name": "Budget",
                    "columns": [{ "header": "Item", "width": 24 }],
                    "rows": [["Rent"], [42.5], [true]],
                    "formulas": { "B4": "=SUM(B2:B3)" },
                    "merged": ["A6:B6"],
                    "autofilter": true
                }]
            }),
        );
        let request = parse_write(&arguments).unwrap();
        let spec = request.xlsx_spec.unwrap();
        let sheet = &spec.sheets[0];
        assert_eq!(sheet.name, "Budget");
        assert_eq!(sheet.rows.len(), 3);
        assert_eq!(sheet.formulas.get("B4").unwrap(), "=SUM(B2:B3)");

        arguments.insert("extra".into(), Value::Bool(true));
        assert_eq!(
            parse_write(&arguments).unwrap_err().code,
            "document_invalid_arguments"
        );
    }

    #[test]
    fn pptx_requires_a_reference_and_rejects_a_bad_index() {
        let arguments = serde_json::json!({
            "format": "pptx",
            "title": "Deck",
            "spec": { "slides": [{ "index": 0, "replace": { "{{title}}": "x" } }] }
        });
        let parsed = parse_write(arguments.as_object().unwrap());
        assert_eq!(parsed.unwrap_err().code, "document_spec_invalid");

        let arguments = serde_json::json!({
            "format": "pptx",
            "title": "Deck",
            "spec": { "slides": [{ "index": 1, "replace": { "{{title}}": "x" } }] }
        });
        let parsed = parse_write(arguments.as_object().unwrap());
        assert_eq!(parsed.unwrap_err().code, "document_reference_required");
    }

    #[test]
    fn edit_operation_bounds_are_typed() {
        let arguments = serde_json::json!({
            "attachment_id": "abc",
            "operations": [{ "op": "replace_text", "old": "a", "new": "b" }]
        });
        assert!(parse_edit(arguments.as_object().unwrap()).is_ok());

        let arguments = serde_json::json!({
            "attachment_id": "abc",
            "operations": [{ "op": "set_cell", "sheet": "S", "cell": "A1", "value": 1, "formula": "=1" }]
        });
        assert_eq!(
            parse_edit(arguments.as_object().unwrap()).unwrap_err().code,
            "edit_operation_invalid"
        );
    }
}
