use std::path::Path;

const RANGES: usize = 3;
const DETAIL: usize = 60;

/// "Page 2", "Pages 2-4, 7", "12 Pages" when they are too scattered to list, or "All Pages".
pub fn pages(list: &[usize], total: usize) -> String {
    let mut list = list.to_vec();
    list.sort_unstable();
    list.dedup();
    if let [one] = list[..] {
        return format!("Page {}", one + 1);
    }
    if list.len() == total {
        return "All Pages".into();
    }
    let ranges: Vec<String> = list
        .chunk_by(|a, b| a + 1 == *b)
        .map(|r| if let [one] = r { (one + 1).to_string() } else { format!("{}-{}", r[0] + 1, r[r.len() - 1] + 1) })
        .collect();
    if ranges.len() > RANGES { format!("{} Pages", list.len()) } else { format!("Pages {}", ranges.join(", ")) }
}

pub fn on(what: &str, list: &[usize]) -> String {
    if list.is_empty() { what.into() } else { format!("{what} on {}", pages(list, 0)) }
}

/// Adds what was typed, measured or chosen, on one line.
pub fn with(label: String, detail: &str) -> String {
    let detail = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    if detail.is_empty() {
        return label;
    }
    let short: String = detail.chars().take(DETAIL).collect();
    if short.len() < detail.len() { format!("{label}: {short}…") } else { format!("{label}: {short}") }
}

pub fn counted(n: usize, one: &str) -> String {
    if n == 1 { one.into() } else { format!("{n} {one}s") }
}

pub fn file(p: &Path) -> String {
    p.file_name().map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_named_as_shortly_as_they_can_be() {
        assert_eq!(pages(&[1], 6), "Page 2");
        assert_eq!(pages(&[0], 1), "Page 1");
        assert_eq!(pages(&[3, 1, 2, 6, 6], 9), "Pages 2-4, 7");
        assert_eq!(pages(&[0, 1, 2], 3), "All Pages");
        assert_eq!(pages(&[0, 2, 4, 6], 9), "4 Pages");
        assert_eq!((on("Add Line", &[4]), on("Add Line", &[])), ("Add Line on Page 5".into(), "Add Line".into()));
        assert_eq!((with("Add Note".into(), " a \n b "), with("Add Note".into(), " ")), ("Add Note: a b".into(), "Add Note".into()));
        assert_eq!(with("x".into(), &"é".repeat(61)), format!("x: {}…", "é".repeat(60)));
        assert_eq!((counted(1, "Link"), counted(3, "Link")), ("Link".into(), "3 Links".into()));
    }
}
