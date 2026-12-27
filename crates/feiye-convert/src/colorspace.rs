//! PDF colour spaces evaluated to sRGB, for exports that describe colours themselves.

use lopdf::{Dictionary, Document, Object, Stream};
use feiye_core::Color;
use feiye_doc::structure as st;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub enum Space {
    Gray,
    Rgb,
    Cmyk,
    Lab {
        range: [f64; 4],
    },
    Indexed {
        base: Rc<Space>,
        table: Rc<Vec<u8>>,
    },
    /// Separation and DeviceN: `n` inks mapped onto another space.
    Tint {
        n: usize,
        alternate: Rc<Space>,
        map: Rc<Function>,
    },
    Pattern,
    Unknown,
}

impl Space {
    pub fn parse(doc: &Document, res: &Dictionary, o: &Object, depth: u32) -> Space {
        let o = st::resolve(doc, o);
        if depth > 8 {
            return Space::Unknown;
        }
        let next = |o: Option<&Object>| o.map_or(Space::Unknown, |o| Space::parse(doc, res, o, depth + 1));
        match o {
            Object::Name(n) => match n.as_slice() {
                b"DeviceGray" | b"G" | b"CalGray" => Space::Gray,
                b"DeviceRGB" | b"RGB" | b"CalRGB" => Space::Rgb,
                b"DeviceCMYK" | b"CMYK" => Space::Cmyk,
                b"Pattern" => Space::Pattern,
                name => next(st::dict(doc, res, "ColorSpace").and_then(|d| d.get(name).ok())),
            },
            Object::Array(a) => {
                let kind = a.first().and_then(|o| st::resolve(doc, o).as_name().ok()).unwrap_or_default();
                let arg = |i: usize| a.get(i).map(|o| st::resolve(doc, o));
                match kind {
                    b"DeviceGray" | b"G" | b"CalGray" => Space::Gray,
                    b"DeviceRGB" | b"RGB" | b"CalRGB" => Space::Rgb,
                    b"DeviceCMYK" | b"CMYK" => Space::Cmyk,
                    b"Pattern" => Space::Pattern,
                    b"ICCBased" => match arg(1).and_then(st::as_dict).and_then(|d| st::int(doc, d, "N")) {
                        Some(1) => Space::Gray,
                        Some(3) => Space::Rgb,
                        Some(4) => Space::Cmyk,
                        _ => Space::Unknown,
                    },
                    b"Lab" => {
                        let d = arg(1).and_then(st::as_dict);
                        let list =
                            |k| d.and_then(|d| st::get(doc, d, k)).map(|o| st::numbers(doc, o)).unwrap_or_default();
                        Space::Lab { range: list("Range").try_into().unwrap_or([-100.0, 100.0, -100.0, 100.0]) }
                    }
                    b"Indexed" | b"I" => {
                        let table = match arg(3) {
                            Some(Object::String(s, _)) => s.clone(),
                            Some(Object::Stream(s)) => s.get_plain_content_with_limit(1 << 20).unwrap_or_default(),
                            _ => vec![],
                        };
                        Space::Indexed { base: Rc::new(next(a.get(1))), table: Rc::new(table) }
                    }
                    b"Separation" | b"DeviceN" => {
                        let n = match arg(1) {
                            Some(Object::Array(names)) => names.len(),
                            _ => 1,
                        };
                        match arg(3).and_then(|f| Function::parse(doc, f, 0)) {
                            Some(f) => Space::Tint { n, alternate: Rc::new(next(a.get(2))), map: Rc::new(f) },
                            None => Space::Unknown,
                        }
                    }
                    _ => Space::Unknown,
                }
            }
            _ => Space::Unknown,
        }
    }

    pub fn initial(&self) -> Option<Color> {
        match self {
            Space::Gray | Space::Rgb | Space::Cmyk => Some(Color::BLACK),
            Space::Lab { .. } => self.rgb(&[0.0, 0.0, 0.0]),
            Space::Indexed { .. } => self.rgb(&[0.0]),
            Space::Tint { n, .. } => self.rgb(&vec![1.0; *n]),
            Space::Pattern | Space::Unknown => None,
        }
    }

    pub fn rgb(&self, v: &[f64]) -> Option<Color> {
        let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        match (self, v) {
            (Space::Gray, [g, ..]) => Some(Color { r: b(*g), g: b(*g), b: b(*g) }),
            (Space::Rgb, [r, g, bl, ..]) => Some(Color { r: b(*r), g: b(*g), b: b(*bl) }),
            (Space::Cmyk, [c, m, y, k, ..]) => Some(cmyk(*c, *m, *y, *k)),
            (Space::Lab { range }, [l, a, bb, ..]) => {
                Some(lab(*l, a.clamp(range[0], range[1]), bb.clamp(range[2], range[3])))
            }
            (Space::Indexed { base, table }, [i, ..]) => {
                let n = base.components()?;
                let at = i.max(0.0) as usize * n;
                let raw = table.get(at..at + n)?;
                let v: Vec<f64> = match &**base {
                    Space::Lab { range: r } => {
                        let s = |b: u8, lo: f64, hi: f64| lo + b as f64 / 255.0 * (hi - lo);
                        vec![s(raw[0], 0.0, 100.0), s(raw[1], r[0], r[1]), s(raw[2], r[2], r[3])]
                    }
                    _ => raw.iter().map(|&b| b as f64 / 255.0).collect(),
                };
                base.rgb(&v)
            }
            (Space::Tint { n, alternate, map }, v) if v.len() >= *n => alternate.rgb(&map.eval(&v[..*n])?),
            _ => None,
        }
    }

    pub fn components(&self) -> Option<usize> {
        match self {
            Space::Gray | Space::Indexed { .. } => Some(1),
            Space::Rgb | Space::Lab { .. } => Some(3),
            Space::Cmyk => Some(4),
            Space::Tint { n, .. } => Some(*n),
            Space::Pattern | Space::Unknown => None,
        }
    }
}

/// Polynomial fit of a common offset-press profile; plain `1 - c - k` looks neon.
pub fn cmyk(c: f64, m: f64, y: f64, k: f64) -> Color {
    let [c, m, y, k] = [c, m, y, k].map(|v| v.clamp(0.0, 1.0));
    let r = 255.0
        + c * (-4.387332384609988 * c + 54.48615194189176 * m + 18.82290502165302 * y + 212.25662451639585 * k
            - 285.2331026137004)
        + m * (1.7149763477362134 * m - 5.6096736904047315 * y - 17.873870861415444 * k - 5.497006427196366)
        + y * (-2.5217340131683033 * y - 21.248923337353073 * k + 17.5119270841813)
        + k * (-21.86122147463605 * k - 189.48180835922747);
    let g = 255.0
        + c * (8.841041422036149 * c + 60.118027045597366 * m + 6.871425592049007 * y + 31.159100130055922 * k
            - 79.2970844816548)
        + m * (-15.310361306967817 * m + 17.575251261109482 * y + 131.35250912493976 * k - 190.9453302588951)
        + y * (4.444339102852739 * y + 9.8632861493405 * k - 24.86741582555878)
        + k * (-20.737325471181034 * k - 187.80453709719578);
    let b = 255.0
        + c * (0.8842522430003296 * c + 8.078677503112928 * m + 30.89978309703729 * y
            - 0.23883238689178934 * k
            - 14.183576799673286)
        + m * (10.49593273432072 * m + 63.02378494754052 * y + 50.606957656360734 * k - 112.23884253719248)
        + y * (0.03296041114873217 * y + 115.60384449646641 * k - 193.58209356861505)
        + k * (-22.33816807309886 * k - 180.12613974708367);
    let q = |v: f64| v.clamp(0.0, 255.0).round() as u8;
    Color { r: q(r), g: q(g), b: q(b) }
}

fn lab(l: f64, a: f64, b: f64) -> Color {
    let m = (l + 16.0) / 116.0;
    let g = |x: f64| if x >= 6.0 / 29.0 { x * x * x } else { 108.0 / 841.0 * (x - 4.0 / 29.0) };
    // Lab is relative to its white point, so scaling by the sRGB white adapts it.
    let (x, y, z) = (0.9505 * g(m + a / 500.0), g(m), 1.089 * g(m - b / 200.0));
    let enc = |v: f64| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    Color {
        r: enc(3.2406 * x - 1.5372 * y - 0.4986 * z),
        g: enc(-0.9689 * x + 1.8758 * y + 0.0415 * z),
        b: enc(0.0557 * x - 0.2040 * y + 1.0570 * z),
    }
}

/// PDF functions of all four types.
#[derive(Debug)]
pub enum Function {
    Sampled {
        domain: Vec<f64>,
        range: Vec<f64>,
        encode: Vec<f64>,
        decode: Vec<f64>,
        size: Vec<usize>,
        samples: Vec<f64>,
    },
    Power {
        domain: Vec<f64>,
        c0: Vec<f64>,
        c1: Vec<f64>,
        n: f64,
    },
    Stitched {
        domain: Vec<f64>,
        parts: Vec<Function>,
        bounds: Vec<f64>,
        encode: Vec<f64>,
    },
    /// A small PostScript program.
    Program {
        domain: Vec<f64>,
        range: Vec<f64>,
        code: Vec<Step>,
    },
}

impl Function {
    pub fn parse(doc: &Document, o: &Object, depth: u32) -> Option<Function> {
        let o = st::resolve(doc, o);
        let d = st::as_dict(o)?;
        let list = |k: &str| st::get(doc, d, k).map(|o| st::numbers(doc, o));
        let domain = list("Domain").filter(|v| v.len() >= 2)?;
        match st::int(doc, d, "FunctionType")? {
            0 => Self::sampled(doc, o.as_stream().ok()?, domain),
            2 => Some(Function::Power {
                domain,
                c0: list("C0").unwrap_or(vec![0.0]),
                c1: list("C1").unwrap_or(vec![1.0]),
                n: st::num(doc, d, "N")?,
            }),
            3 if depth < 4 => {
                let parts: Vec<Function> = st::array(doc, d, "Functions")?
                    .iter()
                    .map(|f| Function::parse(doc, f, depth + 1))
                    .collect::<Option<_>>()?;
                let (bounds, encode) = (list("Bounds")?, list("Encode")?);
                let whole = !parts.is_empty() && bounds.len() + 1 == parts.len() && encode.len() == 2 * parts.len();
                whole.then_some(Function::Stitched { domain, parts, bounds, encode })
            }
            4 => {
                let s = o.as_stream().ok()?.get_plain_content_with_limit(1 << 20).ok()?;
                let range = list("Range").filter(|r| r.len() >= 2)?;
                Some(Function::Program { domain, range, code: program(&String::from_utf8_lossy(&s))? })
            }
            _ => None,
        }
    }

    fn sampled(doc: &Document, s: &Stream, domain: Vec<f64>) -> Option<Function> {
        let list = |k: &str| st::get(doc, &s.dict, k).map(|o| st::numbers(doc, o));
        let range = list("Range").filter(|r| r.len() >= 2)?;
        let size: Vec<usize> = list("Size")?.iter().map(|v| *v as usize).collect();
        let bits = st::int(doc, &s.dict, "BitsPerSample")? as usize;
        let outputs = range.len() / 2;
        let total = size.iter().try_fold(outputs, |a, b| a.checked_mul(*b)).filter(|t| (1..1 << 22).contains(t))?;
        if size.len() != domain.len() / 2 || !matches!(bits, 1 | 2 | 4 | 8 | 12 | 16 | 24 | 32) {
            return None;
        }
        let data = s.get_plain_content_with_limit(1 << 25).ok()?;
        let max = ((1u64 << bits) - 1) as f64;
        let samples = (0..total)
            .map(|i| {
                let v = (i * bits..(i + 1) * bits)
                    .fold(0u64, |v, b| v << 1 | (data.get(b / 8).copied().unwrap_or(0) >> (7 - b % 8) & 1) as u64);
                v as f64 / max
            })
            .collect();
        let encode = list("Encode").filter(|e| e.len() == domain.len());
        Some(Function::Sampled {
            encode: encode.unwrap_or_else(|| size.iter().flat_map(|&n| [0.0, n as f64 - 1.0]).collect()),
            decode: list("Decode").filter(|d| d.len() == range.len()).unwrap_or_else(|| range.clone()),
            domain,
            range,
            size,
            samples,
        })
    }

    pub fn eval(&self, input: &[f64]) -> Option<Vec<f64>> {
        let lerp = |v: f64, a: f64, b: f64, c: f64, d: f64| if b == a { c } else { c + (v - a) * (d - c) / (b - a) };
        match self {
            Function::Power { domain, c0, c1, n } => {
                let x = input.first()?.clamp(domain[0], domain[1]);
                Some(c0.iter().zip(c1).map(|(a, b)| a + x.powf(*n) * (b - a)).collect())
            }
            Function::Stitched { domain, parts, bounds, encode } => {
                let x = input.first()?.clamp(domain[0], domain[1]);
                let i = bounds.iter().take_while(|b| x >= **b).count();
                let lo = if i == 0 { domain[0] } else { bounds[i - 1] };
                let hi = bounds.get(i).copied().unwrap_or(domain[1]);
                parts[i].eval(&[lerp(x, lo, hi, encode[2 * i], encode[2 * i + 1])])
            }
            Function::Program { domain, range, code } => {
                let mut v: Vec<f64> =
                    input.iter().zip(domain.chunks_exact(2)).map(|(x, d)| x.clamp(d[0], d[1])).collect();
                execute(code, &mut v, 0)?;
                let n = range.len() / 2;
                let from = v.len().checked_sub(n)?;
                Some(v[from..].iter().zip(range.chunks_exact(2)).map(|(x, r)| x.clamp(r[0], r[1])).collect())
            }
            Function::Sampled { domain, range, encode, decode, size, samples } => {
                let outputs = range.len() / 2;
                let at: Vec<f64> = (0..size.len())
                    .map(|i| {
                        let x = input.get(i).copied().unwrap_or(0.0).clamp(domain[2 * i], domain[2 * i + 1]);
                        lerp(x, domain[2 * i], domain[2 * i + 1], encode[2 * i], encode[2 * i + 1])
                            .clamp(0.0, size[i].saturating_sub(1) as f64)
                    })
                    .collect();
                let mut out = vec![0.0; outputs];
                // Multilinear over the corners of the surrounding cell.
                for corner in 0..1usize << at.len().min(8) {
                    let (mut weight, mut index, mut stride) = (1.0, 0, 1);
                    for (i, x) in at.iter().enumerate() {
                        let low = x.floor() as usize;
                        let up = corner >> i & 1 == 1;
                        weight *= if up { x.fract() } else { 1.0 - x.fract() };
                        index += (low + up as usize).min(size[i].saturating_sub(1)) * stride;
                        stride *= size[i];
                    }
                    if weight > 0.0 {
                        for (j, o) in out.iter_mut().enumerate() {
                            *o += weight * samples.get(index * outputs + j)?;
                        }
                    }
                }
                Some(
                    out.iter()
                        .enumerate()
                        .map(|(j, v)| {
                            lerp(*v, 0.0, 1.0, decode[2 * j], decode[2 * j + 1]).clamp(range[2 * j], range[2 * j + 1])
                        })
                        .collect(),
                )
            }
        }
    }
}

/// One step of a type 4 function. Truth values are kept as 0 and 1.
#[derive(Debug)]
pub enum Step {
    Number(f64),
    Op(String),
    If(Vec<Step>, Vec<Step>),
}

fn program(source: &str) -> Option<Vec<Step>> {
    let clean: String = source.lines().map(|l| l.split('%').next().unwrap_or("")).collect::<Vec<_>>().join(" ");
    let spaced = clean.replace('{', " { ").replace('}', " } ");
    let mut words = spaced.split_whitespace();
    (words.next()? == "{").then(|| block(&mut words, 0)).flatten()
}

fn block<'a>(words: &mut impl Iterator<Item = &'a str>, depth: usize) -> Option<Vec<Step>> {
    if depth > 32 {
        return None;
    }
    let mut out = vec![];
    let mut blocks: Vec<Vec<Step>> = vec![];
    loop {
        match words.next()? {
            "}" => return blocks.is_empty().then_some(out),
            "{" => blocks.push(block(words, depth + 1)?),
            "if" => out.push(Step::If(blocks.pop()?, vec![])),
            "ifelse" => {
                let no = blocks.pop()?;
                out.push(Step::If(blocks.pop()?, no));
            }
            w => out.push(w.parse().map_or_else(|_| Step::Op(w.into()), Step::Number)),
        }
    }
}

fn execute(code: &[Step], v: &mut Vec<f64>, depth: usize) -> Option<()> {
    if depth > 32 || v.len() > 1000 {
        return None;
    }
    let truth = |b: bool| b as u8 as f64;
    for step in code {
        let op = match step {
            Step::Number(n) => {
                v.push(*n);
                continue;
            }
            Step::If(yes, no) => {
                let branch = if v.pop()? != 0.0 { yes } else { no };
                execute(branch, v, depth + 1)?;
                continue;
            }
            Step::Op(o) => o.as_str(),
        };
        match op {
            "true" => v.push(1.0),
            "false" => v.push(0.0),
            "pop" => {
                v.pop()?;
            }
            "dup" => v.push(*v.last()?),
            "exch" => {
                let n = v.len();
                (n >= 2).then(|| v.swap(n - 1, n - 2))?;
            }
            "copy" => {
                let n = v.pop()? as usize;
                let from = v.len().checked_sub(n)?;
                v.extend_from_within(from..);
            }
            "index" => {
                let n = v.pop()? as usize;
                v.push(*v.get(v.len().checked_sub(n + 1)?)?);
            }
            "roll" => {
                let (j, n) = (v.pop()? as i64, v.pop()? as usize);
                let from = v.len().checked_sub(n)?;
                if n > 0 {
                    v[from..].rotate_right(j.rem_euclid(n as i64) as usize);
                }
            }
            "abs" | "neg" | "ceiling" | "floor" | "round" | "truncate" | "cvi" | "cvr" | "sqrt" | "sin" | "cos" | "ln"
            | "log" | "not" => {
                let a = v.pop()?;
                v.push(match op {
                    "abs" => a.abs(),
                    "neg" => -a,
                    "ceiling" => a.ceil(),
                    "floor" => a.floor(),
                    "round" => (a + 0.5).floor(),
                    "truncate" | "cvi" => a.trunc(),
                    "sqrt" => a.max(0.0).sqrt(),
                    "sin" => a.to_radians().sin(),
                    "cos" => a.to_radians().cos(),
                    "ln" => a.ln(),
                    "log" => a.log10(),
                    "not" => truth(a == 0.0),
                    _ => a,
                });
            }
            _ => {
                let (b, a) = (v.pop()?, v.pop()?);
                v.push(match op {
                    "add" => a + b,
                    "sub" => a - b,
                    "mul" => a * b,
                    "div" => a / b,
                    "idiv" => (b != 0.0).then(|| (a / b).trunc())?,
                    "mod" => a % b,
                    "exp" => a.powf(b),
                    "atan" => a.atan2(b).to_degrees().rem_euclid(360.0),
                    "eq" => truth(a == b),
                    "ne" => truth(a != b),
                    "gt" => truth(a > b),
                    "ge" => truth(a >= b),
                    "lt" => truth(a < b),
                    "le" => truth(a <= b),
                    "and" => (a as i64 & b as i64) as f64,
                    "or" => (a as i64 | b as i64) as f64,
                    "xor" => (a as i64 ^ b as i64) as f64,
                    "bitshift" if b >= 0.0 => ((a as i64) << (b as u32).min(62)) as f64,
                    "bitshift" => (a as i64 >> (-b as u32).min(62)) as f64,
                    _ => return None,
                });
            }
        }
    }
    v.iter().all(|x| x.is_finite()).then_some(())
}
