//! Word documents: flowing text with real headings, lists, tables, links and pictures.

use super::escape;
use super::zip::Zip;
use crate::doc_model::{Align, Block, Family, Model, Span};
use feiye_core::{Color, Result};
use std::fmt::Write;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Page margin in points; small pages get smaller ones.
pub fn margin(width: f64) -> f64 {
    (width * 0.1).clamp(18.0, 56.7)
}

pub fn write(m: &Model, breaks: bool) -> Result<Vec<u8>> {
    let (w, h) = m.pages.first().map_or((612.0, 792.0), |p| (p.width, p.height));
    // Word accepts pages between 0.1 and 22 inches.
    let (w, h) = (w.clamp(72.0, 1584.0), h.clamp(72.0, 1584.0));
    let edge = margin(w);
    let mut b = Body { m, xml: String::new(), links: vec![], area: (w - 2.0 * edge, h - 2.0 * edge), pictures: 0 };
    for (i, page) in m.pages.iter().enumerate() {
        let mut new_page = i > 0 && breaks;
        for block in &page.blocks {
            b.block(block, new_page);
            new_page = false;
        }
        if new_page {
            b.xml.push_str("<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>");
        }
    }
    let t = |v: f64| (v * 20.0).round() as i64;
    let document = format!(
        "{XML}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"{REL}\" \
         xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
         xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{}<w:sectPr>\
         <w:pgSz w:w=\"{}\" w:h=\"{}\"{}/><w:pgMar w:top=\"{e}\" w:right=\"{e}\" w:bottom=\"{e}\" w:left=\"{e}\" \
         w:header=\"360\" w:footer=\"360\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>",
        b.xml,
        t(w),
        t(h),
        if w > h { " w:orient=\"landscape\"" } else { "" },
        e = t(edge)
    );

    let mut rels = format!(
        "{XML}<Relationships xmlns=\"{PACKAGE}/relationships\">\
         <Relationship Id=\"rS\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rN\" Type=\"{REL}/numbering\" Target=\"numbering.xml\"/>"
    );
    for (i, p) in m.pictures.iter().enumerate() {
        let _ = write!(rels, "<Relationship Id=\"rI{i}\" Type=\"{REL}/image\" Target=\"media/image{i}.{}\"/>", p.ext);
    }
    for (i, url) in b.links.iter().enumerate() {
        let _ = write!(
            rels,
            "<Relationship Id=\"rL{i}\" Type=\"{REL}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
            escape(url)
        );
    }
    rels.push_str("</Relationships>");

    let mut zip = Zip::default();
    let main = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    zip.add(
        "[Content_Types].xml",
        format!(
            "{XML}<Types xmlns=\"{PACKAGE}/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
             <Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\
             <Override PartName=\"/word/document.xml\" ContentType=\"{main}.document.main+xml\"/>\
             <Override PartName=\"/word/styles.xml\" ContentType=\"{main}.styles+xml\"/>\
             <Override PartName=\"/word/numbering.xml\" ContentType=\"{main}.numbering+xml\"/>\
             <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
             </Types>"
        )
        .as_bytes(),
    )?;
    zip.add(
        "_rels/.rels",
        format!(
            "{XML}<Relationships xmlns=\"{PACKAGE}/relationships\">\
             <Relationship Id=\"r1\" Type=\"{REL}/officeDocument\" Target=\"word/document.xml\"/>\
             <Relationship Id=\"r2\" Type=\"{PACKAGE}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
             </Relationships>"
        )
        .as_bytes(),
    )?;
    zip.add(
        "docProps/core.xml",
        format!(
            "{XML}<cp:coreProperties xmlns:cp=\"{PACKAGE}/metadata/core-properties\" \
             xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>",
            escape(&m.title)
        )
        .as_bytes(),
    )?;
    zip.add("word/document.xml", document.as_bytes())?;
    zip.add("word/_rels/document.xml.rels", rels.as_bytes())?;
    zip.add("word/styles.xml", styles(m).as_bytes())?;
    zip.add("word/numbering.xml", numbering().as_bytes())?;
    for (i, p) in m.pictures.iter().enumerate() {
        zip.add(&format!("word/media/image{i}.{}", p.ext), &p.data)?;
    }
    Ok(zip.finish())
}

fn half_points(size: f64) -> i64 {
    ((size * 2.0).round() as i64).clamp(2, 3276)
}

fn styles(m: &Model) -> String {
    let body = half_points(m.body_size);
    let mut o = format!(
        "{XML}<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:docDefaults>\
         <w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Arial\" w:hAnsi=\"Arial\" w:cs=\"Arial\"/><w:sz w:val=\"{body}\"/>\
         <w:szCs w:val=\"{body}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\"/></w:pPr>\
         </w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>"
    );
    for n in 1..=6 {
        let _ = write!(
            o,
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:basedOn w:val=\"Normal\"/>\
             <w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before=\"200\" w:after=\"100\"/>\
             <w:outlineLvl w:val=\"{}\"/></w:pPr></w:style>",
            n - 1
        );
    }
    o.push_str(
        "<w:style w:type=\"paragraph\" w:styleId=\"ListBullet\"><w:name w:val=\"List Bullet\"/><w:basedOn w:val=\"Normal\"/>\
         <w:pPr><w:numPr><w:numId w:val=\"1\"/></w:numPr></w:pPr></w:style></w:styles>",
    );
    o
}

fn numbering() -> String {
    format!(
        "{XML}<w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         <w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/>\
         <w:numFmt w:val=\"bullet\"/><w:pStyle w:val=\"ListBullet\"/><w:lvlText w:val=\"•\"/><w:lvlJc w:val=\"left\"/>\
         <w:pPr><w:ind w:left=\"360\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num></w:numbering>"
    )
}

struct Body<'a> {
    m: &'a Model,
    xml: String,
    links: Vec<String>,
    /// Space between the margins, in points.
    area: (f64, f64),
    pictures: usize,
}

impl Body<'_> {
    fn block(&mut self, b: &Block, new_page: bool) {
        let page = if new_page { "<w:pageBreakBefore/>" } else { "" };
        match b {
            Block::Paragraph(p) => {
                self.xml.push_str("<w:p><w:pPr>");
                if let Some(n) = p.heading {
                    let _ = write!(self.xml, "<w:pStyle w:val=\"Heading{n}\"/>");
                } else if p.bullet {
                    self.xml.push_str("<w:pStyle w:val=\"ListBullet\"/>");
                }
                self.xml.push_str(page);
                self.xml.push_str(match p.align {
                    Align::Left => "",
                    Align::Center => "<w:jc w:val=\"center\"/>",
                    Align::Right => "<w:jc w:val=\"right\"/>",
                });
                self.xml.push_str("</w:pPr>");
                self.spans(&p.spans);
                self.xml.push_str("</w:p>");
            }
            Block::Table(rows, _) => {
                if new_page {
                    let _ = write!(self.xml, "<w:p><w:pPr>{page}<w:spacing w:after=\"0\"/></w:pPr></w:p>");
                }
                let columns = rows.first().map_or(1, Vec::len).max(1);
                let width = (self.area.0 * 20.0 / columns as f64) as i64;
                self.xml.push_str("<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders>");
                for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                    let _ =
                        write!(self.xml, "<w:{side} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFBFBF\"/>");
                }
                self.xml.push_str("</w:tblBorders></w:tblPr><w:tblGrid>");
                self.xml.push_str(&format!("<w:gridCol w:w=\"{width}\"/>").repeat(columns));
                self.xml.push_str("</w:tblGrid>");
                for r in rows {
                    self.xml.push_str("<w:tr>");
                    for c in r {
                        let _ = write!(
                            self.xml,
                            "<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr><w:p><w:pPr><w:spacing w:after=\"0\"/></w:pPr>"
                        );
                        self.spans(c);
                        self.xml.push_str("</w:p></w:tc>");
                    }
                    self.xml.push_str("</w:tr>");
                }
                // Word joins tables that touch, and a cell or body may not end with one.
                self.xml.push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"0\"/></w:pPr></w:p>");
            }
            Block::Picture { index, width, height, .. } => {
                let k = (self.area.0 / width).min(self.area.1 * 0.95 / height).min(1.0);
                let emu = |v: f64| ((v * k * 12700.0) as i64).max(1);
                self.pictures += 1;
                let (n, cx, cy) = (self.pictures, emu(*width), emu(*height));
                let ext = self.m.pictures[*index].ext;
                let _ = write!(
                    self.xml,
                    "<w:p><w:pPr>{page}</w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
                     <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\"/><a:graphic>\
                     <a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr>\
                     <pic:cNvPr id=\"{n}\" name=\"image{index}.{ext}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>\
                     <a:blip r:embed=\"rI{index}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm>\
                     <a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/>\
                     </a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
                );
            }
        }
    }

    fn spans(&mut self, spans: &[Span]) {
        for s in spans {
            let st = &s.style;
            if let Some(url) = &st.link {
                let i = self.links.iter().position(|l| l == url).unwrap_or_else(|| {
                    self.links.push(url.clone());
                    self.links.len() - 1
                });
                let _ = write!(self.xml, "<w:hyperlink r:id=\"rL{i}\">");
            }
            self.xml.push_str("<w:r><w:rPr>");
            // Arial is the document default.
            if st.family != Family::Sans {
                let f = st.family.names().0;
                let _ = write!(self.xml, "<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>");
            }
            self.xml.push_str(if st.bold { "<w:b/>" } else { "" });
            self.xml.push_str(if st.italic { "<w:i/>" } else { "" });
            if st.color != Color::BLACK {
                let _ = write!(self.xml, "<w:color w:val=\"{:02X}{:02X}{:02X}\"/>", st.color.r, st.color.g, st.color.b);
            }
            let size = half_points(st.size);
            if size != half_points(self.m.body_size) {
                let _ = write!(self.xml, "<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/>");
            }
            self.xml.push_str("</w:rPr>");
            for (i, part) in s.text.split('\t').enumerate() {
                if i > 0 {
                    self.xml.push_str("<w:tab/>");
                }
                if !part.is_empty() {
                    let _ = write!(self.xml, "<w:t xml:space=\"preserve\">{}</w:t>", escape(part));
                }
            }
            self.xml.push_str("</w:r>");
            if st.link.is_some() {
                self.xml.push_str("</w:hyperlink>");
            }
        }
    }
}
