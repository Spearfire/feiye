use atlas_engine::text;

pub struct About {
    pub title: String,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub creator: Option<String>,
    pub producer: String,
    pub created: String,
    pub modified: String,
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// `press` is the name of this very file, which PDF/X asks for.
pub fn packet(a: &About, press: Option<&str>) -> Vec<u8> {
    let mut o = String::from(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n<rdf:Description rdf:about=\"\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
         xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" \
         xmlns:pdfxid=\"http://www.npes.org/pdfx/ns/id/\" xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\">\n",
    );
    match press {
        None => o += "<pdfaid:part>2</pdfaid:part>\n<pdfaid:conformance>B</pdfaid:conformance>\n",
        Some(id) => {
            o += &format!(
                "<pdfxid:GTS_PDFXVersion>PDF/X-4</pdfxid:GTS_PDFXVersion>\n<xmpMM:DocumentID>{id}</xmpMM:DocumentID>\n\
                 <xmpMM:VersionID>1</xmpMM:VersionID>\n<xmpMM:RenditionClass>default</xmpMM:RenditionClass>\n\
                 <pdf:Trapped>False</pdf:Trapped>\n<xmp:MetadataDate>{}</xmp:MetadataDate>\n",
                text::date_to_iso(&a.modified)
            )
        }
    }
    let alt = |tag: &str, v: &str| {
        format!("<dc:{tag}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:{tag}>\n", escape(v))
    };
    o += "<dc:format>application/pdf</dc:format>\n";
    o += &alt("title", &a.title);
    if let Some(v) = &a.subject {
        o += &alt("description", v);
    }
    if let Some(v) = &a.author {
        o += &format!("<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n", escape(v));
    }
    if let Some(v) = &a.keywords {
        o += &format!("<pdf:Keywords>{}</pdf:Keywords>\n", escape(v));
    }
    if let Some(v) = &a.creator {
        o += &format!("<xmp:CreatorTool>{}</xmp:CreatorTool>\n", escape(v));
    }
    o += &format!(
        "<pdf:Producer>{}</pdf:Producer>\n<xmp:CreateDate>{}</xmp:CreateDate>\n<xmp:ModifyDate>{}</xmp:ModifyDate>\n",
        escape(&a.producer),
        text::date_to_iso(&a.created),
        text::date_to_iso(&a.modified)
    );
    o += "</rdf:Description>\n</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>";
    o.into_bytes()
}
