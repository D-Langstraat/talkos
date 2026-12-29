//! Documents and tables that Word, Excel and LibreOffice open, with something
//! in them. Such a file is a zip with a few pages of XML, so it takes no
//! program to make one.

use flate2::Crc;

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const KINDS: &str = "application/vnd.openxmlformats";

/// A document with these paragraphs. A line that starts with `# ` is a heading.
pub(super) fn document(text: &str) -> Vec<u8> {
    let paragraph = |line: &str| {
        let (looks, line) = match line.trim_start_matches('#') {
            rest if rest.len() < line.len() && rest.starts_with(' ') => {
                (r#"<w:rPr><w:b/><w:sz w:val="32"/></w:rPr>"#, rest.trim())
            }
            _ => ("", line),
        };
        let says = for_xml(line);
        format!(r#"<w:p><w:r>{looks}<w:t xml:space="preserve">{says}</w:t></w:r></w:p>"#)
    };
    let all: String = text.lines().map(paragraph).collect();
    let page = format!(
        r#"{HEAD}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{all}<w:sectPr/></w:body></w:document>"#
    );
    let kind = format!("{KINDS}-officedocument.wordprocessingml.document.main+xml");
    zip(&[
        (
            "[Content_Types].xml",
            types(&[("/word/document.xml", &kind)]),
        ),
        (
            "_rels/.rels",
            relation("officeDocument", "word/document.xml"),
        ),
        ("word/document.xml", page),
    ])
}

/// A table: one row a line, the cells apart by tabs or, without any, commas.
pub(super) fn spreadsheet(text: &str) -> Vec<u8> {
    let tabs = text.contains('\t');
    let mut rows = String::new();
    for (row, line) in text.lines().enumerate() {
        let cells = match tabs {
            true => line.split('\t').map(str::to_string).collect(),
            false => by_commas(line),
        };
        rows.push_str(&format!(r#"<row r="{}">"#, row + 1));
        for (column, cell) in cells.iter().enumerate() {
            let at = format!("{}{}", letters(column), row + 1);
            let cell = cell.trim();
            // "007" is a name, and so is a phone number.
            let is_number = cell.parse::<f64>().is_ok_and(f64::is_finite)
                && !(cell.len() > 1 && cell.starts_with('0') && !cell.starts_with("0."))
                && cell.len() <= 15;
            rows.push_str(&match cell.strip_prefix('=') {
                Some(sum) => format!(r#"<c r="{at}"><f>{}</f></c>"#, for_xml(sum)),
                None if is_number => format!(r#"<c r="{at}"><v>{cell}</v></c>"#),
                None => format!(
                    r#"<c r="{at}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    for_xml(cell)
                ),
            });
        }
        rows.push_str("</row>");
    }
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let book = format!(
        r#"{HEAD}<workbook xmlns="{main}" xmlns:r="{OFFICE}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets><calcPr fullCalcOnLoad="1"/></workbook>"#
    );
    let sheet =
        format!(r#"{HEAD}<worksheet xmlns="{main}"><sheetData>{rows}</sheetData></worksheet>"#);
    let of_book = format!("{KINDS}-officedocument.spreadsheetml.sheet.main+xml");
    let of_sheet = format!("{KINDS}-officedocument.spreadsheetml.worksheet+xml");
    zip(&[
        (
            "[Content_Types].xml",
            types(&[
                ("/xl/workbook.xml", &of_book),
                ("/xl/worksheets/sheet1.xml", &of_sheet),
            ]),
        ),
        ("_rels/.rels", relation("officeDocument", "xl/workbook.xml")),
        ("xl/workbook.xml", book),
        (
            "xl/_rels/workbook.xml.rels",
            relation("worksheet", "worksheets/sheet1.xml"),
        ),
        ("xl/worksheets/sheet1.xml", sheet),
    ])
}

fn by_commas(line: &str) -> Vec<String> {
    let (mut cells, mut quoted) = (vec![String::new()], false);
    let mut letters = line.chars().peekable();
    while let Some(c) = letters.next() {
        let last = cells.last_mut().expect("there is always one");
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                last.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => cells.push(String::new()),
            c => last.push(c),
        }
    }
    cells
}

/// A to Z, and then AA.
fn letters(mut column: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + u8::try_from(column % 26).unwrap_or(0)));
        if column < 26 {
            return name;
        }
        column = column / 26 - 1;
    }
}

fn for_xml(text: &str) -> String {
    let fine = |c: &char| !c.is_control() || *c == '\t';
    text.chars()
        .filter(fine)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn types(all: &[(&str, &str)]) -> String {
    let parts: String = all
        .iter()
        .map(|(name, kind)| format!(r#"<Override PartName="{name}" ContentType="{kind}"/>"#))
        .collect();
    format!(
        r#"{HEAD}<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="{KINDS}-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{parts}</Types>"#
    )
}

fn relation(kind: &str, target: &str) -> String {
    format!(
        r#"{HEAD}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{OFFICE}/{kind}" Target="{target}"/></Relationships>"#
    )
}

/// The files one after the other, as they are, and a list of them at the end.
fn zip(files: &[(&str, String)]) -> Vec<u8> {
    // The first of January 1980, which is where the format begins.
    const DAY: u16 = 0x21;
    let short = |n: usize| u16::try_from(n).unwrap_or(u16::MAX).to_le_bytes();
    let long = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let (mut all, mut list) = (Vec::new(), Vec::new());
    for (name, says) in files {
        let mut sum = Crc::new();
        sum.update(says.as_bytes());
        let at = all.len();
        let mut about = Vec::new();
        about.extend(20_u16.to_le_bytes());
        about.extend([0; 4]);
        about.extend(0_u16.to_le_bytes());
        about.extend(DAY.to_le_bytes());
        about.extend(sum.sum().to_le_bytes());
        about.extend(long(says.len()));
        about.extend(long(says.len()));
        about.extend(short(name.len()));
        about.extend([0; 2]);
        all.extend(*b"PK\x03\x04");
        all.extend(&about);
        all.extend(name.as_bytes());
        all.extend(says.as_bytes());
        list.extend(*b"PK\x01\x02");
        list.extend(20_u16.to_le_bytes());
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(long(at));
        list.extend(name.as_bytes());
    }
    let at = all.len();
    all.extend(&list);
    all.extend(*b"PK\x05\x06");
    all.extend([0; 4]);
    all.extend(short(files.len()));
    all.extend(short(files.len()));
    all.extend(long(list.len()));
    all.extend(long(at));
    all.extend([0; 2]);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_has_its_figures_as_figures() {
        let text = "Item,Price\n\"Nuts, salted\",3.50\nCode,007\nAll,=SUM(B2:B2)";
        let file = spreadsheet(text);
        let all = String::from_utf8_lossy(&file);
        assert!(file.starts_with(b"PK"));
        assert!(
            all.contains("<v>3.50</v>") && all.contains("Nuts, salted"),
            "{all}"
        );
        assert!(all.contains("<f>SUM(B2:B2)</f>") && !all.contains("<v>007</v>"));
        assert_eq!(
            (letters(0), letters(25), letters(26)),
            ("A".into(), "Z".into(), "AA".into())
        );
    }

    #[test]
    fn a_document_says_what_it_was_given() {
        let file = document("# Trip\nBring <tea> & socks");
        let all = String::from_utf8_lossy(&file);
        assert!(all.contains("Bring &lt;tea&gt; &amp; socks") && all.contains("<w:b/>"));
        assert!(!all.contains("# Trip"));
    }
}
