//! Printing through CUPS' command line tools (Linux, macOS, BSD).

use super::*;
use feiye_core::Error;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

/// Typical unprintable edge; `lpoptions` does not report the real one.
const EDGE: f64 = 12.0;

pub struct Cups;

fn run(tool: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(tool).args(args).env("LC_ALL", "C").stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Printer names reach a command line, so a leading dash must not turn into an option.
fn checked(printer: &str) -> Result<&str> {
    if printer.is_empty() || printer.starts_with('-') || printer.contains(char::is_whitespace) {
        return Err(Error::NotFound(format!("There is no printer called \"{printer}\".")));
    }
    Ok(printer)
}

fn parse_printers(status: &str, default: &str) -> Vec<Printer> {
    let default = default.rsplit(':').next().unwrap_or("").trim();
    let mut list: Vec<Printer> = Vec::new();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("printer ") {
            let name = rest.split_whitespace().next().unwrap_or("");
            let status = if rest.contains("disabled") {
                "Paused"
            } else if rest.contains("now printing") {
                "Printing"
            } else {
                "Ready"
            };
            list.push(Printer {
                id: name.into(),
                name: name.replace('_', " "),
                default: name == default,
                status: status.into(),
                location: String::new(),
            });
        } else if let (Some(l), Some(p)) = (line.trim().strip_prefix("Location:"), list.last_mut()) {
            p.location = l.trim().into();
        }
    }
    list
}

/// `PageSize/Media Size: A4 *Letter` lines: option, choices, default choice.
fn parse_options(text: &str) -> Vec<(String, Vec<String>, Option<String>)> {
    text.lines()
        .filter_map(|l| {
            let (key, values) = l.split_once(':')?;
            let key = key.split('/').next()?.trim().to_string();
            let default = values.split_whitespace().find_map(|v| v.strip_prefix('*')).map(str::to_string);
            Some((key, values.split_whitespace().map(|v| v.trim_start_matches('*').to_string()).collect(), default))
        })
        .collect()
}

impl PrintBackend for Cups {
    fn printers(&self) -> Result<Vec<Printer>> {
        let status = run("lpstat", &["-l", "-p"]).unwrap_or_default();
        Ok(parse_printers(&status, &run("lpstat", &["-d"]).unwrap_or_default()))
    }

    fn capabilities(&self, printer: &str, _driver: Option<&[u8]>) -> Result<Capabilities> {
        let options = parse_options(&run("lpoptions", &["-p", checked(printer)?, "-l"]).unwrap_or_default());
        let find = |names: &[&str]| options.iter().find(|o| names.contains(&o.0.as_str()));
        let all = papers::standard(EDGE);
        let size = find(&["PageSize", "media"]);
        let mut offered: Vec<Paper> = match size {
            Some((_, choices, _)) => all.iter().filter(|p| choices.contains(&p.id)).cloned().collect(),
            None => vec![],
        };
        if offered.is_empty() {
            offered = all;
        }
        let wanted = size.and_then(|s| s.2.clone()).filter(|d| offered.iter().any(|p| p.id == *d));
        let bins = find(&["InputSlot", "MediaSource"]);
        Ok(Capabilities {
            default_paper: wanted.unwrap_or_else(|| offered[0].id.clone()),
            papers: offered,
            bins: bins.map_or(vec![], |b| b.1.iter().map(|n| Bin { id: n.clone(), name: n.clone() }).collect()),
            duplex: find(&["Duplex", "sides"]).is_some_and(|d| d.1.iter().any(|c| c != "None" && c != "one-sided")),
            color: find(&["ColorModel", "print-color-mode"]).is_none_or(|c| c.1.iter().any(|v| v != "Gray" && v != "monochrome")),
            collate: true,
            max_copies: MAX_COPIES,
            dpis: vec![150, 300, 600, 1200],
            default_dpi: 300,
        })
    }

    fn margins(&self, _printer: &str, _media: &Media, _driver: Option<&[u8]>) -> Result<Margins> {
        Ok([EDGE; 4])
    }

    fn properties(&self, _: &str, _: Option<isize>, _: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
        Err(Error::Unsupported("Printer drivers have no settings window on this system.".into()))
    }

    fn print(&self, t: &Ticket, source: &dyn PrintSource, cancel: &AtomicBool) -> Result<()> {
        let printer = checked(&t.printer)?;
        let pdf = source.document()?;
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let mut lp = Command::new("lp");
        lp.args(["-s", "-d", printer, "-n", &t.copies.clamp(1, MAX_COPIES).to_string(), "-t", &t.job_name]);
        for o in options(t, &source.media(0)) {
            lp.args(["-o", &o]);
        }
        let mut child = lp
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| Error::Unsupported("Printing needs CUPS (the \"lp\" command).".into()))?;
        // A refused job closes the pipe early; the reason is in stderr, not in this error.
        let _ = child.stdin.take().map(|mut s| s.write_all(&pdf));
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(Error::Print(String::from_utf8_lossy(&out.stderr).trim().to_string()));
        }
        source.progress(source.sides(), source.sides())
    }
}

/// The PDF already has the final layout, so CUPS must not scale it again.
fn options(t: &Ticket, first: &Media) -> Vec<String> {
    let mut o = vec!["print-scaling=none".to_string()];
    o.push(match &first.paper {
        Some(id) => format!("media={id}"),
        None => format!("media=Custom.{:.0}x{:.0}", first.width, first.height),
    });
    let duplex = match t.duplex {
        Duplex::Off => "one-sided",
        Duplex::Long => "two-sided-long-edge",
        Duplex::Short => "two-sided-short-edge",
    };
    o.push(format!("sides={duplex}"));
    o.push(format!("collate={}", t.collate));
    if !t.color {
        o.push("print-color-mode=monochrome".into());
    }
    if let Some(b) = &t.bin {
        o.push(format!("InputSlot={b}"));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cups_output() {
        let p = parse_printers(
            "printer Office_Laser is idle.  enabled since Mon\n\tDescription: x\n\tLocation: 2nd floor\nprinter Old disabled since\n",
            "system default destination: Office_Laser\n",
        );
        assert_eq!((p[0].id.as_str(), p[0].name.as_str(), p[0].default), ("Office_Laser", "Office Laser", true));
        assert_eq!((p[0].location.as_str(), p[1].status.as_str()), ("2nd floor", "Paused"));
        let o = parse_options("PageSize/Media Size: A4 *Letter\nDuplex/2-Sided: *None DuplexNoTumble\n");
        assert_eq!(o[0], ("PageSize".into(), vec!["A4".into(), "Letter".into()], Some("Letter".into())));
        assert!(checked("-o raw").is_err());
    }
}
