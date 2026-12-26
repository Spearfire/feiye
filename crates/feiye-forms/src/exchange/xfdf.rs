//! XFDF (ISO 19444-1): dotted names become nested elements.

use super::{nest, Entry, Tree};
use crate::model::FieldValue;
use feiye_core::{Error, Result};

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(c),
            // Not allowed in XML in any form.
            c if (c as u32) < 32 || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

pub fn write(entries: &[Entry], source: &str) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n",
    );
    if !source.is_empty() {
        out += &format!("<f href=\"{}\"/>\n", escape(source));
    }
    out += "<fields>\n";
    fn go(level: &[(&str, Tree)], out: &mut String) {
        for (name, t) in level {
            *out += &format!("<field name=\"{}\">", escape(name));
            match t {
                Tree::Group(g) => {
                    out.push('\n');
                    go(g, out);
                }
                Tree::Leaf(e) => match (&e.value, e.button) {
                    (FieldValue::Null, true) => *out += "<value>Off</value>",
                    (v, _) => v.parts().iter().for_each(|p| *out += &format!("<value>{}</value>", escape(p))),
                },
            }
            *out += "</field>\n";
        }
    }
    go(&nest(entries), &mut out);
    out + "</fields>\n</xfdf>\n"
}

pub fn read(text: &str) -> Result<Vec<(String, FieldValue)>> {
    let bad = |e: &dyn std::fmt::Display| Error::Invalid(format!("This is not a valid XFDF file: {e}."));
    let doc = roxmltree::Document::parse(text).map_err(|e| bad(&e))?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("xfdf") {
        return Err(bad(&"it is some other kind of XML"));
    }
    let mut out = vec![];
    // An explicit stack: the nesting depth is up to the file.
    let mut stack: Vec<(roxmltree::Node, String)> =
        root.children().filter(|n| n.has_tag_name_local("fields")).map(|n| (n, String::new())).collect();
    while let Some((node, prefix)) = stack.pop() {
        for f in node.children().filter(|n| n.has_tag_name_local("field")) {
            let part = f.attribute("name").unwrap_or("");
            let name = if prefix.is_empty() { part.to_string() } else { format!("{prefix}.{part}") };
            if name.len() > 4096 {
                continue;
            }
            let texts = |n: roxmltree::Node| -> String {
                n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect()
            };
            let mut values: Vec<String> = f.children().filter(|n| n.has_tag_name_local("value")).map(texts).collect();
            match values.len() {
                0 => {}
                1 => out.push((name.clone(), FieldValue::One(values.remove(0)))),
                _ => out.push((name.clone(), FieldValue::Many(values))),
            }
            stack.push((f, name));
        }
    }
    Ok(out)
}

trait LocalName {
    /// Files with and without the XFDF namespace are both common.
    fn has_tag_name_local(&self, name: &str) -> bool;
}
impl LocalName for roxmltree::Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}
