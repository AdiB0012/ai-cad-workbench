//! The shopping list as a file: CSV, or XLSX for Excel and LibreOffice
//! (F-706). The same list always gives the same bytes (NF-09).
//!
//! **No text is run as a formula.** A part's name, a component's and a
//! supplier's come from the project, and a project may come from somebody
//! else (NF-12). XLSX says of each cell that it is text. CSV cannot, and a
//! spreadsheet takes a text that begins with `=`, `+`, `-` or `@` for a
//! formula, so such a text gets a `'` in front, every text is in quotes, and
//! a quote in it is doubled (OWASP, "CSV Injection").
//!
//! **Numbers are numbers.** In XLSX the packs, the costs and their sum are
//! formulas of the app's own, with their results beside them: whoever types
//! another price into the sheet gets the new sum. A CSV writes numbers with
//! the language's decimal sign. A print time is a duration in both.

use rust_xlsxwriter::{
    DocProperties, ExcelDateTime, Format, FormatAlign, Formula, Workbook, XlsxError,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::table::{COLUMNS, Cell, Column, Line, Table};
use crate::error::{ErrorCode, ToolError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum SheetFormat {
    Csv,
    /// For Excel and LibreOffice.
    Xlsx,
}

impl SheetFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

/// `table` as a file of `format`.
pub fn bytes(table: &Table, format: SheetFormat) -> Result<Vec<u8>, ToolError> {
    match format {
        SheetFormat::Csv => Ok(csv(table).into_bytes()),
        SheetFormat::Xlsx => xlsx(table).map_err(|err| {
            ToolError::new(
                ErrorCode::InvalidInput,
                format!("the sheet could not be written: {err}"),
            )
        }),
    }
}

/// What a spreadsheet takes for the start of a formula. Some read the wide
/// forms of Asian keyboards the same way.
const STARTS_A_FORMULA: [char; 11] = [
    '=', '+', '-', '@', '\t', '\r', '\n', '\u{FF1D}', '\u{FF0B}', '\u{FF0D}', '\u{FF20}',
];

/// A text as one field of a CSV.
fn quoted(text: &str) -> String {
    // One line stays one line, whatever a hand-edited file holds.
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let guard = if text.trim_start().starts_with(STARTS_A_FORMULA) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

fn csv(table: &Table) -> String {
    let words = table.words;
    let field = |cell: &Cell| match cell {
        Cell::Empty => String::new(),
        Cell::Text(text) => quoted(text),
        Cell::Count(count) => count.to_string(),
        Cell::Grams(grams) => format!("{grams:.1}").replace('.', &words.decimal.to_string()),
        Cell::Money(sum) => format!("{sum:.2}").replace('.', &words.decimal.to_string()),
        Cell::Minutes(minutes) => clock(*minutes),
    };
    let separator = words.separator.to_string();
    // Excel reads a CSV as UTF-8 only when it says so.
    let mut out = String::from("\u{FEFF}");
    let mut write = |fields: &[String]| {
        out.push_str(&fields.join(&separator));
        out.push_str("\r\n");
    };
    let header: Vec<String> = table.header.iter().map(|name| quoted(name)).collect();
    write(&header);
    for line in &table.lines {
        write(&line.each_ref().map(field));
    }
    write(&[]);
    for (name, grams) in &table.filament {
        write(&sums(name, &[(Column::Grams, Cell::Grams(*grams))]).map(|cell| field(&cell)));
    }
    let time = table.minutes.map(|m| (Column::Time, Cell::Minutes(m)));
    let cost = table.total.map(|sum| (Column::Cost, Cell::Money(sum)));
    let total: Vec<_> = time.into_iter().chain(cost).collect();
    if !total.is_empty() {
        write(&sums(words.total, &total).map(|cell| field(&cell)));
    }
    write(&[]);
    for note in &table.notes {
        write(&[quoted(note)]);
    }
    out
}

/// A line of the sums: its name in the first column, each sum below what it
/// adds up.
fn sums(name: &str, sums: &[(Column, Cell)]) -> Line {
    COLUMNS.map(|column| match column {
        Column::Group => Cell::Text(name.to_string()),
        _ => sums
            .iter()
            .find(|(of, _)| *of == column)
            .map_or(Cell::Empty, |(_, sum)| sum.clone()),
    })
}

/// Minutes as a spreadsheet reads a duration, such as `1:05`.
fn clock(minutes: u64) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// Minutes as a spreadsheet keeps a duration: in days.
fn days(minutes: u64) -> f64 {
    minutes as f64 / 1440.0
}

/// How wide a column is, in characters.
fn width(column: Column) -> f64 {
    match column {
        Column::Group => 28.0,
        Column::Item | Column::UsedIn => 36.0,
        Column::Standard | Column::Supplier => 21.0,
        Column::PackPrice | Column::Pack | Column::TimeEach | Column::Time => 22.0,
        Column::Cost | Column::GramsEach => 15.0,
        Column::Count | Column::Material | Column::Grams | Column::Packs => 11.0,
    }
}

/// Whether a column holds numbers, which stand at its right side.
fn is_number(column: Column) -> bool {
    use Column::{Cost, Count, Grams, GramsEach, Pack, PackPrice, Packs, Time, TimeEach};
    matches!(
        column,
        Count | GramsEach | Grams | TimeEach | Time | PackPrice | Pack | Packs | Cost
    )
}

/// Whether a column of text stands beside numbers at its left, which would
/// touch it.
fn after_a_number(column: Column) -> bool {
    let before = place(column).checked_sub(1).map(|i| COLUMNS[i]);
    !is_number(column) && before.is_some_and(is_number)
}

/// Where `column` stands in a line.
fn place(column: Column) -> usize {
    COLUMNS
        .iter()
        .position(|c| *c == column)
        .unwrap_or_default()
}

/// [`place`] as a sheet's column. There are fewer than 26, so each has one
/// letter ([`letter`]).
fn at(column: Column) -> u16 {
    u16::try_from(place(column)).unwrap_or_default()
}

fn letter(column: Column) -> char {
    char::from(b'A' + u8::try_from(place(column)).unwrap_or_default())
}

fn xlsx(table: &Table) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    // The library stamps the time of the save. The app's files have none, so
    // the same list is the same file (NF-09).
    let when = ExcelDateTime::from_ymd(2000, 1, 1)?;
    book.set_properties(&DocProperties::new().set_creation_datetime(&when));
    let bold = Format::new().set_bold();
    let indented = Format::new().set_indent(1);
    let grams = Format::new().set_num_format("0.0");
    let money = Format::new().set_num_format("#,##0.00");
    let money_bold = money.clone().set_bold();
    // Hours past a day go on counting.
    let time = Format::new().set_num_format("[h]:mm");
    let time_bold = time.clone().set_bold();
    let sheet = book.add_worksheet();
    sheet.set_name(table.words.sheet)?;
    sheet.set_freeze_panes(1, 2)?;
    // On paper (A4) every column is on one page, below the headings.
    sheet.set_paper_size(9).set_landscape();
    sheet.set_print_fit_to_pages(1, 0).set_repeat_rows(0, 0)?;
    // A cost nobody knows yet is an empty text. The library writes 0 for it
    // otherwise, and LibreOffice shows what is written.
    sheet.set_formula_result_default("");
    for (column, name) in COLUMNS.into_iter().zip(&table.header) {
        sheet.set_column_width(at(column), width(column))?;
        let format = if is_number(column) {
            bold.clone().set_align(FormatAlign::Right)
        } else if after_a_number(column) {
            bold.clone().set_indent(1)
        } else {
            bold.clone()
        };
        sheet.write_string_with_format(0, at(column), name, &format)?;
    }
    let [count, price, pack, packs, cost] = [
        Column::Count,
        Column::PackPrice,
        Column::Pack,
        Column::Packs,
        Column::Cost,
    ]
    .map(letter);
    let mut row = 1u32;
    for line in &table.lines {
        let number = row + 1;
        for (column, cell) in COLUMNS.into_iter().zip(line) {
            let at = at(column);
            match (column, cell) {
                (Column::Packs, Cell::Count(n)) => {
                    let formula = format!("=ROUNDUP({count}{number}/{pack}{number},0)");
                    let formula = Formula::new(formula).set_result(n.to_string());
                    sheet.write_formula(row, at, formula)?;
                }
                // A line to buy has its cost as a formula also without a
                // price, for whoever types one into the sheet.
                (Column::Cost, cost) if line[place(Column::Packs)] != Cell::Empty => {
                    let result = match cost {
                        Cell::Money(cost) => format!("{cost:.2}"),
                        _ => String::new(),
                    };
                    let formula =
                        format!("=IF({price}{number}=\"\",\"\",{packs}{number}*{price}{number})");
                    let formula = Formula::new(formula).set_result(result);
                    sheet.write_formula_with_format(row, at, formula, &money)?;
                }
                (_, Cell::Empty) => {}
                (column, Cell::Text(text)) if after_a_number(column) => {
                    sheet.write_string_with_format(row, at, text, &indented)?;
                }
                (_, Cell::Text(text)) => {
                    sheet.write_string(row, at, text)?;
                }
                (_, Cell::Count(n)) => {
                    sheet.write_number(row, at, *n)?;
                }
                (_, Cell::Grams(g)) => {
                    sheet.write_number_with_format(row, at, *g, &grams)?;
                }
                (_, Cell::Money(sum)) => {
                    sheet.write_number_with_format(row, at, *sum, &money)?;
                }
                (_, Cell::Minutes(minutes)) => {
                    sheet.write_number_with_format(row, at, days(*minutes), &time)?;
                }
            }
        }
        row += 1;
    }
    let last = row;
    row += 1;
    for (name, mass) in &table.filament {
        sheet.write_string(row, 0, name)?;
        sheet.write_number_with_format(row, at(Column::Grams), *mass, &grams)?;
        row += 1;
    }
    if last > 1 {
        let sum = Formula::new(format!("=SUM({cost}2:{cost}{last})"))
            .set_result(format!("{:.2}", table.total.unwrap_or_default()));
        sheet.write_string_with_format(row, 0, table.words.total, &bold)?;
        if let Some(minutes) = table.minutes {
            let all = letter(Column::Time);
            let sum = Formula::new(format!("=SUM({all}2:{all}{last})"))
                .set_result(days(minutes).to_string());
            sheet.write_formula_with_format(row, at(Column::Time), sum, &time_bold)?;
        }
        sheet.write_formula_with_format(row, at(Column::Cost), sum, &money_bold)?;
        row += 1;
    }
    row += 1;
    for note in &table.notes {
        sheet.write_string(row, 0, note)?;
        row += 1;
    }
    book.save_to_buffer()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_would_run_as_a_formula_is_only_text() {
        for (text, field) in [
            ("Motor mount", "\"Motor mount\""),
            ("Shop, Köln; Süd", "\"Shop, Köln; Süd\""),
            ("5\" wheel", "\"5\"\" wheel\""),
            ("=1+1", "\"'=1+1\""),
            ("+49 221", "\"'+49 221\""),
            ("-2", "\"'-2\""),
            ("@SUM(A1)", "\"'@SUM(A1)\""),
            ("  =1", "\"'  =1\""),
            ("\u{FF1D}1", "\"'\u{FF1D}1\""),
            ("\t=1", "\"' =1\""),
            // It cannot leave its field either.
            ("a\",=1", "\"a\"\",=1\""),
            ("a\r\n=1", "\"a  =1\""),
        ] {
            assert_eq!(quoted(text), field, "{text:?}");
        }
    }
}
