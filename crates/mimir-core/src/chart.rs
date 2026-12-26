//! Charts in replies. The `chart` tool's numbers are kept in the reply itself, as a Markdown table under one
//! `[[chart:bar:€]] Title` line, so they last exactly as long as the reply does (history, search, export, the Library,
//! a deleted chat) and read as a plain table anywhere that doesn't draw charts. The app draws the block (ui/src/chart*),
//! and a chat app gets it as a PNG drawn here, with one line of text (title and the main numbers) for apps and people
//! that can't see it. Everything in a block is data: labels and names are cleaned of Markdown, never markup.

use anyhow::{Context, Result, bail};
use serde_json::Value;

pub const MARK: &str = "[[chart:";
pub const MAX_ROWS: usize = 100;
pub const MAX_SERIES: usize = 4;
const MAX_TITLE: usize = 80;
const MAX_LABEL: usize = 40;
const MAX_UNIT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Line,
    Bar,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub name: String,
    /// One per label; None is a gap.
    pub values: Vec<Option<f64>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub kind: Kind,
    pub title: String,
    pub unit: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
}

/// Text from a tool call or a reply, as plain words: no line breaks or control characters, and none of the marks that
/// would make it a link, a table cell or emphasis.
fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || c == '|' { ' ' } else { c }).filter(|c| !matches!(c, '[' | ']' | '<' | '>' | '*' | '`')).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

impl Chart {
    /// The tool's arguments, checked against the limits; the error says what to fix.
    pub fn from_args(args: &Value) -> Result<Chart> {
        let title = clean(args["title"].as_str().unwrap_or(""), MAX_TITLE);
        if title.is_empty() {
            bail!("give the chart a title");
        }
        let kind = match args["kind"].as_str().unwrap_or("bar") {
            "line" => Kind::Line,
            "bar" => Kind::Bar,
            k => bail!("kind is line or bar, not {k}"),
        };
        let unit = clean(args["unit"].as_str().unwrap_or(""), MAX_UNIT).replace(':', "");
        let labels: Vec<String> = args["labels"].as_array().context("give the labels, one per point")?.iter().map(|l| clean(&text_of(l), MAX_LABEL)).collect();
        if labels.is_empty() || labels.len() > MAX_ROWS {
            bail!("give 1 to {MAX_ROWS} labels (sum up or pick a longer step for more)");
        }
        if let Some(last) = labels.last().filter(|l| labels.len() > 1 && is_total(l)) {
            bail!("leave out the \"{last}\" row: it would tower over the rest. Say it in words");
        }
        let given = args["series"].as_array().context("give one to four series")?;
        if given.is_empty() || given.len() > MAX_SERIES {
            bail!("give 1 to {MAX_SERIES} series (make a second chart for more)");
        }
        let mut series = vec![];
        for (i, s) in given.iter().enumerate() {
            let vals = s["values"].as_array().context("each series needs its values")?;
            if vals.len() != labels.len() {
                bail!("series {} has {} values for {} labels: give one per label (null for a gap)", i + 1, vals.len(), labels.len());
            }
            let values = vals
                .iter()
                .map(|v| match v {
                    Value::Null => Ok(None),
                    v => v.as_f64().filter(|n| n.is_finite() && n.abs() < 1e15).map(Some).context("values are numbers (or null for a gap), not text"),
                })
                .collect::<Result<Vec<_>>>()?;
            let name = clean(s["name"].as_str().unwrap_or(""), MAX_LABEL);
            series.push(Series { name: if name.is_empty() { format!("Series {}", i + 1) } else { name }, values });
        }
        if series.iter().all(|s| s.values.iter().all(Option::is_none)) {
            bail!("there are no numbers to draw");
        }
        Ok(Chart { kind, title, unit, labels, series })
    }

    /// As it's kept in the reply: the chart line, then the numbers as a Markdown table.
    pub fn to_block(&self) -> String {
        let kind = match self.kind {
            Kind::Line => "line",
            Kind::Bar => "bar",
        };
        let unit = if self.unit.is_empty() { String::new() } else { format!(":{}", self.unit) };
        let mut out = format!("{MARK}{kind}{unit}]] {}\n|  | {} |\n|---|{}\n", self.title, self.series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(" | "), "---|".repeat(self.series.len()));
        for (i, l) in self.labels.iter().enumerate() {
            let cells: Vec<String> = self.series.iter().map(|s| s.values[i].map(raw).unwrap_or_default()).collect();
            out.push_str(&format!("| {l} | {} |\n", cells.join(" | ")));
        }
        out.trim_end().to_string()
    }

    /// One chart block that starts at `lines[0]` (its chart line), and how many lines it takes; None when it isn't one
    /// within the limits (it's then just text).
    fn parse(lines: &[&str]) -> Option<(Chart, usize)> {
        let rest = lines.first()?.trim().strip_prefix(MARK)?;
        let (spec, title) = rest.split_once("]]")?;
        let (kind, unit) = spec.split_once(':').unwrap_or((spec, ""));
        let kind = match kind {
            "line" => Kind::Line,
            "bar" => Kind::Bar,
            _ => return None,
        };
        let rows: Vec<Vec<&str>> = lines[1..]
            .iter()
            .take_while(|l| l.trim_start().starts_with('|'))
            .map(|l| l.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(str::trim).collect())
            .collect();
        let used = 1 + rows.len();
        let (head, body) = (rows.first()?, rows.get(2..)?);
        let names = head.get(1..).filter(|n| !n.is_empty() && n.len() <= MAX_SERIES)?;
        if body.is_empty() || body.len() > MAX_ROWS || !rows[1].iter().all(|c| c.chars().all(|c| matches!(c, '-' | ':'))) {
            return None;
        }
        let mut series: Vec<Series> = names.iter().map(|n| Series { name: clean(n, MAX_LABEL), values: vec![] }).collect();
        let mut labels = vec![];
        for r in body {
            labels.push(clean(r.first()?, MAX_LABEL));
            for (j, s) in series.iter_mut().enumerate() {
                let cell = r.get(j + 1).copied().unwrap_or("");
                s.values.push(if cell.is_empty() { None } else { Some(cell.parse::<f64>().ok().filter(|n| n.is_finite() && n.abs() < 1e15)?) });
            }
        }
        if series.iter().all(|s| s.values.iter().all(Option::is_none)) {
            return None;
        }
        Some((Chart { kind, title: clean(title, MAX_TITLE), unit: clean(unit, MAX_UNIT), labels, series }, used))
    }

    /// One line for apps and people that can't see the picture: the title and the main numbers.
    pub fn summary(&self) -> String {
        use crate::say::trf;
        let v = |n: f64| self.value(n);
        let unit = if self.unit.is_empty() { String::new() } else { format!(" ({})", self.unit) };
        let parts: Vec<String> = self
            .series
            .iter()
            .map(|s| {
                let pts: Vec<(usize, f64)> = s.values.iter().enumerate().filter_map(|(i, v)| v.map(|v| (i, v))).collect();
                let name = if self.series.len() > 1 { format!("{} ", s.name) } else { String::new() };
                let (hi, lo) = (extreme(&pts, true), extreme(&pts, false));
                let at = |(i, n): (usize, f64)| (v(n), self.labels[i].clone());
                match (self.kind, pts.as_slice()) {
                    (_, []) => format!("{name}–"),
                    (_, [(i, n)]) => format!("{name}{} ({})", v(*n), self.labels[*i]),
                    (Kind::Line, [first, .., last]) => {
                        let (h, l) = (at(hi), at(lo));
                        format!("{name}{} → {} ({}–{}), {}, {}", v(first.1), v(last.1), self.labels[first.0], self.labels[last.0], trf("high {v} ({at})", &[("v", &h.0), ("at", &h.1)]), trf("low {v} ({at})", &[("v", &l.0), ("at", &l.1)]))
                    }
                    (Kind::Bar, _) if self.series.len() > 1 => {
                        let h = at(hi);
                        format!("{name}{}", trf("high {v} ({at})", &[("v", &h.0), ("at", &h.1)]))
                    }
                    (Kind::Bar, _) => {
                        let mut top = pts.clone();
                        top.sort_by(|a, b| b.1.total_cmp(&a.1));
                        let mut out: Vec<String> = top.iter().take(3).map(|(i, n)| format!("{} {}", self.labels[*i], v(*n))).collect();
                        if top.len() > 3 {
                            out.push(trf("and {n} more", &[("n", &(top.len() - 3).to_string())]));
                        }
                        out.join(", ")
                    }
                }
            })
            .collect();
        format!("📊 {}{unit}: {}", self.title, parts.join("; "))
    }

    /// Every number, for a bot's own history: what it drew, in words it wouldn't copy as a chart by hand.
    fn numbers(&self) -> String {
        let unit = if self.unit.is_empty() { String::new() } else { format!(" ({})", self.unit) };
        let series: Vec<String> = self
            .series
            .iter()
            .map(|s| {
                let pts: Vec<String> = s.values.iter().zip(&self.labels).filter_map(|(v, l)| v.map(|v| format!("{l} {}", raw(v)))).collect();
                format!("{}: {}", s.name, pts.join(", "))
            })
            .collect();
        format!("📊 {}{unit}, drawn with the chart tool. {}.", self.title, series.join(". "))
    }

    /// A value as the chart writes it: with as many decimals as it takes to tell its numbers apart.
    fn value(&self, n: f64) -> String {
        value_at(n, &self.unit, places(self.series.iter().flat_map(|s| s.values.iter().flatten().copied())))
    }
}

/// A last row that adds up or averages the others: as a bar it would dwarf them. The same words as TOTAL in ui/src/chart.core.ts.
fn is_total(label: &str) -> bool {
    let l = label.trim().trim_end_matches(':').to_lowercase();
    let l = l.strip_prefix("grand ").unwrap_or(&l);
    let l = l.strip_prefix("sub").unwrap_or(l);
    ["total", "totals", "totaal", "sum", "som", "average", "avg", "mean", "gemiddeld", "gemiddelde"].contains(&l) || l.starts_with("total ") || l.starts_with("totaal ")
}

/// The fewest decimals (up to 6) that keep a chart's different numbers different: 100.001 and 100.003 aren't both 100.
fn places(vals: impl Iterator<Item = f64>) -> usize {
    let mut v: Vec<f64> = vals.collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    (0..=6).find(|d| v.windows(2).all(|w| (w[0] * 10f64.powi(*d)).round() != (w[1] * 10f64.powi(*d)).round())).unwrap_or(6) as usize
}

/// Where each label sits in time, for a line whose labels are all dates written alike (2026, 2026-03 or 2026-03-01)
/// and in order: a month's gap then looks like one. None otherwise (evenly spaced). As `timeline` in ui/src/chart.core.ts.
fn timeline(labels: &[String]) -> Option<Vec<f64>> {
    let day = |l: &str| -> Option<(usize, f64)> {
        let parts: Vec<&str> = l.split('-').collect();
        if parts.len() > 3 || parts[0].len() != 4 || parts[1..].iter().any(|p| p.len() != 2) || !l.chars().all(|c| c.is_ascii_digit() || c == '-') {
            return None;
        }
        let num = |i: usize| parts.get(i).map_or(Some(1), |p| p.parse::<i64>().ok());
        let (y, m, d) = (num(0)?, num(1)?, num(2)?);
        ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((parts.len(), days(y, m, d) as f64))
    };
    let t: Vec<(usize, f64)> = labels.iter().map(|l| day(l.trim())).collect::<Option<_>>()?;
    (t.len() > 1 && t.iter().all(|x| x.0 == t[0].0) && t.windows(2).all(|w| w[1].1 > w[0].1)).then(|| t.iter().map(|x| x.1).collect())
}

/// Days since 1970-01-01 of a date (Howard Hinnant's days_from_civil).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn extreme(pts: &[(usize, f64)], high: bool) -> (usize, f64) {
    let pick = |a: &&(usize, f64), b: &&(usize, f64)| a.1.total_cmp(&b.1);
    *(if high { pts.iter().max_by(pick) } else { pts.iter().min_by(pick) }).unwrap_or(&(0, 0.0))
}

/// A number as it's kept in a block: the shortest text that reads back as the same number, never 1e-7.
fn raw(n: f64) -> String {
    if n == 0.0 { "0".into() } else { format!("{n}") }
}

/// Signs that go before a number ($12, A$12).
fn unit_first(unit: &str) -> bool {
    unit.chars().count() <= 3 && unit.chars().last().is_some_and(|c| "$€£¥₹₩₽₺₪฿₫".contains(c))
}

/// A number with its unit, as ui/src/chart.core.ts writes it: $12, USD 12, 45%, 4.5/5, 12 kg.
fn with_unit(num: String, unit: &str) -> String {
    let code = unit.len() == 3 && unit.chars().all(|c| c.is_ascii_uppercase());
    match unit {
        "" => num,
        u if u == "%" || u.starts_with('/') => format!("{num}{u}"),
        u if unit_first(u) || code => {
            let sep = if code { " " } else { "" };
            match num.strip_prefix('-') {
                Some(n) => format!("-{u}{sep}{n}"),
                None => format!("{u}{sep}{num}"),
            }
        }
        u => format!("{num} {u}"),
    }
}

/// Digits in groups of three: 1,234,567.
fn grouped(n: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, n.abs());
    let (int, frac) = s.split_once('.').map_or((s.as_str(), ""), |(a, b)| (a, b));
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if n < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0') { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{out}") } else { format!("{sign}{out}.{frac}") }
}

/// A value as a person reads it: €1,234.50, 0.0042 kg, 12%. Two decimals at most from 1 up, three significant digits below.
#[cfg(test)]
fn value(n: f64, unit: &str) -> String {
    value_at(n, unit, 0)
}

/// `value`, with at least `places` decimals (when its chart needs them to tell its numbers apart).
fn value_at(n: f64, unit: &str, places: usize) -> String {
    let a = n.abs();
    let money = unit_first(unit) || (unit.len() == 3 && unit.chars().all(|c| c.is_ascii_uppercase()));
    let decimals = if n.fract() == 0.0 || (a >= 1000.0 && !money) { 0 } else if a >= 1.0 { 2 } else { (2 - a.log10().floor() as i32).clamp(0, 12) as usize };
    let decimals = decimals.max(places);
    let s = grouped(n, decimals);
    // Money keeps its cents: $15.50, not $15.5.
    let s = if s.contains('.') && !(money && a >= 1.0) { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    with_unit(s, unit)
}

/// An axis tick: whole numbers in full under 10,000, then 10K, 2.5M, 1B; as many decimals as the step needs. Numbers
/// close together far from zero (an odometer) stay in full: 1,000,002.5 km, not 1.0000025M km.
fn tick(n: f64, step: f64, top: f64, unit: &str) -> String {
    // The fewest decimals that write the step exactly: every tick is a multiple of it.
    let decimals = |s: f64| (0..12).find(|d| ((s * 10f64.powi(*d)).round() - s * 10f64.powi(*d)).abs() < 1e-6).unwrap_or(12) as usize;
    let (div, suffix) = match top.abs() {
        a if a >= 1e9 => (1e9, "B"),
        a if a >= 1e6 => (1e6, "M"),
        a if a >= 1e4 => (1e3, "K"),
        _ => (1.0, ""),
    };
    let (div, suffix) = if decimals(step / div) > 2 { (1.0, "") } else { (div, suffix) };
    let decimals = decimals(step / div);
    if n == 0.0 {
        return with_unit("0".into(), unit);
    }
    with_unit(format!("{}{suffix}", grouped(n / div, decimals)), unit)
}

/// Round ticks covering [lo, hi], about `count` of them; bars always include 0.
fn ticks(lo: f64, hi: f64, count: usize) -> (Vec<f64>, f64) {
    let (lo, hi) = if (hi - lo).abs() < f64::EPSILON * hi.abs().max(1.0) {
        let pad = if lo == 0.0 { 1.0 } else { lo.abs() * 0.1 };
        (lo - pad, hi + pad)
    } else {
        (lo, hi)
    };
    let rough = (hi - lo) / (count.max(2) - 1) as f64;
    let mag = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= rough).unwrap_or(10.0 * mag);
    let (a, b) = ((lo / step).floor() as i64, (hi / step).ceil() as i64);
    ((a..=b).map(|i| i as f64 * step).collect(), step)
}

/// A text with each chart block in it replaced by what `f` makes of it (from the chart and the block's lines), and any
/// other chart line's mark by 📊.
fn rewrite(text: &str, mut f: impl FnMut(&Chart, &[&str]) -> Vec<String>) -> String {
    if !text.contains(MARK) {
        return text.to_string();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < lines.len() {
        match lines[i].trim_start().starts_with(MARK).then(|| Chart::parse(&lines[i..])).flatten() {
            Some((c, used)) => {
                out.extend(f(&c, &lines[i..i + used]));
                i += used;
            }
            None => {
                out.push(plain(lines[i]));
                i += 1;
            }
        }
    }
    out.join("\n")
}

/// Each chart block in a message, for a chat app: the line of text that takes its place, and its picture (with `draw`
/// off, for an app that takes no pictures, only the line). A picture that can't be drawn leaves its numbers as a table.
pub fn for_chat(text: &str, draw: bool) -> (String, Vec<Vec<u8>>) {
    let mut pics = vec![];
    let text = rewrite(text, |c, lines| match draw.then(|| png(c)) {
        None => vec![c.summary()],
        Some(Ok(p)) => {
            pics.push(p);
            vec![c.summary()]
        }
        Some(Err(e)) => {
            eprintln!("chart: couldn't draw it ({e:#}); its numbers go as text");
            std::iter::once(format!("📊 {}", c.title)).chain(lines[1..].iter().map(|l| l.to_string())).collect()
        }
    });
    (text, pics)
}

/// A text with each chart as its one line (title and main numbers): for anything shown short or cut to a length (a
/// phone's notification, a webhook, the digest, the run log), so a cut never lands inside a chart's numbers.
pub fn words(text: &str) -> String {
    rewrite(text, |c, _| vec![c.summary()])
}

/// A text with each chart as all its numbers in words: for what a bot is given of its own (or another bot's) replies.
pub fn for_bot(text: &str) -> String {
    rewrite(text, |c, _| vec![c.numbers()])
}

/// A text with each chart line's mark as 📊, its numbers left as a table: for a reply kept or copied as Markdown.
pub fn plain(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find(MARK) {
        out.push_str(&rest[..i]);
        let after = &rest[i + MARK.len()..];
        match after.find("]]").filter(|j| !after[..*j].contains('\n')) {
            Some(j) => {
                out.push('📊');
                rest = &after[j + 2..];
            }
            None => {
                out.push_str(MARK);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The chart blocks this run's `chart` calls made, kept until the reply is saved (a CLI's tool server runs elsewhere).
pub fn key(run: i64) -> String {
    format!("charts:{run}")
}

/// What's kept for a run: whose run it was (chat, bot, when it started: run ids can be given out again) and its blocks.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Kept {
    run: (i64, i64, i64),
    blocks: Vec<String>,
}

fn whose(c: &rusqlite::Connection, run: i64) -> Result<Option<(i64, i64, i64)>> {
    use rusqlite::OptionalExtension;
    Ok(c.query_row("SELECT chat_id, bot_id, started_at FROM runs WHERE id=?1 AND status='running'", [run], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
}

/// Keep one for this run's reply, in one go: two charts drawn at once (a CLI's tool server) both stay.
pub fn keep(db: &crate::db::Db, run: i64, chart: &Chart) -> Result<usize> {
    use rusqlite::OptionalExtension;
    let mut c = db.c();
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let who = whose(&tx, run)?.context("a chart goes with a reply; there's none to put it in")?;
    let was: Option<String> = tx.query_row("SELECT value FROM settings WHERE key=?1", [key(run)], |r| r.get(0)).optional()?;
    // Another run's under the same id (one a crash cut off) is dropped, never shown under this reply.
    let mut kept = was.and_then(|v| serde_json::from_str::<Kept>(&v).ok()).filter(|k| k.run == who).unwrap_or(Kept { run: who, blocks: vec![] });
    if kept.blocks.len() >= 3 {
        bail!("at most 3 charts with one reply");
    }
    kept.blocks.push(chart.to_block());
    tx.execute("INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", rusqlite::params![key(run), serde_json::to_string(&kept)?])?;
    tx.commit()?;
    Ok(kept.blocks.len())
}

/// The blocks to put in this run's reply, each after a blank line: only those kept for this very run.
pub fn blocks(db: &crate::db::Db, run: i64) -> String {
    let Ok(Some(who)) = whose(&db.c(), run) else { return String::new() };
    let kept: Option<Kept> = db.setting(&key(run)).ok().flatten().and_then(|v| serde_json::from_str(&v).ok());
    kept.filter(|k| k.run == who).map(|k| k.blocks.iter().map(|b| format!("\n\n{b}")).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------- the picture

use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

const FONT: &[u8] = include_bytes!("../fonts/MimirChartSans-Regular.ttf");
/// The app's light chart colours (ui/src/chart.css): series in a fixed order that stays apart for colour-blind eyes,
/// text in text colours, a recessive grid.
const SERIES: [(u8, u8, u8); 4] = [(0x25, 0x7d, 0xe0), (0xf4, 0x72, 0x30), (0x00, 0xb8, 0x94), (0xf2, 0xa6, 0x00)];
const INK: (u8, u8, u8) = (0x19, 0x19, 0x19);
const INK2: (u8, u8, u8) = (0x66, 0x66, 0x66);
const GRID: (u8, u8, u8) = (0xe7, 0xe7, 0xe7);
const AXIS: (u8, u8, u8) = (0xc2, 0xc2, 0xc2);
/// Drawn at twice the size it's meant to be seen at, so it stays sharp on a phone.
const S: f32 = 2.0;
const W: f32 = 600.0 * S;
const H: f32 = 360.0 * S;

fn paint((r, g, b): (u8, u8, u8)) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, 255);
    p.anti_alias = true;
    p
}

struct Text<'a> {
    face: ttf_parser::Face<'a>,
}

struct Outline<'p> {
    pb: &'p mut PathBuilder,
    x: f32,
    y: f32,
    k: f32,
}

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(self.x + x1 * self.k, self.y - y1 * self.k, self.x + x * self.k, self.y - y * self.k);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(self.x + x1 * self.k, self.y - y1 * self.k, self.x + x2 * self.k, self.y - y2 * self.k, self.x + x * self.k, self.y - y * self.k);
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Start,
    Middle,
    End,
}

impl Text<'_> {
    /// The characters this font can draw. A label mostly in a script it lacks (Chinese, Arabic…) gives None, and the
    /// caller draws something else in its place rather than empty boxes; the line of text keeps the real words.
    fn drawable(&self, s: &str) -> Option<String> {
        let kept: String = s.chars().filter(|c| c.is_whitespace() || self.face.glyph_index(*c).is_some()).collect();
        let (all, ok) = (s.chars().filter(|c| !c.is_whitespace()).count(), kept.chars().filter(|c| !c.is_whitespace()).count());
        (ok > 0 && ok * 2 >= all).then(|| kept.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// The `i`th name or label as drawn: numbered ("no. 3") when it's in a script the font lacks (Arabic, Hebrew,
    /// Chinese…), which would otherwise come out as empty boxes or, right to left, in the wrong order. The line of text
    /// sent with the picture keeps the words.
    fn shown(&self, s: &str, i: usize) -> String {
        self.drawable(s).unwrap_or_else(|| crate::say::trf("no. {n}", &[("n", &(i + 1).to_string())]))
    }

    fn width(&self, s: &str, size: f32) -> f32 {
        let k = size / self.face.units_per_em() as f32;
        s.chars().filter_map(|c| self.face.glyph_index(c)).map(|g| self.face.glyph_hor_advance(g).unwrap_or(0) as f32 * k).sum()
    }

    /// Cut to `max` wide, with an ellipsis.
    fn fit(&self, s: &str, size: f32, max: f32) -> String {
        if self.width(s, size) <= max {
            return s.to_string();
        }
        let mut t: String = s.to_string();
        while !t.is_empty() && self.width(&format!("{t}…"), size) > max {
            t.pop();
        }
        format!("{}…", t.trim_end())
    }

    fn draw(&self, px: &mut Pixmap, s: &str, (x, y): (f32, f32), size: f32, color: (u8, u8, u8), align: Align) {
        let k = size / self.face.units_per_em() as f32;
        let w = self.width(s, size);
        let mut x = match align {
            Align::Start => x,
            Align::Middle => x - w / 2.0,
            Align::End => x - w,
        };
        let mut pb = PathBuilder::new();
        for c in s.chars() {
            let Some(g) = self.face.glyph_index(c) else { continue };
            self.face.outline_glyph(g, &mut Outline { pb: &mut pb, x, y, k });
            x += self.face.glyph_hor_advance(g).unwrap_or(0) as f32 * k;
        }
        if let Some(path) = pb.finish() {
            px.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
        }
    }
}

/// A series' marker: circle, square, triangle, diamond, so identity never rests on colour alone.
fn marker(pb: &mut PathBuilder, shape: usize, x: f32, y: f32, r: f32) {
    match shape % 4 {
        0 => pb.push_circle(x, y, r),
        1 => {
            let r = r * 0.9;
            pb.push_rect(Rect::from_xywh(x - r, y - r, 2.0 * r, 2.0 * r).unwrap_or(Rect::from_xywh(x, y, 1.0, 1.0).expect("rect")));
        }
        2 => {
            let r = r * 1.2;
            pb.move_to(x, y - r);
            pb.line_to(x + r * 0.95, y + r * 0.7);
            pb.line_to(x - r * 0.95, y + r * 0.7);
            pb.close();
        }
        _ => {
            let r = r * 1.2;
            pb.move_to(x, y - r);
            pb.line_to(x + r, y);
            pb.line_to(x, y + r);
            pb.line_to(x - r, y);
            pb.close();
        }
    }
}

fn dot(px: &mut Pixmap, shape: usize, x: f32, y: f32, r: f32, color: (u8, u8, u8)) {
    // A ring in the background colour keeps it apart from a line it sits on.
    for (r, c) in [(r + 2.0 * S, (255, 255, 255)), (r, color)] {
        let mut pb = PathBuilder::new();
        marker(&mut pb, shape, x, y, r);
        if let Some(p) = pb.finish() {
            px.fill_path(&p, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn hline(px: &mut Pixmap, x0: f32, x1: f32, y: f32, color: (u8, u8, u8)) {
    if let Some(r) = Rect::from_xywh(x0, y.round() - S / 2.0, x1 - x0, S) {
        px.fill_rect(r, &paint(color), Transform::identity(), None);
    }
}

/// Which labels along the bottom fit side by side, and where (kept inside [lo, hi]): every so many, the first always,
/// the last where there's room (in place of the one before it if need be). The same as `thin` in ui/src/chart.core.ts.
fn thin(centers: &[f32], widths: &[f32], lo: f32, hi: f32, gap: f32) -> Vec<(usize, f32)> {
    let n = centers.len();
    if n == 0 {
        return vec![];
    }
    let spacing = if n > 1 { (centers[n - 1] - centers[0]) / (n - 1) as f32 } else { hi - lo };
    let every = (((widths.iter().fold(0.0, |a: f32, b| a.max(*b)) + gap) / spacing.max(1e-6)).ceil() as usize).max(1);
    let place = |i: usize| (i, centers[i].max(lo + widths[i] / 2.0).min(hi - widths[i] / 2.0));
    let clear = |a: (usize, f32), b: (usize, f32)| b.1 - widths[b.0] / 2.0 >= a.1 + widths[a.0] / 2.0 + gap;
    let mut out: Vec<(usize, f32)> = vec![];
    for i in (0..n).step_by(every) {
        let p = place(i);
        if out.last().is_none_or(|l| clear(*l, p)) {
            out.push(p);
        }
    }
    if out.last().is_some_and(|l| l.0 != n - 1) {
        let end = place(n - 1);
        while out.len() > 1 && !clear(out[out.len() - 1], end) {
            out.pop();
        }
        if clear(out[out.len() - 1], end) {
            out.push(end);
        }
    }
    out
}

/// The chart as a PNG, in the app's light look: title, legend for two or more series, a few round gridlines, values at
/// the ends (lines) or tips (a few bars), labels thinned to fit.
pub fn png(c: &Chart) -> Result<Vec<u8>> {
    let face = ttf_parser::Face::parse(FONT, 0).context("the chart font")?;
    let t = Text { face };
    let mut px = Pixmap::new(W as u32, H as u32).context("a picture that size")?;
    px.fill(Color::WHITE);
    let pad = 24.0 * S;
    let (title_size, size) = (17.0 * S, 12.0 * S);
    let mut top = pad;
    if let Some(title) = t.drawable(&c.title) {
        t.draw(&mut px, &t.fit(&title, title_size, W - 2.0 * pad), (pad, top + title_size * 0.8), title_size, INK, Align::Start);
        top += title_size * 1.5;
    }
    let names: Vec<String> = c.series.iter().enumerate().map(|(i, s)| t.shown(&s.name, i)).collect();
    if c.series.len() > 1 {
        let mut x = pad;
        for (i, n) in names.iter().enumerate() {
            let n = t.fit(n, size, 140.0 * S);
            dot(&mut px, if c.kind == Kind::Line { i } else { 1 }, x + 5.0 * S, top + size * 0.45, 4.5 * S, SERIES[i]);
            t.draw(&mut px, &n, (x + 14.0 * S, top + size * 0.8), size, INK2, Align::Start);
            x += t.width(&n, size) + 32.0 * S;
        }
        top += size * 2.0;
    } else {
        top += size * 0.5;
    }

    let vals: Vec<f64> = c.series.iter().flat_map(|s| s.values.iter().flatten().copied()).collect();
    let (mut lo, mut hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    if c.kind == Kind::Bar {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    let (ts, step) = ticks(lo, hi, 5);
    let (ymin, ymax) = (*ts.first().context("ticks")?, *ts.last().context("ticks")?);
    let reach = ymin.abs().max(ymax.abs());
    let tick_text: Vec<String> = ts.iter().map(|v| tick(*v, step, reach, &c.unit)).collect();
    let left = pad + tick_text.iter().map(|s| t.width(s, size)).fold(0.0, f32::max) + 10.0 * S;
    let n = c.labels.len();
    let labels: Vec<String> = c.labels.iter().enumerate().map(|(i, l)| t.fit(&t.shown(l, i), size, 110.0 * S)).collect();
    // Room at the right for the values at the lines' ends.
    let end_room = if c.kind == Kind::Line { c.series.iter().filter_map(|s| s.values.iter().rev().flatten().next()).map(|v| t.width(&c.value(*v), size)).fold(0.0, f32::max) + 14.0 * S } else { 0.0 };
    let (x0, x1, y0, y1) = (left, W - pad - end_room, top + size * 0.6, H - pad - size * 1.6);
    if x1 - x0 < 60.0 * S || y1 - y0 < 60.0 * S {
        bail!("no room to draw it");
    }
    let y_of = |v: f64| y1 - ((v - ymin) / (ymax - ymin)) as f32 * (y1 - y0);

    for (v, s) in ts.iter().zip(&tick_text) {
        let y = y_of(*v);
        hline(&mut px, x0, x1, y, if *v == 0.0 { AXIS } else { GRID });
        t.draw(&mut px, s, (x0 - 8.0 * S, y + size * 0.35), size, INK2, Align::End);
    }
    if ymin < 0.0 && ymax > 0.0 {
        hline(&mut px, x0, x1, y_of(0.0), AXIS);
    }

    // Where each label sits, and which ones fit side by side (always the first; the last too where there's room).
    let slot = (x1 - x0) / n as f32;
    // A line's dates sit where they fall in time.
    let when = if c.kind == Kind::Line { timeline(&c.labels) } else { None };
    let x_of = |i: usize| match (c.kind, &when) {
        (Kind::Bar, _) => x0 + slot * (i as f32 + 0.5),
        (Kind::Line, Some(t)) => x0 + (x1 - x0) * ((t[i] - t[0]) / (t[n - 1] - t[0])) as f32,
        (Kind::Line, None) if n == 1 => (x0 + x1) / 2.0,
        (Kind::Line, None) => x0 + (x1 - x0) * i as f32 / (n - 1) as f32,
    };
    let widths: Vec<f32> = labels.iter().map(|l| t.width(l, size)).collect();
    for (i, x) in thin(&(0..n).map(x_of).collect::<Vec<_>>(), &widths, 0.0, W, 8.0 * S) {
        t.draw(&mut px, &labels[i], (x, y1 + size * 1.5), size, INK2, Align::Middle);
    }

    match c.kind {
        Kind::Bar => {
            let k = c.series.len() as f32;
            let gap = 2.0 * S;
            let bw = ((slot * 0.72 - gap * (k - 1.0)) / k).clamp(1.0 * S, 24.0 * S);
            let group = bw * k + gap * (k - 1.0);
            let base = y_of(0.0f64.clamp(ymin, ymax));
            let tips = c.series.len() == 1 && n <= 12;
            for (j, s) in c.series.iter().enumerate() {
                for (i, v) in s.values.iter().enumerate() {
                    let Some(v) = *v else { continue };
                    let x = x_of(i) - group / 2.0 + j as f32 * (bw + gap);
                    let y = y_of(v);
                    let (a, b) = (y.min(base), y.max(base));
                    let h = (b - a).max(if v == 0.0 { 0.0 } else { 1.0 * S });
                    if h > 0.0 {
                        let r = (4.0 * S).min(bw / 2.0).min(h);
                        let mut pb = PathBuilder::new();
                        // Rounded at the value's end, square on the baseline.
                        if v >= 0.0 {
                            let a = base - h;
                            pb.move_to(x, base);
                            pb.line_to(x, a + r);
                            pb.quad_to(x, a, x + r, a);
                            pb.line_to(x + bw - r, a);
                            pb.quad_to(x + bw, a, x + bw, a + r);
                            pb.line_to(x + bw, base);
                        } else {
                            let b = base + h;
                            pb.move_to(x, base);
                            pb.line_to(x, b - r);
                            pb.quad_to(x, b, x + r, b);
                            pb.line_to(x + bw - r, b);
                            pb.quad_to(x + bw, b, x + bw, b - r);
                            pb.line_to(x + bw, base);
                        }
                        pb.close();
                        if let Some(p) = pb.finish() {
                            px.fill_path(&p, &paint(SERIES[j]), FillRule::Winding, Transform::identity(), None);
                        }
                    }
                    if tips {
                        let label = c.value(v);
                        if t.width(&label, size) < slot - 4.0 * S {
                            let ty = if v >= 0.0 { a - 6.0 * S } else { b + size * 1.05 };
                            t.draw(&mut px, &label, (x + bw / 2.0, ty), size, INK, Align::Middle);
                        }
                    }
                }
            }
        }
        Kind::Line => {
            let stroke = Stroke { width: 2.0 * S, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            let few = n <= 24;
            let mut ends: Vec<(f32, String)> = vec![];
            for (j, s) in c.series.iter().enumerate() {
                let mut pb = PathBuilder::new();
                let mut open = false;
                for (i, v) in s.values.iter().enumerate() {
                    match v {
                        Some(v) if open => pb.line_to(x_of(i), y_of(*v)),
                        Some(v) => {
                            pb.move_to(x_of(i), y_of(*v));
                            open = true;
                        }
                        // A gap breaks the line rather than bridging what isn't known.
                        None => open = false,
                    }
                }
                if let Some(p) = pb.finish() {
                    px.stroke_path(&p, &paint(SERIES[j]), &stroke, Transform::identity(), None);
                }
                for (i, v) in s.values.iter().enumerate() {
                    let Some(v) = *v else { continue };
                    let alone = s.values.get(i.wrapping_sub(1)).copied().flatten().is_none() && s.values.get(i + 1).copied().flatten().is_none();
                    let last = s.values[i + 1..].iter().all(Option::is_none);
                    if few || alone || last {
                        dot(&mut px, j, x_of(i), y_of(v), if last { 4.5 * S } else { 3.5 * S }, SERIES[j]);
                    }
                    if last {
                        ends.push((y_of(v), c.value(v)));
                    }
                }
            }
            // Values at the ends, unless they'd sit on top of each other (the legend and the table have them then).
            ends.sort_by(|a, b| a.0.total_cmp(&b.0));
            if ends.windows(2).all(|w| w[1].0 - w[0].0 >= size * 1.2) {
                for (y, s) in ends {
                    t.draw(&mut px, &s, (x1 + 10.0 * S, y + size * 0.35), size, INK, Align::Start);
                }
            }
        }
    }
    px.encode_png().context("encoding the picture")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spend() -> Value {
        json!({"title": "Spending | per *month*", "kind": "bar", "unit": "€", "labels": ["Jan", "Feb [x](https://evil.example)", "Mar"],
               "series": [{"name": "Groceries", "values": [120.5, null, -30]}, {"name": "Rent", "values": [900, 900, 900]}]})
    }

    #[test]
    fn a_tool_chart_round_trips_through_its_block_as_plain_data() {
        let c = Chart::from_args(&spend()).unwrap();
        assert_eq!(c.title, "Spending per month", "no table pipes or emphasis");
        assert_eq!(c.labels[1], "Feb x(https://evil.example)", "a link is words, not a link");
        let block = c.to_block();
        assert!(block.starts_with("[[chart:bar:€]] Spending per month\n|  | Groceries | Rent |\n|---|---|---|\n| Jan | 120.5 | 900 |\n| Feb"), "{block}");
        let text = format!("Here.\n\n{block}\n\nMore text.");
        let lines: Vec<&str> = text.lines().collect();
        let (back, used) = Chart::parse(&lines[2..]).unwrap();
        assert_eq!(back, c);
        assert_eq!(used, 6);
    }

    #[test]
    fn the_limits_hold_and_say_what_to_fix() {
        let mut a = spend();
        a["labels"] = json!((0..101).collect::<Vec<_>>());
        assert!(Chart::from_args(&a).unwrap_err().to_string().contains("1 to 100 labels"));
        let mut a = spend();
        a["series"] = json!([{"values": [1, 2, 3]}, {"values": [1, 2, 3]}, {"values": [1, 2, 3]}, {"values": [1, 2, 3]}, {"values": [1, 2, 3]}]);
        assert!(Chart::from_args(&a).unwrap_err().to_string().contains("1 to 4 series"));
        let mut a = spend();
        a["series"][0]["values"] = json!([1, 2]);
        assert!(Chart::from_args(&a).unwrap_err().to_string().contains("one per label"));
        let mut a = spend();
        a["series"][0]["values"] = json!(["<script>", 2, 3]);
        assert!(Chart::from_args(&a).unwrap_err().to_string().contains("numbers"));
        let mut a = spend();
        a["title"] = json!("x".repeat(500));
        assert_eq!(Chart::from_args(&a).unwrap().title.chars().count(), MAX_TITLE);
        // A block over the limits (written by hand into a reply) is only text: never drawn.
        let rows: String = (0..101).map(|i| format!("| d{i} | {i} |\n")).collect();
        let (text, pics) = for_chat(&format!("[[chart:line]] Big\n| | n |\n|---|---|\n{rows}"), true);
        assert!(pics.is_empty() && text.starts_with("📊 Big\n"), "{text}");
        let (_, pics) = for_chat("[[chart:line]] Bad\n| | n |\n|---|---|\n| a | 1e400 |\n| b | 2 |", true);
        assert!(pics.is_empty(), "a number out of range isn't drawn");
    }

    #[test]
    fn a_chat_app_gets_a_picture_and_one_line_in_place_of_the_block() {
        let c = Chart::from_args(&json!({"title": "Coffee price", "kind": "line", "unit": "$", "labels": ["Mon", "Tue", "Wed", "Thu"],
            "series": [{"name": "Beans", "values": [12, 15.5, null, 9]}]})).unwrap();
        let (text, pics) = for_chat(&format!("Prices this week.\n\n{}\n\nCheapest on Thursday.", c.to_block()), true);
        assert_eq!(text, "Prices this week.\n\n📊 Coffee price ($): $12 → $9 (Mon–Thu), high $15.50 (Tue), low $9 (Thu)\n\nCheapest on Thursday.");
        assert_eq!(pics.len(), 1);
        assert!(pics[0].starts_with(b"\x89PNG"), "a PNG");
        let img = image::load_from_memory(&pics[0]).unwrap();
        assert_eq!((img.width(), img.height()), (1200, 720));
        // Text without a chart passes through as it is.
        assert_eq!(for_chat("Just words.\n| a | b |", true), ("Just words.\n| a | b |".to_string(), vec![]));
        assert_eq!(plain(&c.to_block()).lines().next(), Some("📊 Coffee price"));
    }

    #[test]
    fn hard_cases_draw_without_failing() {
        let many: Vec<String> = (1..=100).map(|d| format!("2026-{:02}-{:02}", 1 + d / 29, 1 + d % 28)).collect();
        let cases = [
            json!({"title": "Spending per month", "kind": "line", "unit": "€", "labels": ["Jan", "Feb", "Mar", "Apr", "May"], "series": [{"name": "Groceries", "values": [320, 295.5, 340, null, 310]}, {"name": "Eating out", "values": [80, 120, 60, 95, 140]}]}),
            json!({"title": "Steps by day", "kind": "bar", "labels": ["Mon", "Tue", "Wed", "Thu", "Fri"], "series": [{"values": [8200, 10400, 6100, 12000, 9300]}]}),
            json!({"title": "One point", "kind": "line", "labels": ["Today"], "series": [{"values": [5]}]}),
            json!({"title": "All equal", "kind": "bar", "labels": ["a", "b", "c"], "series": [{"values": [7, 7, 7]}]}),
            json!({"title": "All zero", "kind": "line", "labels": ["a", "b", "c"], "series": [{"values": [0, 0, 0]}]}),
            json!({"title": "Negative", "kind": "bar", "unit": "%", "labels": ["a", "b", "c"], "series": [{"values": [-5, 3, -0.5]}, {"values": [1, -2, 4]}]}),
            json!({"title": "100 dates", "kind": "line", "labels": many, "series": [{"values": (0..100).map(|i| (i as f64 * 0.3).sin() * 1e9).collect::<Vec<_>>()}]}),
            json!({"title": "Tiny", "kind": "line", "unit": "kg", "labels": ["a", "b", "c"], "series": [{"values": [0.00012, 0.00034, 0.0002]}]}),
            json!({"title": "Lots of words in a very long label indeed", "kind": "bar", "labels": ["A label that goes on and on and on", "Zürich, Ελλάδα, Москва", "東京都"], "series": [{"name": "東京", "values": [1, 2, 3]}, {"name": "Ünïcödé", "values": [3, 2, 1]}, {"name": "c", "values": [1, 1, 1]}, {"name": "d", "values": [2, 2, 2]}]}),
            json!({"title": "東京の天気", "kind": "line", "labels": ["a", "b", "c"], "series": [{"values": [null, 2, null]}]}),
            json!({"title": "Odometer", "kind": "line", "unit": "km", "labels": ["a", "b", "c", "d"], "series": [{"values": [1000001, 1000004, 1000007, 1000010]}]}),
            json!({"title": "Tiny spread", "kind": "line", "unit": "€", "labels": ["a", "b", "c"], "series": [{"values": [100.001, 100.002, 100.003]}]}),
            json!({"title": "Right to left", "kind": "bar", "labels": ["שלום", "القاهرة", "Ελλάδα"], "series": [{"values": [1, 2, 3]}]}),
            json!({"title": "Weight, uneven days", "kind": "line", "unit": "kg", "labels": ["2026-01-01", "2026-01-02", "2026-01-03", "2026-02-15", "2026-03-01"], "series": [{"values": [80.2, 80.0, 79.9, 78.4, 78.1]}]}),
        ];
        // MIMIR_CHART_DUMP=<folder> keeps the pictures, to look at them.
        let dump = std::env::var("MIMIR_CHART_DUMP").ok();
        for (i, a) in cases.into_iter().enumerate() {
            let c = Chart::from_args(&a).unwrap();
            let pic = png(&c);
            assert!(pic.is_ok(), "{}", c.title);
            if let Some(d) = &dump {
                std::fs::write(format!("{d}/chart-{i}.png"), pic.unwrap()).unwrap();
            }
            assert!(!c.summary().is_empty());
        }
    }

    #[test]
    fn labels_along_the_bottom_never_overlap() {
        // 100 dates 100 px wide in 1000 px, the first at the very edge: every so many, the first and the last, none
        // touching or cut off.
        let centers: Vec<f32> = (0..100).map(|i| i as f32 * 9.5).collect();
        let shown = thin(&centers, &[100.0; 100], 0.0, 1000.0, 8.0);
        assert_eq!((shown[0].0, shown.last().unwrap().0), (0, 99));
        assert!(shown.windows(2).all(|w| w[1].1 - w[0].1 >= 108.0), "{shown:?}");
        assert!(shown.iter().all(|(_, x)| x - 50.0 >= 0.0 && x + 50.0 <= 1000.0));
        assert_eq!(thin(&[100.0], &[300.0], 0.0, 200.0, 8.0).len(), 1, "one label, even one too wide");
    }

    #[test]
    fn missing_letters_fall_back_to_something_drawable() {
        let t = Text { face: ttf_parser::Face::parse(FONT, 0).unwrap() };
        assert_eq!(t.drawable("Zürich Ελλάδα Москва Đà Nẵng").as_deref(), Some("Zürich Ελλάδα Москва Đà Nẵng"));
        assert_eq!(t.drawable("東京"), None, "no empty boxes: the caller draws something else");
        assert_eq!(t.drawable("Tokyo 東").as_deref(), Some("Tokyo"));
        // Right to left, or a script it lacks: numbered so it reads as a position, never a lone "1".
        assert_eq!((t.shown("שלום", 0), t.shown("القاهرة", 1), t.shown("Ελλάδα", 2)), ("no. 1".to_string(), "no. 2".to_string(), "Ελλάδα".to_string()));
    }

    #[test]
    fn the_font_goes_by_a_name_of_its_own() {
        // The licence reserves its original name: none of the names a system shows may use it.
        let face = ttf_parser::Face::parse(FONT, 0).unwrap();
        let names: Vec<(u16, String)> = face.names().into_iter().filter_map(|n| Some((n.name_id, n.to_string()?))).collect();
        assert!(names.iter().any(|(id, n)| *id == 1 && n == "Mimir Chart Sans"), "{names:?}");
        assert!(names.iter().filter(|(id, _)| [1, 3, 4, 6, 16, 17].contains(id)).all(|(_, n)| !n.contains("Liberation")), "{names:?}");
    }

    #[test]
    fn numbers_close_together_stay_told_apart() {
        // Far from zero, a narrow range: the axis in full, and every value with the decimals that tell them apart.
        let (ts, step) = ticks(1_000_000.0, 1_000_010.0, 5);
        let odo: Vec<String> = ts.iter().map(|v| tick(*v, step, 1_000_010.0, "km")).collect();
        assert_eq!(odo.first().map(String::as_str), Some("1,000,000.0 km"), "{odo:?}");
        assert!(odo.iter().all(|t| !t.contains('M')), "{odo:?}");
        assert_eq!(tick(25000.0, 5000.0, 25000.0, "$"), "$25K", "round steps still shorten");
        let c = Chart::from_args(&json!({"title": "Tiny spread", "kind": "line", "unit": "€", "labels": ["a", "b", "c"], "series": [{"values": [100.001, 100.002, 100.003]}]})).unwrap();
        assert_eq!(c.summary(), "📊 Tiny spread (€): €100.001 → €100.003 (a–c), high €100.003 (c), low €100.001 (a)");
        let c = Chart::from_args(&json!({"title": "Odometer", "kind": "line", "unit": "km", "labels": ["a", "b"], "series": [{"values": [1000000, 1000010]}]})).unwrap();
        assert!(c.summary().contains("1,000,000 km → 1,000,010 km"), "{}", c.summary());
    }

    #[test]
    fn dates_with_gaps_sit_where_they_fall_in_time() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(timeline(&l(&["2026-01-01", "2026-01-02", "2026-01-31"])), Some(vec![20454.0, 20455.0, 20484.0]));
        assert_eq!(timeline(&l(&["2020", "2021", "2025"])).map(|t| ((t[1] - t[0]) / (t[2] - t[0]) * 100.0).round()), Some(20.0));
        assert_eq!(timeline(&l(&["2026-01", "2026-03"])).map(|t| t[1] - t[0]), Some(59.0));
        for not in [&["Mon", "Tue"][..], &["2026-01-02", "2026-01-01"], &["2026", "2026-02"], &["2026-13", "2027-01"], &["2026-01-01"]] {
            assert_eq!(timeline(&l(not)), None, "{not:?}");
        }
    }

    #[test]
    fn a_total_row_is_left_out_of_a_chart() {
        for total in ["Total", "**Totaal**", "Sum", "Subtotal", "Gemiddelde", "Average", "Grand total", "Total:"] {
            let mut a = spend();
            a["labels"][2] = json!(total);
            assert!(Chart::from_args(&a).unwrap_err().to_string().contains("leave out"), "{total}");
        }
        let mut a = spend();
        a["labels"][0] = json!("Total");
        assert!(Chart::from_args(&a).is_ok(), "only a last row adds up the others");
        assert!(!is_total("Totally new") && !is_total("Summer"));
    }

    #[test]
    fn a_chart_reads_as_words_wherever_it_is_shown_short() {
        let c = Chart::from_args(&json!({"title": "Coffee", "kind": "bar", "unit": "$", "labels": ["Mon", "Tue", "Wed"], "series": [{"values": [3, null, 4.5]}]})).unwrap();
        let reply = format!("Here.\n\n{}\n\nMore.", c.to_block());
        assert_eq!(words(&reply), "Here.\n\n📊 Coffee ($): Wed $4.50, Mon $3\n\nMore.");
        assert_eq!(for_bot(&reply), "Here.\n\n📊 Coffee ($), drawn with the chart tool. Series 1: Mon 3, Wed 4.5.\n\nMore.");
        assert!(plain(&reply).starts_with("Here.\n\n📊 Coffee\n|  | Series 1 |"), "{}", plain(&reply));
        // Cut anywhere, the words never hold a chart line or half a table.
        for n in 1..words(&reply).chars().count() {
            let cut = crate::tools::truncate(&words(&reply), n);
            assert!(!cut.contains(MARK) && !cut.contains('|'), "{cut}");
        }
        // A chart line out of its block (a fragment, a search excerpt) loses its mark too.
        assert_eq!(plain("…ok [[chart:line:€]] Prices"), "…ok 📊 Prices");
        assert_eq!(words("[[chart:pie]] Not one"), "📊 Not one");
        assert_eq!(plain("a [[chart: never closed"), "a [[chart: never closed");
    }

    #[test]
    fn numbers_read_as_people_write_them() {
        assert_eq!(value(1234.5, "€"), "€1,234.50");
        assert_eq!(value(1234.0, "€"), "€1,234");
        assert_eq!(value(-1234.0, "$"), "-$1,234");
        assert_eq!(value(0.00042, ""), "0.00042");
        assert_eq!(value(45.0, "%"), "45%");
        assert_eq!(value(12.25, "kg"), "12.25 kg");
        assert_eq!(value(-12.0, "USD"), "-USD 12");
        assert_eq!(value(1e12, ""), "1,000,000,000,000");
        let (ts, step) = ticks(0.0, 87.0, 5);
        assert_eq!((ts.first(), ts.last(), step), (Some(&0.0), Some(&100.0), 25.0));
        assert_eq!(tick(25000.0, 5000.0, 25000.0, "$"), "$25K");
        assert_eq!(tick(2.5, 2.5, 10.0, ""), "2.5");
        assert_eq!(tick(0.0, 2.5, 10.0, "%"), "0%", "zero is just 0");
        assert_eq!(value(-989487083.25, ""), "-989,487,083", "no cents on a big number that isn't money");
        assert_eq!(tick(0.0002, 0.0001, 0.0004, "kg"), "0.0002 kg");
        assert_eq!(raw(1e-7), "0.0000001");
        let (ts, _) = ticks(7.0, 7.0, 5);
        assert!(ts.first().unwrap() < &7.0 && ts.last().unwrap() > &7.0, "all equal still has a range");
    }
}
