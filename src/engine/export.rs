//! Report exports: CSV, Excel (SpreadsheetML, opens in Excel), and a dependency-free PDF writer.

use super::books::Books;
use super::model::*;
use super::money::usd;
use super::reports::{Cell, Report, RowKind};

fn csv_escape(s: &str) -> String {
    // Neutralise spreadsheet formula injection.
    let s = if s.starts_with(['=', '+', '@']) || (s.starts_with('-') && s.parse::<f64>().is_err()) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

pub fn to_csv(r: &Report) -> String {
    let mut out = String::new();
    out.push_str(&format!("{}\n{}\n", csv_escape(&r.title), csv_escape(&r.subtitle)));
    out.push_str(&r.columns.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for row in &r.rows {
        let cells: Vec<String> = row
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut s = c.plain();
                if i == 0 && row.indent > 0 {
                    s = format!("{}{}", "  ".repeat(row.indent as usize), s);
                }
                csv_escape(&s)
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    for (c, ok) in &r.checks {
        out.push_str(&format!("{},{}\n", csv_escape(&format!("Check: {c}")), if *ok { "PASS" } else { "FAIL" }));
    }
    for n in &r.notes {
        out.push_str(&format!("{}\n", csv_escape(&format!("Note: {n}"))));
    }
    out
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Excel 2003 XML spreadsheet (opens in Excel / LibreOffice / Numbers with numbers kept numeric).
pub fn to_excel_xml(r: &Report) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\"?>\n<?mso-application progid=\"Excel.Sheet\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\n<Styles><Style ss:ID=\"b\"><Font ss:Bold=\"1\"/></Style><Style ss:ID=\"m\"><NumberFormat ss:Format=\"#,##0.00;(#,##0.00)\"/></Style><Style ss:ID=\"bm\"><Font ss:Bold=\"1\"/><NumberFormat ss:Format=\"#,##0.00;(#,##0.00)\"/></Style></Styles>\n",
    );
    let name: String = r.title.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(30).collect();
    s.push_str(&format!("<Worksheet ss:Name=\"{}\"><Table>\n", xml(&name)));
    s.push_str(&format!("<Row><Cell ss:StyleID=\"b\"><Data ss:Type=\"String\">{}</Data></Cell></Row>\n", xml(&r.title)));
    s.push_str(&format!("<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell></Row>\n<Row/>\n", xml(&r.subtitle)));
    s.push_str("<Row>");
    for c in &r.columns {
        s.push_str(&format!("<Cell ss:StyleID=\"b\"><Data ss:Type=\"String\">{}</Data></Cell>", xml(c)));
    }
    s.push_str("</Row>\n");
    for row in &r.rows {
        let bold = matches!(row.kind, RowKind::Section | RowKind::Subtotal | RowKind::Total);
        s.push_str("<Row>");
        for (i, c) in row.cells.iter().enumerate() {
            match c {
                Cell::Money(m) => {
                    let txt = super::money::fmt_amount(*m, 2).replace(',', "");
                    s.push_str(&format!("<Cell ss:StyleID=\"{}\"><Data ss:Type=\"Number\">{txt}</Data></Cell>", if bold { "bm" } else { "m" }));
                }
                Cell::Text(t) => {
                    let t = if i == 0 && row.indent > 0 { format!("{}{}", "   ".repeat(row.indent as usize), t) } else { t.clone() };
                    s.push_str(&format!("<Cell{}><Data ss:Type=\"String\">{}</Data></Cell>", if bold { " ss:StyleID=\"b\"" } else { "" }, xml(&t)));
                }
                Cell::Empty => s.push_str("<Cell/>"),
            }
        }
        s.push_str("</Row>\n");
    }
    for (c, ok) in &r.checks {
        s.push_str(&format!("<Row><Cell><Data ss:Type=\"String\">{}</Data></Cell><Cell><Data ss:Type=\"String\">{}</Data></Cell></Row>\n", xml(&format!("Check: {c}")), if *ok { "PASS" } else { "FAIL" }));
    }
    s.push_str("</Table></Worksheet></Workbook>\n");
    s
}

// ───────────── PDF ─────────────

fn pdf_text(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '–' | '—' => out.push('-'),
            '·' => out.push('|'),
            '→' => out.push_str("->"),
            '÷' => out.push('/'),
            '•' => out.push('*'),
            '…' => out.push_str("..."),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Pages of text lines: (x, y, size, bold, text)
pub struct PdfDoc {
    pages: Vec<Vec<(f32, f32, f32, bool, String)>>,
}

impl PdfDoc {
    pub fn new() -> Self {
        PdfDoc { pages: vec![vec![]] }
    }
    pub fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, s: &str) {
        self.pages.last_mut().unwrap().push((x, y, size, bold, s.to_string()));
    }
    pub fn new_page(&mut self) {
        self.pages.push(vec![]);
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut objs: Vec<String> = vec![];
        let n_pages = self.pages.len();
        // 1 catalog, 2 pages, 3 font, 4 bold font, then per page: page obj, content obj
        objs.push("<< /Type /Catalog /Pages 2 0 R >>".into());
        let kids: Vec<String> = (0..n_pages).map(|i| format!("{} 0 R", 5 + i * 2)).collect();
        objs.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n_pages));
        objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into());
        objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".into());
        for (i, page) in self.pages.iter().enumerate() {
            let mut content = String::new();
            for (x, y, size, bold, s) in page {
                content.push_str(&format!("BT /{} {} Tf {} {} Td ({}) Tj ET\n", if *bold { "F2" } else { "F1" }, size, x, y, pdf_text(s)));
            }
            objs.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                6 + i * 2
            ));
            objs.push(format!("<< /Length {} >>\nstream\n{}endstream", content.len(), content));
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![];
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, xref).as_bytes());
        out
    }
}

impl Default for PdfDoc {
    fn default() -> Self {
        Self::new()
    }
}

fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>()) }
}

pub fn report_pdf(r: &Report, company: &str) -> Vec<u8> {
    let mut pdf = PdfDoc::new();
    let ncols = r.columns.len().max(1);
    let width = 540.0;
    let first_w = if ncols > 6 { 150.0 } else { 220.0 };
    let other_w = (width - first_w) / (ncols as f32 - 1.0).max(1.0);
    let col_x = |i: usize| if i == 0 { 36.0 } else { 36.0 + first_w + other_w * (i as f32 - 1.0) };
    let size = if ncols > 8 { 6.0 } else { 8.0 };
    let maxc = |i: usize| if i == 0 { (first_w / (size * 0.5)) as usize } else { (other_w / (size * 0.5)) as usize };
    let header = |pdf: &mut PdfDoc, page: usize| {
        pdf.text(36.0, 750.0, 9.0, false, company);
        pdf.text(36.0, 732.0, 15.0, true, &r.title);
        pdf.text(36.0, 716.0, 9.0, false, &r.subtitle);
        pdf.text(520.0, 750.0, 8.0, false, &format!("Page {page}"));
        for (i, c) in r.columns.iter().enumerate() {
            pdf.text(col_x(i), 696.0, size, true, &fit(c, maxc(i)));
        }
    };
    let mut page = 1;
    header(&mut pdf, page);
    let mut y = 682.0;
    for row in &r.rows {
        if y < 60.0 {
            pdf.new_page();
            page += 1;
            header(&mut pdf, page);
            y = 682.0;
        }
        let bold = matches!(row.kind, RowKind::Section | RowKind::Subtotal | RowKind::Total);
        for (i, c) in row.cells.iter().enumerate() {
            let t = c.display();
            if t.is_empty() {
                continue;
            }
            let x = col_x(i) + if i == 0 { row.indent as f32 * 10.0 } else { 0.0 };
            pdf.text(x, y, size, bold, &fit(&t, maxc(i)));
        }
        y -= if row.kind == RowKind::Section { 14.0 } else { 11.0 };
    }
    y -= 8.0;
    for (c, ok) in &r.checks {
        if y < 50.0 {
            pdf.new_page();
            y = 740.0;
        }
        pdf.text(36.0, y, 8.0, false, &format!("[{}] {}", if *ok { "PASS" } else { "FAIL" }, c));
        y -= 11.0;
    }
    for n in &r.notes {
        if y < 50.0 {
            pdf.new_page();
            y = 740.0;
        }
        pdf.text(36.0, y, 8.0, false, &fit(n, 120));
        y -= 11.0;
    }
    pdf.to_bytes()
}

pub fn invoice_pdf(books: &Books, inv: &Invoice) -> Vec<u8> {
    let mut pdf = PdfDoc::new();
    let c = &books.customers()[inv.customer as usize - 1];
    pdf.text(36.0, 740.0, 20.0, true, &books.company().legal_name);
    pdf.text(36.0, 722.0, 9.0, false, &books.company().address);
    pdf.text(420.0, 740.0, 20.0, true, "INVOICE");
    pdf.text(420.0, 722.0, 10.0, false, &inv.number);
    pdf.text(36.0, 690.0, 9.0, true, "Bill to");
    pdf.text(36.0, 676.0, 10.0, false, &c.name);
    pdf.text(36.0, 664.0, 9.0, false, &c.email);
    pdf.text(380.0, 690.0, 9.0, false, &format!("Issue date: {}", inv.issue_date));
    pdf.text(380.0, 676.0, 9.0, false, &format!("Due date: {}", inv.due_date));
    pdf.text(380.0, 662.0, 9.0, false, &format!("Status: {}", books.invoice_status(inv, super::date::Date::today()).name()));
    let mut y = 630.0;
    for (x, h) in [(36.0, "Description"), (330.0, "Qty"), (390.0, "Unit price"), (480.0, "Amount")] {
        pdf.text(x, y, 9.0, true, h);
    }
    y -= 16.0;
    for l in &inv.lines {
        pdf.text(36.0, y, 9.0, false, &fit(&l.description, 55));
        pdf.text(330.0, y, 9.0, false, &l.qty.to_string());
        pdf.text(390.0, y, 9.0, false, &usd(l.unit_price));
        pdf.text(480.0, y, 9.0, false, &usd(l.qty * l.unit_price));
        y -= 13.0;
    }
    y -= 10.0;
    let mut tot = |label: &str, v: i64, bold: bool, y: &mut f32| {
        pdf.text(390.0, *y, 9.0, bold, label);
        pdf.text(480.0, *y, 9.0, bold, &usd(v));
        *y -= 13.0;
    };
    tot("Subtotal", inv.subtotal(), false, &mut y);
    if inv.discount > 0 {
        tot("Discount", -inv.discount, false, &mut y);
    }
    tot("Sales tax", inv.tax, false, &mut y);
    tot("Total", inv.total(), true, &mut y);
    tot("Paid & credits", -(inv.total() - books.invoice_balance(inv)), false, &mut y);
    tot("Amount due", books.invoice_balance(inv), true, &mut y);
    if !inv.memo.is_empty() {
        pdf.text(36.0, y - 20.0, 9.0, false, &fit(&inv.memo, 100));
    }
    pdf.text(36.0, 60.0, 8.0, false, &format!("Payment terms: net {} days. Thank you for your business.", inv.due_date.days() - inv.issue_date.days()));
    pdf.to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::reports::Row;

    #[test]
    fn exports_produce_valid_shapes() {
        let mut r = Report { title: "T".into(), subtitle: "S".into(), columns: vec!["A".into(), "B".into()], ..Default::default() };
        r.rows.push(Row::new(vec![Cell::t("=cmd()"), Cell::Money(-12345)]));
        let csv = to_csv(&r);
        assert!(csv.contains("'=cmd()"));
        assert!(csv.contains("-123.45"));
        let x = to_excel_xml(&r);
        assert!(x.contains("ss:Type=\"Number\">-123.45"));
        let p = report_pdf(&r, "Co");
        assert!(p.starts_with(b"%PDF-1.4"));
        assert!(p.ends_with(b"%%EOF\n"));
    }
}
