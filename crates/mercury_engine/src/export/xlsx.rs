use super::escape;
use super::zip::Zip;
use core_engine::{Error, Result};
use std::fmt::Write;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MOST_COLUMNS: usize = 16_384;
const MOST_ROWS: usize = 1_048_576;
const MOST_CHARS: usize = 32_767;

/// One sheet whose first row is a bold heading that stays in view.
pub fn spreadsheet(rows: &[Vec<String>]) -> Result<Vec<u8>> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns > MOST_COLUMNS || rows.len() > MOST_ROWS {
        return Err(Error::Invalid("This is more than fits in one spreadsheet. Choose fewer files.".into()));
    }
    let mut x = format!(
        "{XML}<worksheet xmlns=\"{SHEET}\"><sheetViews><sheetView workbookViewId=\"0\">\
         <pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>"
    );
    if columns > 0 {
        x.push_str("<cols>");
        for c in 0..columns {
            let longest = rows.iter().filter_map(|r| r.get(c)).flat_map(|s| s.lines()).map(|l| l.chars().count()).max().unwrap_or(0);
            let _ = write!(x, "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, longest.clamp(8, 48) + 2);
        }
        x.push_str("</cols>");
    }
    x.push_str("<sheetData>");
    for (r, row) in rows.iter().enumerate() {
        let _ = write!(x, "<row r=\"{}\">", r + 1);
        for (c, value) in row.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let (at, style) = (format!("{}{}", column(c), r + 1), if r == 0 { 1 } else { 2 });
            if r > 0 && is_number(value) {
                let _ = write!(x, "<c r=\"{at}\"><v>{value}</v></c>");
            } else {
                let text: String = value.chars().take(MOST_CHARS).collect();
                let _ = write!(x, "<c r=\"{at}\" s=\"{style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escape(&text));
            }
        }
        x.push_str("</row>");
    }
    x.push_str("</sheetData></worksheet>");

    let mut z = Zip::default();
    let mut add = |name: &str, body: &str| z.add(name, format!("{XML}{body}").as_bytes());
    add("[Content_Types].xml", &format!(
        "<Types xmlns=\"{PACKAGE}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"{TYPE}.sheet.main+xml\"/>\
         <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"{TYPE}.worksheet+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"{TYPE}.styles+xml\"/></Types>"
    ))?;
    add("_rels/.rels", &format!(
        "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"r1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
    ))?;
    add("xl/_rels/workbook.xml.rels", &format!(
        "<Relationships xmlns=\"{PACKAGE}/relationships\"><Relationship Id=\"r1\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
         <Relationship Id=\"r2\" Type=\"{REL}/styles\" Target=\"styles.xml\"/></Relationships>"
    ))?;
    add("xl/workbook.xml", &format!(
        "<workbook xmlns=\"{SHEET}\" xmlns:r=\"{REL}\"><sheets><sheet name=\"Forms\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>"
    ))?;
    add("xl/styles.xml", &format!(
        "<styleSheet xmlns=\"{SHEET}\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"3\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"49\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\" applyNumberFormat=\"1\"/>\
         <xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/></cellXfs></styleSheet>"
    ))?;
    z.add("xl/worksheets/sheet1.xml", x.as_bytes())?;
    Ok(z.finish())
}

fn column(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
    }
}

/// Only what reads the same as a number, so that postal codes keep their zeros and long numbers their digits.
fn is_number(s: &str) -> bool {
    s.len() <= 15 && s.parse::<f64>().is_ok_and(|v| v.is_finite() && v.to_string() == s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_named_and_numbers_kept() {
        assert_eq!([0, 25, 26, 701, 702].map(column), ["A", "Z", "AA", "ZZ", "AAA"]);
        for (s, number) in [("12", true), ("-1.5", true), ("02134", false), ("1e5", false), ("NaN", false), ("1.50", false), ("", false), ("12345678901234567", false)] {
            assert_eq!(is_number(s), number, "{s}");
        }
        assert!(spreadsheet(&[vec![String::new(); MOST_COLUMNS + 1]]).is_err());
    }
}
