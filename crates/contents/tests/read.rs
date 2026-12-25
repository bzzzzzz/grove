//! The text of each kind of file, from small ones made here.

use googletest::prelude::*;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use typed_graph_contents::{Kind, read};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

struct Folder(TempDir);

impl Folder {
    fn new() -> Folder {
        Folder(TempDir::new().expect("a temp dir"))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.path().join(name);
        fs::write(&path, bytes).expect("a file");
        path
    }

    fn pack(&self, name: &str, parts: &[(&str, &str)]) -> PathBuf {
        let path = self.0.path().join(name);
        let mut archive = ZipWriter::new(fs::File::create(&path).expect("a file"));
        for (part, content) in parts {
            archive.start_file(*part, SimpleFileOptions::default()).expect("a part");
            archive.write_all(content.as_bytes()).expect("its content");
        }
        archive.finish().expect("an archive");
        path
    }
}

/// The lines that hold something.
fn lines(file: &Path) -> Vec<String> {
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    let kind = Kind::of(&extension).expect("a kind with words");
    let text = read(file, kind).unwrap_or_default();
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

/// A PDF of one page that draws this.
fn pdf(drawing: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R \
         /Resources << /Font << /F 5 0 R >> >> >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{drawing}\nendstream", drawing.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
    ];
    let mut file = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        places.push(file.len());
        file.push_str(&format!("{} 0 obj\n{object}\nendobj\n", at + 1));
    }
    let table = file.len();
    file.push_str("xref\n0 6\n0000000000 65535 f \n");
    for place in places {
        file.push_str(&format!("{place:010} 00000 n \n"));
    }
    file.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    ));
    file.into_bytes()
}

#[gtest]
fn a_pdf_gives_its_lines_with_split_words_joined_and_nothing_twice() {
    let folder = Folder::new();
    let drawing = "BT /F 12 Tf 50 700 Td (Invoice for the) Tj 0 -14 Td (repair of a hurdy-) Tj 0 -14 Td (gurdy) Tj \
                   0 -60 Td [(To) -900 (tal) 20 (s)] TJ ET BT /F 12 Tf 50 400 Td (Bold) Tj ET \
                   BT /F 12 Tf 50.2 400 Td (Bold) Tj ET";
    let file = folder.write("a.PDF", &pdf(drawing));

    expect_eq!(
        lines(&file),
        ["Invoice for the", "repair of a hurdygurdy", "To tals", "Bold"]
    );
}

#[gtest]
fn office_documents_give_what_they_show() {
    let folder = Folder::new();
    let word = folder.pack(
        "a.docx",
        &[
            ("word/footnotes.xml", "<w:p><w:r><w:t>A note</w:t></w:r></w:p>"),
            (
                "word/document.xml",
                "<w:document><w:p><w:r><w:t>Tom &amp; </w:t></w:r><w:r><w:instrText>PAGE</w:instrText><w:t>Ann</w:t>\
                 </w:r></w:p><w:p><w:r><w:t>Two</w:t><w:tab/><w:t>x</w:t></w:r></w:p></w:document>",
            ),
            ("word/styles.xml", "<w:t>Style</w:t>"),
        ],
    );
    let slide = |text: &str| format!("<p:sld><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:sld>");
    let slides = folder.pack(
        "a.pptx",
        &[
            ("ppt/slides/slide10.xml", &slide("Tenth")),
            ("ppt/slides/slide2.xml", &slide("Second")),
            ("ppt/notesSlides/notesSlide2.xml", &slide("Said")),
        ],
    );
    let open = folder.pack(
        "a.odt",
        &[(
            "content.xml",
            "<office:text><text:h>Head</text:h><text:p>One<text:s/>line</text:p></office:text>",
        )],
    );

    expect_eq!(lines(&word), ["Tom & Ann", "Two x", "A note"]);
    expect_eq!(lines(&slides), ["Second", "Said", "Tenth"]);
    expect_eq!(lines(&open), ["Head", "One line"]);
}

#[gtest]
fn a_spreadsheet_gives_its_sheets_and_rows() {
    let folder = Folder::new();
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let links = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let packed = "xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"";
    let file = folder.pack(
        "a.xlsx",
        &[
            (
                "[Content_Types].xml",
                "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
            ),
            (
                "_rels/.rels",
                &format!("<Relationships {packed}><Relationship Id=\"r\" Type=\"{links}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"),
            ),
            (
                "xl/workbook.xml",
                &format!("<workbook {main} xmlns:r=\"{links}\"><sheets><sheet name=\"Costs\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                &format!("<Relationships {packed}><Relationship Id=\"rId1\" Type=\"{links}/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>"),
            ),
            (
                "xl/worksheets/sheet1.xml",
                &format!("<worksheet {main}><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Струны</t></is></c><c r=\"C1\"><v>42.5</v></c></row></sheetData></worksheet>"),
            ),
        ],
    );

    expect_eq!(lines(&file), ["Costs", "Струны\t42.5"]);
}

#[gtest]
fn a_book_a_page_and_a_mail_give_their_text() {
    let folder = Folder::new();
    let page = "<html><head><title>No</title></head><body><h1>Глава</h1><p>Text&nbsp;here</p></body></html>";
    let book = folder.pack("a.epub", &[("OEBPS/one.xhtml", page), ("OEBPS/style.css", "p {}")]);
    let web = folder.write("a.html", page.as_bytes());
    let mail = folder.write(
        "a.eml",
        b"From: Ann <ann@example.com>\r\nTo: tom@example.com\r\nSubject: =?utf-8?B?0JHQuNC70LXRgg==?=\r\n\
          Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\nWW91ciB0aWNrZXQ=\r\n",
    );

    expect_eq!(lines(&book), ["Глава", "Text here"]);
    expect_eq!(lines(&web), ["Глава", "Text here"]);
    expect_eq!(
        lines(&mail),
        ["Билет", "Ann ann@example.com", "tom@example.com", "Your ticket"]
    );
}

#[gtest]
fn any_file_that_is_text_is_read_and_no_other() {
    let folder = Folder::new();
    let wide: Vec<u8> = "\u{FEFF}Привет".encode_utf16().flat_map(u16::to_le_bytes).collect();

    expect_eq!(lines(&folder.write("a.yaml", b"key: value")), ["key: value"]);
    expect_eq!(lines(&folder.write("LICENSE", b"MIT")), ["MIT"]);
    expect_eq!(lines(&folder.write("wide.txt", &wide)), ["Привет"]);
    expect_eq!(
        lines(&folder.write("a.igc", b"HFPLT:Ann\nB1101355206343N\n")),
        ["HFPLT:Ann"]
    );
    expect_eq!(lines(&folder.write("a.dat", b"ab\0cd")), [""; 0]);
    expect_eq!(lines(&folder.write("a.dat", b"\xff\xf0")), [""; 0]);
    expect_eq!(Kind::of("JPG"), None);
}

#[gtest]
fn what_is_broken_has_no_text() {
    let folder = Folder::new();
    for name in [
        "a.pdf", "a.docx", "a.pptx", "a.xlsx", "a.xls", "a.ods", "a.odt", "a.epub",
    ] {
        expect_eq!(lines(&folder.write(name, b"%PDF nonsense")), [""; 0], "{name}");
        expect_eq!(lines(&folder.write(name, b"")), [""; 0], "{name}");
    }
}
