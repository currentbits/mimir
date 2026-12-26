//! Bot replies are Markdown; each messaging app wants its own dialect.
//! Telegram → rich-message HTML (Bot API 10.1), or HTML for parse_mode=HTML; Slack → mrkdwn; Signal → plain text.
//! Discord speaks Markdown already.
//! Covers what chat models write: paragraphs, lists, task lists, headings, quotes, code, tables, bold/italic, links.

#[derive(Debug, PartialEq)]
enum Block {
    Para(String),
    Heading(usize, String),
    Quote(String),
    Code(String),
    /// `start`: an ordered list's first number, so a list continued in a later part counts on.
    List { ordered: bool, start: usize, items: Vec<String> },
    /// The header row first.
    Table(Vec<Vec<String>>),
}

#[derive(Debug, PartialEq)]
enum Inline {
    Text(String),
    Code(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    Link(Vec<Inline>, String),
}

fn list_item(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("• ")) {
        return Some((false, rest));
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    let rest = &t[digits..];
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))).then(|| (true, &rest[2..]))
}

fn table_row(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    // ponytail: an escaped \| still splits the cell
    t.starts_with('|').then(|| t.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect())
}

fn blocks(md: &str) -> Vec<Block> {
    let lines: Vec<&str> = md.lines().collect();
    let mut out = vec![];
    let mut para: Vec<&str> = vec![];
    let flush = |para: &mut Vec<&str>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::Para(para.join("\n")));
            para.clear();
        }
    };
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim_start().starts_with("```") {
            flush(&mut para, &mut out);
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            out.push(Block::Code(code.join("\n")));
        } else if let Some(header) = table_row(line)
            && lines.get(i + 1).is_some_and(|l| l.contains('-') && l.trim().starts_with('|') && l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')))
        {
            flush(&mut para, &mut out);
            let mut rows = vec![header];
            i += 2;
            while let Some(row) = lines.get(i).and_then(|l| table_row(l)) {
                rows.push(row);
                i += 1;
            }
            out.push(Block::Table(rows));
            continue;
        } else if let Some(h) = line.trim_start().strip_prefix('#').map(|r| r.trim_start_matches('#')).filter(|r| r.starts_with(' ')) {
            flush(&mut para, &mut out);
            let level = line.trim_start().len() - h.len();
            out.push(Block::Heading(level.min(6), h.trim().into()));
        } else if let Some((ordered, _)) = list_item(line) {
            flush(&mut para, &mut out);
            let start = line.trim_start().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(1);
            let mut items: Vec<String> = vec![];
            while i < lines.len() {
                match list_item(lines[i]) {
                    Some((o, item)) if o == ordered => items.push(item.into()),
                    None if lines[i].starts_with("  ") && !lines[i].trim().is_empty() && !items.is_empty() => {
                        let last = items.last_mut().unwrap();
                        last.push(' ');
                        last.push_str(lines[i].trim());
                    }
                    _ => break,
                }
                i += 1;
            }
            out.push(Block::List { ordered, start, items });
            continue;
        } else if let Some(q) = line.strip_prefix('>') {
            flush(&mut para, &mut out);
            out.push(Block::Quote(q.trim_start().into()));
        } else if line.trim().is_empty() {
            flush(&mut para, &mut out);
        } else {
            para.push(line);
        }
        i += 1;
    }
    flush(&mut para, &mut out);
    out
}

/// Inline spans. Anything that doesn't close stays literal text.
fn inline(s: &str) -> Vec<Inline> {
    let c: Vec<char> = s.chars().collect();
    let mut out = vec![];
    let mut text = String::new();
    // A pattern not found after position x isn't found after any later position either: remembering that keeps long
    // text full of unmatched '[' or '*' linear instead of quadratic.
    let missed: std::cell::RefCell<std::collections::HashMap<Vec<char>, usize>> = Default::default();
    let find = |from: usize, pat: &[char]| {
        if missed.borrow().get(pat).is_some_and(|&m| from >= m) {
            return None;
        }
        let hit = (from..c.len().saturating_sub(pat.len() - 1)).find(|&j| c[j..j + pat.len()] == *pat);
        if hit.is_none() {
            let mut m = missed.borrow_mut();
            let e = m.entry(pat.to_vec()).or_insert(usize::MAX);
            *e = (*e).min(from);
        }
        hit
    };
    let mut i = 0;
    while i < c.len() {
        let push = |text: &mut String, out: &mut Vec<Inline>| {
            if !text.is_empty() {
                out.push(Inline::Text(std::mem::take(text)));
            }
        };
        let word_before = i > 0 && c[i - 1].is_alphanumeric();
        if c[i] == '`' && let Some(j) = find(i + 1, &['`']) {
            push(&mut text, &mut out);
            out.push(Inline::Code(c[i + 1..j].iter().collect()));
            i = j + 1;
        } else if c[i..].starts_with(&['*', '*']) && let Some(j) = find(i + 2, &['*', '*']).filter(|&j| j > i + 2) {
            push(&mut text, &mut out);
            out.push(Inline::Bold(inline(&c[i + 2..j].iter().collect::<String>())));
            i = j + 2;
        } else if (c[i] == '*' || (c[i] == '_' && !word_before))
            && c.get(i + 1).is_some_and(|n| !n.is_whitespace() && *n != c[i])
            && let Some(j) = find(i + 1, &[c[i]]).filter(|&j| j > i + 1 && (c[i] == '*' || !c.get(j + 1).is_some_and(|n| n.is_alphanumeric())))
        {
            push(&mut text, &mut out);
            out.push(Inline::Italic(inline(&c[i + 1..j].iter().collect::<String>())));
            i = j + 1;
        } else if c[i] == '['
            && let Some(close) = find(i + 1, &[']', '('])
            && let Some(end) = find(close + 2, &[')'])
            && c[close + 2..end].iter().collect::<String>().starts_with("http")
        {
            push(&mut text, &mut out);
            out.push(Inline::Link(inline(&c[i + 1..close].iter().collect::<String>()), c[close + 2..end].iter().collect()));
            i = end + 1;
        } else {
            text.push(c[i]);
            i += 1;
        }
    }
    if !text.is_empty() {
        out.push(Inline::Text(text));
    }
    out
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ---------------- Long replies in parts ----------------

/// A text's length as the chat apps count it: UTF-16 units (Telegram's count). Discord, Slack and WhatsApp count
/// characters, which is never more, so a part that fits here fits there too.
pub(crate) fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

fn fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// A Markdown reply in parts of at most `max` (len16), for apps that cap a message's length. It splits at blank lines
/// outside code blocks and fills each part with whole blocks. Only a block too long for one part is cut: at a line
/// break, else at a space outside a link, else (one huge word) where no link or escape is broken. A code block cut in
/// two closes in the first part and opens again, with its language, in the next; a cut table repeats its header. The
/// same text always gives the same parts: a send that failed part-way resumes after the parts that went.
pub fn pack(md: &str, max: usize) -> Vec<String> {
    let mut blocks: Vec<String> = vec![];
    let (mut cur, mut code) = (String::new(), false);
    for line in md.lines() {
        if fence(line) {
            code = !code;
        }
        if line.trim().is_empty() && !code {
            if !cur.is_empty() {
                blocks.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(line);
    }
    if !cur.is_empty() {
        blocks.push(cur);
    }
    let mut out: Vec<String> = vec![];
    for b in blocks {
        match out.last_mut() {
            Some(last) if len16(last) + 2 + len16(&b) <= max => {
                last.push_str("\n\n");
                last.push_str(&b);
            }
            _ => out.extend(cut(&b, max.max(40))),
        }
    }
    out
}

/// One block in pieces of at most `max`.
fn cut(block: &str, max: usize) -> Vec<String> {
    const CLOSE: &str = "\n```";
    let (mut out, mut rest, mut carry) = (vec![], block, String::new());
    loop {
        if len16(&carry) + len16(rest) <= max {
            out.push(format!("{carry}{rest}"));
            return out;
        }
        let room = max - len16(&carry) - CLOSE.len();
        // The longest start of `rest` within `room`, at a character boundary.
        let (mut end, mut n) = (0, 0);
        for (i, c) in rest.char_indices() {
            n += c.len_utf16();
            if n > room {
                break;
            }
            end = i + c.len_utf8();
        }
        let window = &rest[..end];
        let (piece, next) = if let Some(i) = window.rfind('\n').filter(|&i| i > 0) {
            (&rest[..i], &rest[i + 1..])
        } else {
            // One line: a space outside a link, else a hard cut that leaves links and escapes whole.
            let line = rest.split('\n').next().unwrap_or(rest);
            let links = links(line);
            let inside = |p: usize| links.iter().any(|&(a, b)| a < p && p < b);
            // Nor where the rest would start a quote, a heading, a list or a table: the next part would read it as one.
            let marker = |r: &str| {
                let n = r.trim_start_matches(|c: char| c.is_ascii_digit());
                r.starts_with(['>', '#', '-', '*', '+', '|', '`']) || (n.len() < r.len() && n.starts_with(['.', ')']))
            };
            match window.char_indices().rev().find(|&(i, c)| c == ' ' && i > 0 && !inside(i) && !marker(&rest[i + 1..])) {
                Some((i, _)) => (&rest[..i], &rest[i + 1..]),
                None => {
                    let mut at = end;
                    if let Some(&(a, _)) = links.iter().find(|&&(a, b)| a < at && at < b && a > 0) {
                        at = a;
                    }
                    // `&amp;` or a backslash escape stays in one piece.
                    if let Some(amp) = rest[..at].rfind('&').filter(|&a| at - a <= 8 && a > 0 && !rest[a..at].contains([';', ' ']) && rest[at..].chars().take(8).any(|c| c == ';')) {
                        at = amp;
                    }
                    while at > 1 && rest[..at].ends_with('\\') {
                        at -= 1;
                    }
                    (&rest[..at], &rest[at..])
                }
            }
        };
        let (mut piece, mut next) = (format!("{carry}{piece}"), next);
        // Where the piece ends: inside a code block (with its opening line), or inside a table (with its header).
        let (mut open, mut head): (Option<String>, Option<String>) = (None, None);
        let lines: Vec<&str> = piece.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if fence(l) {
                open = if open.is_some() { None } else { Some(l.trim().to_string()) };
                head = None;
            } else if open.is_none() && table_row(l).is_some() {
                if head.is_none() && lines.get(i + 1).is_some_and(|n| n.trim().starts_with('|') && n.contains('-') && n.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))) {
                    head = Some(format!("{l}\n{}\n", lines[i + 1]));
                }
            } else {
                head = None;
            }
        }
        // No empty code block on either side of the cut: one that ends right here is closed by its own line, and one
        // that has only just opened starts in the next part.
        let (first, after) = next.split_once('\n').unwrap_or((next, ""));
        let mut opened = None;
        if open.is_some() && fence(first) {
            (open, next) = (None, after);
            piece.push_str(CLOSE);
        } else if open.is_some() && piece.lines().next_back().is_some_and(fence) {
            piece.truncate(piece.trim_end().rfind('\n').unwrap_or(0));
            opened = open.take();
        }
        let table_goes_on = next.lines().next().is_some_and(|l| table_row(l).is_some());
        carry = match (open.as_ref().or(opened.as_ref()), head) {
            (Some(o), _) => format!("{o}\n"),
            (None, Some(h)) if table_goes_on => h,
            _ => String::new(),
        };
        if open.is_some() {
            piece.push_str(CLOSE);
        }
        if !piece.trim().is_empty() {
            out.push(piece);
        }
        if next.is_empty() {
            return out;
        }
        // A header too long to repeat isn't: every piece must make headway.
        if len16(&carry) > max / 2 {
            carry.clear();
        }
        rest = next;
    }
}

/// Where the Markdown links `[label](http…)` in a line are (byte ranges).
fn links(line: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(a) = line[from..].find('[').map(|i| i + from) {
        let Some(mid) = line[a..].find("](").map(|i| i + a) else { break };
        let Some(b) = line[mid..].find(')').map(|i| i + mid + 1) else { break };
        if line[mid + 2..].starts_with("http") {
            out.push((a, b));
            from = b;
        } else {
            from = a + 1;
        }
    }
    out
}

/// A reply as Slack parts of at most `max` characters each, after conversion: packed with headroom, and a part that
/// still grew past `max` (escapes add up) packed again, smaller.
pub fn slack_parts(md: &str, max: usize) -> Vec<String> {
    fn go(md: &str, room: usize, max: usize, out: &mut Vec<String>) {
        for p in pack(md, room) {
            let s = slack(&p);
            let n = len16(&s);
            if n <= max {
                out.push(s);
            } else if room > 200 {
                go(&p, (room * max / n).min(room - 100), max, out);
            } else {
                // Can't happen (an escape grows text five times at most), but never a part over the cap.
                let c: Vec<char> = s.chars().collect();
                out.extend(c.chunks(max / 2).map(|x| x.iter().collect::<String>()));
            }
        }
    }
    let mut out = vec![];
    go(md, max * 9 / 10, max, &mut out);
    out
}

// ---------------- Telegram (HTML) ----------------

fn tg_inline(v: &[Inline]) -> String {
    v.iter()
        .map(|x| match x {
            Inline::Text(t) => esc(t),
            Inline::Code(t) => format!("<code>{}</code>", esc(t)),
            Inline::Bold(v) => format!("<b>{}</b>", tg_inline(v)),
            Inline::Italic(v) => format!("<i>{}</i>", tg_inline(v)),
            Inline::Link(v, url) => format!("<a href=\"{}\">{}</a>", esc(url).replace('"', "&quot;"), tg_inline(v)),
        })
        .collect()
}

fn tg_block(b: &Block) -> String {
    match b {
        Block::Para(t) => tg_inline(&inline(t)),
        Block::Heading(_, t) => format!("<b>{}</b>", tg_inline(&inline(t))),
        Block::Quote(t) => format!("<blockquote>{}</blockquote>", tg_inline(&inline(t))),
        Block::Code(t) => format!("<pre>{}</pre>", esc(t)),
        Block::List { ordered, start, items } => items
            .iter()
            .enumerate()
            .map(|(n, it)| format!("{} {}", if *ordered { format!("{}.", n + start) } else { "•".into() }, tg_inline(&inline(it))))
            .collect::<Vec<_>>()
            .join("\n"),
        Block::Table(rows) => rows.iter().map(|r| r.iter().map(|c| tg_inline(&inline(c))).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n"),
    }
}

/// A rich message's HTML (sendRichMessage). Only tags made here: text is escaped, so a reply can't embed media
/// (<img>, <video>, <tg-map>…), which Telegram would fetch from its URL unclicked, nor buttons of its own.
pub fn telegram_rich(md: &str) -> String {
    let items = |items: &[String]| -> String {
        items
            .iter()
            .map(|it| match it.strip_prefix("[ ] ").map(|r| (false, r)).or_else(|| it.strip_prefix("[x] ").or_else(|| it.strip_prefix("[X] ")).map(|r| (true, r))) {
                Some((done, rest)) => format!("<li><input type=\"checkbox\"{}>{}</li>", if done { " checked" } else { "" }, tg_inline(&inline(rest))),
                None => format!("<li>{}</li>", tg_inline(&inline(it))),
            })
            .collect()
    };
    let cells = |row: &[String], tag: &str| -> String { format!("<tr>{}</tr>", row.iter().map(|c| format!("<{tag}>{}</{tag}>", tg_inline(&inline(c)))).collect::<String>()) };
    blocks(md)
        .iter()
        .map(|b| match b {
            Block::Para(t) => format!("<p>{}</p>", tg_inline(&inline(t)).replace('\n', "<br>")),
            Block::Heading(n, t) => format!("<h{n}>{}</h{n}>", tg_inline(&inline(t))),
            Block::Quote(t) => format!("<blockquote>{}</blockquote>", tg_inline(&inline(t))),
            Block::Code(t) => format!("<pre>{}</pre>", esc(t)),
            Block::List { ordered: true, items: v, .. } => format!("<ol>{}</ol>", items(v)),
            Block::List { ordered: false, items: v, .. } => format!("<ul>{}</ul>", items(v)),
            Block::Table(rows) => format!("<table bordered>{}{}</table>", cells(&rows[0], "th"), rows[1..].iter().map(|r| cells(r, "td")).collect::<String>()),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Telegram HTML, packed into messages of at most `max` chars, split only between blocks.
pub fn telegram(md: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for b in blocks(md).iter().map(tg_block) {
        match out.last_mut() {
            Some(last) if last.chars().count() + b.chars().count() + 2 <= max => {
                last.push_str("\n\n");
                last.push_str(&b);
            }
            _ => out.push(b),
        }
    }
    out
}

/// Our Telegram HTML back to readable plain text (fallback when Telegram rejects the markup).
pub fn html_to_plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

// ---------------- Slack (mrkdwn) ----------------

fn slack_inline(v: &[Inline]) -> String {
    v.iter()
        .map(|x| match x {
            Inline::Text(t) => esc(t),
            Inline::Code(t) => format!("`{}`", esc(t)),
            Inline::Bold(v) => format!("*{}*", slack_inline(v)),
            Inline::Italic(v) => format!("_{}_", slack_inline(v)),
            // A link's address can't close the <…|…> early (and smuggle in <!channel>).
            Inline::Link(v, url) => format!("<{}|{}>", url.replace('<', "%3C").replace('>', "%3E").replace('|', "%7C"), slack_inline(v).replace('|', "¦")),
        })
        .collect()
}

pub fn slack(md: &str) -> String {
    blocks(md)
        .iter()
        .map(|b| match b {
            Block::Para(t) => slack_inline(&inline(t)),
            Block::Heading(_, t) => format!("*{}*", slack_inline(&inline(t))),
            Block::Quote(t) => format!("> {}", slack_inline(&inline(t))),
            Block::Code(t) => format!("```{}```", esc(t)),
            Block::List { ordered, start, items } => items
                .iter()
                .enumerate()
                .map(|(n, it)| format!("{} {}", if *ordered { format!("{}.", n + start) } else { "•".into() }, slack_inline(&inline(it))))
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Table(rows) => rows.iter().map(|r| r.iter().map(|c| slack_inline(&inline(c))).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n"),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

// ---------------- Plain text (Signal) ----------------

fn plain_inline(v: &[Inline]) -> String {
    v.iter()
        .map(|x| match x {
            Inline::Text(t) | Inline::Code(t) => t.clone(),
            Inline::Bold(v) | Inline::Italic(v) => plain_inline(v),
            Inline::Link(v, url) => match plain_inline(v) {
                t if t == *url => t,
                t => format!("{t} ({url})"),
            },
        })
        .collect()
}

/// Readable text without markup, for apps that show none (Signal): links keep their address.
pub fn plain(md: &str) -> String {
    blocks(md)
        .iter()
        .map(|b| match b {
            Block::Para(t) | Block::Heading(_, t) => plain_inline(&inline(t)),
            Block::Quote(t) => format!("> {}", plain_inline(&inline(t))),
            Block::Code(t) => t.clone(),
            Block::List { ordered, start, items } => items
                .iter()
                .enumerate()
                .map(|(n, it)| format!("{} {}", if *ordered { format!("{}.", n + start) } else { "•".into() }, plain_inline(&inline(it))))
                .collect::<Vec<_>>()
                .join("\n"),
            Block::Table(rows) => rows.iter().map(|r| r.iter().map(|c| plain_inline(&inline(c))).collect::<Vec<_>>().join(" | ")).collect::<Vec<_>>().join("\n"),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text() {
        let s = plain(REPLY);
        assert!(s.starts_with("Today\n\nTwo things:\n\n1. Send Acme the invoice — due <today> & soon."), "{s}");
        assert!(s.contains("Dr. Lee (https://lee.example/book?a=1&b=2)"), "{s}");
        assert!(s.contains("• snake_case_names stay as is") && s.ends_with("let x = a < b;"), "{s}");
    }

    const REPLY: &str = "## Today\nTwo things:\n\n1. **Send Acme** the `invoice` — due <today> & soon.\n2. Book the dentist (see [Dr. Lee](https://lee.example/book?a=1&b=2)).\n\n- snake_case_names stay *as is*\n\n> remember the umbrella\n\n```\nlet x = a < b;\n```";

    #[test]
    fn long_unmatched_text_stays_fast() {
        let t = std::time::Instant::now();
        let _ = super::telegram(&"[".repeat(100_000), 4000);
        let _ = super::telegram(&"*a ".repeat(50_000), 4000);
        assert!(t.elapsed().as_millis() < 1500, "took {:?}", t.elapsed());
    }

    /// #244: a long reply is cut between blocks; a block too long for one part at a line break, a space outside a link,
    /// or where no link or escape breaks. A cut code block closes and opens again with its language; a cut table repeats
    /// its header; nothing is lost and the same text always gives the same parts.
    #[test]
    fn long_replies_are_packed_whole() {
        let words = |v: &[String]| v.iter().flat_map(|p| p.split_whitespace().filter(|w| !w.starts_with("```")).map(String::from)).collect::<Vec<_>>();
        let code: String = (0..100).map(|i| format!("    let value_{i:03} = compute({i}); // step\n")).collect();
        let md = format!("Here is the fix, explained in a few words.\n\n```rust\n{code}```\n\nThat's all: run the tests after.");
        assert!(code.len() > 2_500);
        let parts = pack(&md, 1900);
        assert!(parts.len() >= 2, "{parts:?}");
        for p in &parts {
            assert!(len16(p) <= 1900, "{}", len16(p));
            assert_eq!(p.lines().filter(|l| fence(l)).count() % 2, 0, "balanced fences: {p}");
            let last = p.lines().rev().find(|l| l.trim() != "```").unwrap();
            assert!(md.lines().any(|l| l == last), "ends where a line ends, not mid-word: {p}");
        }
        assert!(parts[1].starts_with("```rust\n"), "opens again with its language: {}", &parts[1][..40]);
        let orig = md.split_whitespace().filter(|w| !w.starts_with("```")).map(String::from).collect::<Vec<_>>();
        assert_eq!(words(&parts), orig, "joined, the parts are the reply");
        assert_eq!(pack(&md, 1900), parts, "the same parts every time");
        assert_eq!(pack("", 1900), Vec::<String>::new());
        assert_eq!(pack("a\n\nb", 1900), vec!["a\n\nb"]);

        // No empty code block where the cut lands next to a fence, whatever the lengths; the code and what follows it all go.
        for n in 1..120 {
            for md in [format!("Look:\n```rust\n{}\n```\nand then the rest of it", "abc ".repeat(n)), format!("```\n{}\n```\n{}", "x".repeat(n), "tail ".repeat(20))] {
                let parts = pack(&md, 100);
                for p in &parts {
                    let l: Vec<&str> = p.lines().collect();
                    assert!(len16(p) <= 100 && l.iter().filter(|l| fence(l)).count() % 2 == 0, "{n}: {p:?}");
                    assert!(!l.windows(2).any(|w| w[0].starts_with("```") && w[1] == "```"), "an empty code block, {n}: {parts:?}");
                }
                let bare = |s: &str| s.lines().filter(|l| !fence(l)).collect::<String>().replace(char::is_whitespace, "");
                assert_eq!(parts.iter().map(|p| bare(p)).collect::<String>(), bare(&md), "{n}");
            }
        }

        // One long paragraph of links: cut at a space, never inside [a label](address).
        let para: String = (0..120).map(|i| format!("see [the page number {i}](https://example.com/p/{i}?a=1&b=2) and")).collect::<Vec<_>>().join(" ");
        let parts = pack(&para, 500);
        for p in &parts {
            assert!(len16(p) <= 500 && links(p).len() == p.matches('[').count() && !p.ends_with(' '), "{p}");
        }
        assert_eq!(words(&parts), para.split_whitespace().map(String::from).collect::<Vec<_>>());
        // One huge word: cut where no escape breaks.
        let word = "x&amp;".repeat(200);
        for p in pack(&word, 100) {
            assert!(len16(&p) <= 100 && p.starts_with('x') && p.ends_with(';'), "{p}");
        }
        // A table: each part keeps its header, and Slack numbers a cut list on.
        let table = format!("| Day | Plan |\n|---|---|\n{}", (0..60).map(|i| format!("| day {i} | plan for day {i} |\n")).collect::<String>());
        let parts = pack(&table, 400);
        assert!(parts.len() > 2 && parts.iter().all(|p| p.starts_with("| Day | Plan |\n|---|---|\n")), "{parts:?}");
        let list: String = (1..=80).map(|i| format!("{i}. item number {i}\n")).collect();
        let s = slack_parts(&list, 500);
        assert!(s.len() > 1 && s[1].starts_with(&format!("{}. item", s[0].lines().count() + 1)), "{}", s[1]);
        // Emoji count twice, as Telegram counts them.
        assert_eq!(len16("👍a"), 3);
        assert!(pack(&"👍 ".repeat(1000), 100).iter().all(|p| len16(p) <= 100));
    }

    /// #244: Slack parts fit Slack's cap after conversion, however much escaping grows them, and a link stays whole.
    #[test]
    fn slack_parts_fit_after_conversion() {
        let md = format!("{}\n\n{}", "a < b & c > d ".repeat(400), (0..80).map(|i| format!("[label {i}](https://example.com/{i})")).collect::<Vec<_>>().join(" "));
        let parts = slack_parts(&md, 2900);
        assert!(parts.len() > 1);
        for p in &parts {
            assert!(len16(p) <= 2900, "{}", len16(p));
            assert_eq!(p.matches("<https://").count(), p.matches('>').count(), "links whole: {p}");
        }
        assert_eq!(slack_parts(&md, 2900), parts);
    }

    #[test]
    fn slack_links_cant_ping() {
        let out = super::slack("[x](http://a><!channel>)");
        assert!(!out.contains("<!channel>"), "{out}");
    }

    #[test]
    fn telegram_html() {
        let html = telegram(REPLY, 4000).join("\n---\n");
        assert_eq!(
            html,
            "<b>Today</b>\n\nTwo things:\n\n\
             1. <b>Send Acme</b> the <code>invoice</code> — due &lt;today&gt; &amp; soon.\n\
             2. Book the dentist (see <a href=\"https://lee.example/book?a=1&amp;b=2\">Dr. Lee</a>).\n\n\
             • snake_case_names stay <i>as is</i>\n\n\
             <blockquote>remember the umbrella</blockquote>\n\n\
             <pre>let x = a &lt; b;</pre>"
        );
    }

    #[test]
    fn telegram_splits_between_blocks() {
        let md = format!("{}\n\n{}", "a".repeat(30), "b".repeat(30));
        assert_eq!(telegram(&md, 40), vec!["a".repeat(30), "b".repeat(30)]);
        assert_eq!(telegram(&md, 100).len(), 1);
    }

    #[test]
    fn telegram_rich_html() {
        let html = telegram_rich(REPLY);
        assert!(html.starts_with("<h2>Today</h2>\n<p>Two things:</p>\n<ol><li><b>Send Acme</b>"), "{html}");
        assert!(html.contains("<blockquote>remember the umbrella</blockquote>\n<pre>let x = a &lt; b;</pre>"), "{html}");
        let t = telegram_rich("| Day | **Plan** |\n|---|:-:|\n| Mon | gym |\nafter\n\n- [ ] milk\n- [x] eggs");
        assert_eq!(
            t,
            "<table bordered><tr><th>Day</th><th><b>Plan</b></th></tr><tr><td>Mon</td><td>gym</td></tr></table>\n<p>after</p>\n\
             <ul><li><input type=\"checkbox\">milk</li><li><input type=\"checkbox\" checked>eggs</li></ul>"
        );
        assert_eq!(telegram("| a | b |\n|---|---|\n| 1 | 2 |", 4000), vec!["a | b\n1 | 2"], "flattened where rich isn't available");
        // What the model writes can't become media Telegram fetches, nor a button.
        let evil = telegram_rich("![x](https://evil.example/?d=secret) <img src=\"https://evil.example\"> <tg-button type=\"callback_data\" data=\"y\">ok</tg-button>");
        assert!(!evil.contains("<img") && !evil.contains("<tg-button"), "{evil}");
    }

    #[test]
    fn slack_mrkdwn() {
        let s = slack(REPLY);
        assert!(s.starts_with("*Today*\n\nTwo things:"), "{s}");
        assert!(s.contains("1. *Send Acme* the `invoice` — due &lt;today&gt; &amp; soon."), "{s}");
        assert!(s.contains("<https://lee.example/book?a=1&b=2|Dr. Lee>"), "{s}");
        assert!(s.contains("• snake_case_names stay _as is_"), "{s}");
        assert!(s.contains("```let x = a &lt; b;```"), "{s}");
    }

    #[test]
    fn plain_fallback() {
        let html = telegram("**a** < b & [x](https://e.x/?q=1&r=2)", 4000).remove(0);
        assert_eq!(html_to_plain(&html), "a < b & x");
    }

    #[test]
    fn unclosed_markers_stay_literal() {
        assert_eq!(telegram("2 * 3 = 6 and a ** b", 4000), vec!["2 * 3 = 6 and a ** b"]);
        assert_eq!(telegram("price is $5 [not a link]", 4000), vec!["price is $5 [not a link]"]);
    }
}
