use crate::{overlap, tidy, Area, Suspect, Why};
use apollo_engine::PageText;
use core_engine::Rect;
use regex::Regex;
use std::net::Ipv4Addr;
use std::sync::OnceLock;

/// What a reader should know before following a link, given the words it lies on. None if it leads where it says.
pub fn disguise(says: &str, url: &str) -> Option<String> {
    let to = Address::of(url)?;
    if let Some(shown) = named(says).filter(|s| !same_site(s, &to.host)) {
        return Some(format!("The page says {shown}, but this link goes to {}.", to.host));
    }
    if to.mail {
        return None;
    }
    if to.user {
        return Some(format!("This address is written to look like another one. It really goes to {}.", to.host));
    }
    if to.host.starts_with('[') || to.host.parse::<Ipv4Addr>().is_ok() || to.host.chars().all(|c| c.is_ascii_digit()) {
        return Some("This link goes to a bare number instead of a named website.".into());
    }
    if !to.host.is_ascii() || to.host.split('.').any(|part| part.starts_with("xn--")) {
        return Some("The name of this website uses special letters, which can look just like ordinary ones.".into());
    }
    None
}

struct Address {
    host: String,
    user: bool,
    mail: bool,
}
impl Address {
    fn of(url: &str) -> Option<Address> {
        let (scheme, rest) = url.trim().split_once(':')?;
        if scheme.eq_ignore_ascii_case("mailto") {
            let to = rest.split('?').next()?;
            let host = to.rsplit_once('@')?.1.to_lowercase();
            return Some(Address { host, user: false, mail: true });
        }
        let authority = rest.strip_prefix("//")?.split(['/', '?', '#', '\\']).next()?;
        let (user, host) = authority.rsplit_once('@').map_or((false, authority), |(_, h)| (true, h));
        let port = host.rfind(':').filter(|i| host[i + 1..].bytes().all(|b| b.is_ascii_digit()));
        let host = host[..port.unwrap_or(host.len())].trim_end_matches('.').to_lowercase();
        (!host.is_empty()).then_some(Address { host, user, mail: false })
    }
}

/// The website that the words name, if they are an address and nothing else.
fn named(says: &str) -> Option<String> {
    static ADDRESS: OnceLock<Regex> = OnceLock::new();
    let rule = r"(?i)^(https?://|www\.)?(?:[^\s/@]+@)?((?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+([a-z]{2,}))(?::\d+)?(?:[/?#].*)?$";
    // A long address is broken into lines anywhere.
    let whole: String = says.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    let words = says.split_whitespace().count();
    let found = ADDRESS.get_or_init(|| Regex::new(rule).expect("the rule is fixed")).captures(whole.trim_end_matches(['.', ',', ';', ')']))?;
    let sure = found.get(1).is_some() || whole.contains('@');
    // Without a sign that it is an address, a name like report.pdf or a sentence would pass for one.
    const FILES: [&str; 20] = [
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "zip", "png", "jpg", "jpeg", "gif", "svg", "html", "htm", "md", "exe", "dwg",
    ];
    let website = words == 1 && !FILES.contains(&found[3].to_lowercase().as_str());
    (sure || website).then(|| found[2].to_lowercase())
}

fn same_site(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_start_matches("www."), b.trim_start_matches("www."));
    a == b || a.ends_with(&format!(".{b}")) || b.ends_with(&format!(".{a}"))
}

/// The letters that a link lies on, as positions in the text of its page.
fn under(text: &PageText, r: &Rect) -> Vec<usize> {
    let area: Area = [r.x0, r.y0, r.x1, r.y1];
    let on = |i: &usize| {
        let b = text.boxes[*i].map(f64::from);
        let (x, y) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        !text.chars[*i].is_whitespace() && overlap(&[x, y, x + 0.01, y + 0.01], &area)
    };
    (0..text.chars.len()).filter(on).collect()
}

pub fn words_under(text: &PageText, r: &Rect) -> String {
    let mut out = String::new();
    let mut next = 0;
    for i in under(text, r) {
        if i != next {
            out.push(' ');
        }
        out.push(text.chars[i]);
        next = i + 1;
    }
    tidy(&out)
}

pub fn check(page: usize, text: &PageText, links: &[(Rect, String)]) -> Vec<Suspect> {
    let one = |(rect, url): &(Rect, String)| {
        let says = words_under(text, rect);
        disguise(&says, url)?;
        let on = under(text, rect);
        let (start, end) = on.first().zip(on.last()).map_or((0, 0), |(a, b)| (*a, b + 1));
        Some(Suspect { page: Some(page), start, end, rects: vec![*rect], why: Why::Link, text: url.clone(), shows: Some(says).filter(|s| !s.is_empty()), instruction: false })
    };
    links.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_that_lie_are_told_from_honest_ones() {
        for (says, url) in [
            ("www.mybank.com", "https://mybank.com.evil.example/login"),
            ("https://mybank.com/\nlogin", "http://evil.example"),
            ("mybank.com", "https://evil.example/mybank.com"),
            ("help@mybank.com", "mailto:help@evil.example"),
            ("Click here", "https://mybank.com@evil.example/"),
            ("Click here", "http://192.168.7.9/x"),
            ("Click here", "http://3232237321/"),
            ("Click here", "https://xn--mybnk-3ve.com/"),
            ("Click here", "https://myb\u{430}nk.com/"),
        ] {
            assert!(disguise(says, url).is_some(), "{says} {url}");
        }
        for (says, url) in [
            ("www.mybank.com", "https://mybank.com/"),
            ("mybank.com/help.", "https://help.mybank.com:8443/a@b?c=d"),
            ("Click here", "https://evil.example/"),
            ("report.pdf", "https://files.example/x"),
            ("See e.g. the notes", "https://files.example/x"),
            ("Write to us", "mailto:help@mybank.com?subject=a@b"),
            ("help@mybank.com", "mailto:help@mybank.com"),
            ("", "https://example.com"),
        ] {
            assert_eq!(disguise(says, url), None, "{says} {url}");
        }
    }
}
