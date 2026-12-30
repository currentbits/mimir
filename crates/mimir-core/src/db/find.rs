//! Find anything (the app's ⌘K box): messages, tasks, memories, files, cards, trackers, meetings, routines and projects, in one
//! query. Only what's the person's own: their own chats as the Library sees them (`MY_CHATS`: no guest's chat, family
//! group, incognito or API token's chat; guest mode's conversations aren't a chat at all), the household's memories, their tasks, meetings and
//! projects. Looking is never recall: nothing here touches a memory's `access_count` or a chat's session.
//! A query is only words (never FTS or LIKE syntax): every word must match, the last one by its beginning, case and
//! accents aside ("cafe" finds "café").
use super::today::MY_CHATS;
use super::*;
use std::path::Path;
use std::time::{Duration, Instant};

/// What can be asked for, in the order the groups come back.
pub const FIND_KINDS: [&str; 9] = ["messages", "tasks", "memories", "files", "cards", "trackers", "meetings", "routines", "projects"];
/// A pasted paragraph is searched on its first words, not hundreds of them.
const MAX_WORDS: usize = 10;
/// Files: text read per file, in all per query, and the time spent reading, so a big folder costs little.
const FILE_READ: u64 = 64 * 1024;
const READ_BUDGET: u64 = 4 * 1024 * 1024;
const READ_TIME: Duration = Duration::from_millis(60);
/// Messages ranked per query: the newest matches (a word in thousands of messages is ranked among its latest ones).
const MESSAGES_RANKED: i64 = 500;
/// Meeting lines looked at, newest meetings first.
const MEETING_LINES: i64 = 200_000;
/// Text files by extension (contents searched); anything else by its name only.
const TEXT: [&str; 22] = [
    "md", "markdown", "txt", "text", "csv", "tsv", "json", "yaml", "yml", "toml", "ini", "log", "org", "rst", "html", "htm", "xml", "ics", "vcf", "tex", "srt", "vtt",
];

/// One thing found: enough to show it (what, whose bot, where, when, a plain excerpt) and to open it at its spot.
#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    /// message | task | memory | file | sent | card | tracker | meeting | routine | project
    pub kind: &'static str,
    /// The message, task, memory, card, tracker, meeting, routine or project (0 for files).
    pub id: i64,
    pub title: String,
    /// Plain text around the match (no Markdown, nothing Mimir wraps around a message).
    pub excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<i64>,
    /// When it was said, saved, changed or held (unix seconds; 0 if unknown). A message's time, for the jump to it.
    pub at: i64,
    /// A file's workspace (files.rs `root`) and path; a sent file's saved name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ws: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A meeting's matching line, by its time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    /// Only tracker summaries belong in search. The saved comparison stays in Library.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracker: Option<TrackerStatus>,
    /// you (a message you wrote), done, unconfirmed, paused, reminder, archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrackerStatus {
    pub unreviewed: i64,
    pub starred_changes: i64,
    pub failed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: &'static str,
    pub hits: Vec<Hit>,
    /// There's more than `hits` (ask again for this kind with a higher limit).
    pub more: bool,
}

/// Lower case without accents, like the search index's own folding (unicode61 with diacritics removed).
pub(crate) fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars().flat_map(char::to_lowercase).map(|c| match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ĥ' | 'ħ' => 'h',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĵ' => 'j',
        'ķ' => 'k',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' | 'ŧ' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ŵ' => 'w',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }).collect()
}

/// The words of a text with where each starts (bytes), split as the search index splits them.
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(move |w| (w.as_ptr() as usize - text.as_ptr() as usize, w))
}

/// What was typed, as folded words. `open`: the last one is matched by its beginning (no space or stop after it yet).
#[derive(Debug, PartialEq)]
pub(crate) struct Words {
    all: Vec<String>,
    open: bool,
}

impl Words {
    pub(crate) fn of(q: &str) -> Option<Self> {
        let mut all: Vec<String> = vec![];
        for (_, w) in tokens(q) {
            let w = fold(w);
            if !all.contains(&w) {
                all.push(w);
            }
        }
        let mut open = q.chars().last().is_some_and(char::is_alphanumeric);
        if all.len() > MAX_WORDS {
            all.truncate(MAX_WORDS);
            open = false;
        }
        // One letter alone would match nearly everything: the box waits for a second.
        if all.is_empty() || (all.len() == 1 && open && all[0].chars().count() < 2) {
            return None;
        }
        Some(Words { all, open })
    }

    /// The same words for the search index: each quoted (no syntax gets through), all required, the last a prefix.
    fn fts(&self) -> String {
        let n = self.all.len();
        self.all.iter().enumerate().map(|(i, w)| format!("\"{w}\"{}", if self.open && i + 1 == n { "*" } else { "" })).collect::<Vec<_>>().join(" ")
    }

    fn hit(&self, i: usize, word: &str) -> bool {
        if self.open && i + 1 == self.all.len() { word.starts_with(&self.all[i]) } else { word == self.all[i] }
    }

    /// Whether every word is in `text`: folded once, and only split into words when each is in it somewhere.
    fn matches(&self, text: &str) -> bool {
        let t = fold(text);
        if !self.all.iter().all(|w| t.contains(w.as_str())) {
            return false;
        }
        let words: Vec<&str> = tokens(&t).map(|(_, w)| w).collect();
        (0..self.all.len()).all(|i| words.iter().any(|w| self.hit(i, w)))
    }

    /// Whether every word is somewhere in these texts together (a task's title, notes and steps).
    fn matches_any(&self, texts: &[&str]) -> bool {
        self.matches(&texts.join("\n"))
    }

    /// Where the first word that matches starts in `text` (bytes), if any.
    fn first(&self, text: &str) -> Option<usize> {
        tokens(text).find(|(_, w)| {
            let w = fold(w);
            (0..self.all.len()).any(|i| self.hit(i, &w))
        }).map(|(at, _)| at)
    }

    /// A plain excerpt of `text` around its first match (its start if none).
    fn excerpt(&self, text: &str) -> String {
        excerpt(text, self.first(text).unwrap_or(0))
    }
}

/// Text without Markdown's marks, on one line.
fn plain(text: &str) -> String {
    let t: String = text.chars().map(|c| if matches!(c, '*' | '`' | '#' | '|' | '>' | '_' | '~') { ' ' } else { c }).collect();
    t.replace("[ ]", " ").replace("[x]", " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// About 180 characters of `text` around byte `at`, starting at a word, with … where it was cut.
fn excerpt(text: &str, at: usize) -> String {
    const BEFORE: usize = 50;
    const LEN: usize = 180;
    let at = (0..=at.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    let mut start = text[..at].char_indices().rev().nth(BEFORE - 1).map_or(0, |(i, _)| i);
    if start > 0 {
        // At the next word, not halfway into one.
        start = text[start..at].find(char::is_whitespace).map_or(start, |s| start + s);
    }
    let end = text[start..].char_indices().nth(LEN).map_or(text.len(), |(i, _)| start + i);
    let body = plain(&text[start..end]);
    format!("{}{body}{}", if start > 0 { "…" } else { "" }, if end < text.len() { "…" } else { "" })
}

/// A short line from a longer text (a routine's prompt as its name).
fn clip(text: &str, n: usize) -> String {
    let t = plain(text);
    match t.char_indices().nth(n) {
        Some((i, _)) => format!("{}…", t[..i].trim_end()),
        None => t,
    }
}

fn hit(kind: &'static str, id: i64, title: String, excerpt: String, at: i64) -> Hit {
    Hit { kind, id, title, excerpt, bot_id: None, chat_id: None, at, ws: None, path: None, ts: None, tracker: None, note: None }
}

/// Newer counts for more, gently: a year-old exact match still beats today's passing mention.
fn fresh(at: i64, t: i64) -> f64 {
    0.997f64.powf(((t - at).max(0) as f64) / 86400.0).max(0.3)
}

/// The first `limit` of `v`, and whether there were more.
fn cut(mut v: Vec<Hit>, limit: usize) -> (Vec<Hit>, bool) {
    let more = v.len() > limit;
    v.truncate(limit);
    (v, more)
}

impl Db {
    /// Search what's the person's own. `kinds` empty: all of `FIND_KINDS`. At most `limit` hits per kind (1–50).
    pub fn find(&self, query: &str, kinds: &[String], limit: usize) -> Result<Vec<Group>> {
        let Some(w) = Words::of(query) else { return Ok(vec![]) };
        let limit = limit.clamp(1, 50);
        let want = |k: &str| kinds.is_empty() || kinds.iter().any(|x| x == k);
        let mut out = vec![];
        for kind in FIND_KINDS.into_iter().filter(|k| want(k)) {
            let (hits, more) = match kind {
                "messages" => self.find_messages(&w, limit)?,
                "tasks" => cut(self.find_tasks(&w)?, limit),
                "memories" => self.find_memories(&w, limit)?,
                "files" => cut(self.find_files(&w, limit)?, limit),
                "cards" => cut(self.find_cards(&w)?, limit),
                "trackers" => cut(self.find_trackers(&w, limit)?, limit),
                "meetings" => cut(self.find_meetings(&w, limit)?, limit),
                "routines" => cut(self.find_routines(&w)?, limit),
                _ => cut(self.find_projects(&w)?, limit),
            };
            if !hits.is_empty() {
                out.push(Group { kind, hits, more });
            }
        }
        Ok(out)
    }

    /// One hit per message, by the words as the person sees them: a quoted reply, "[Scheduled …]", an attached file's text
    /// and a reply's file lines aren't what was said, so a match only there doesn't count.
    fn find_messages(&self, w: &Words, limit: usize) -> Result<(Vec<Hit>, bool)> {
        let rows: Vec<(i64, i64, i64, String, String, i64, f64)> = {
            let c = self.c();
            let mut st = c.prepare(&format!(
                // The person's own chats inside the cut-off: a guest's busy chat never crowds theirs out.
                "SELECT id, chat_id, bot_id, role, content, ts, score
                 FROM (SELECT m.id, m.chat_id, m.bot_id, m.role, m.content, m.ts, bm25(messages_fts) AS score
                       FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
                       WHERE messages_fts MATCH ?2 AND {MY_CHATS} ORDER BY messages_fts.rowid DESC LIMIT ?4)
                 ORDER BY score LIMIT ?3"
            ))?;
            st.query_map(params![crate::INCOGNITO_CHAT, w.fts(), (limit * 8).max(40) as i64, MESSAGES_RANKED], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
                .collect::<Result<_, _>>()?
        };
        let t = now();
        let mut v: Vec<(f64, Hit)> = rows
            .into_iter()
            .filter_map(|(id, chat, bot, role, content, ts, bm25)| {
                let said = if role == "user" { runs::plain_text(&content) } else { crate::chart::plain(&crate::files::split_sent(&content).0) };
                if !w.matches(&said) {
                    return None;
                }
                let mut h = hit("message", id, String::new(), w.excerpt(&said), ts);
                (h.bot_id, h.chat_id, h.note) = (Some(bot), Some(chat), (role == "user").then_some("you"));
                Some((-bm25 * fresh(ts, t), h))
            })
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(cut(v.into_iter().map(|x| x.1).collect(), limit))
    }

    /// Open and done tasks, by title, notes and steps: open ones first, then a title match, then the latest changed.
    fn find_tasks(&self, w: &Words) -> Result<Vec<Hit>> {
        type Row = (i64, String, String, String, String, Option<i64>, i64);
        let rows: Vec<Row> = {
            let c = self.c();
            let mut st = c.prepare("SELECT id, title, notes, steps, status, bot_id, updated_at FROM tasks")?;
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?.collect::<Result<_, _>>()?
        };
        let mut v: Vec<(bool, bool, Hit)> = rows
            .into_iter()
            .filter_map(|(id, title, notes, steps, status, bot, at)| {
                // Most don't match: their steps are only read for those that might.
                if !w.matches_any(&[&title, &notes, &steps]) {
                    return None;
                }
                let steps: Vec<TaskStep> = serde_json::from_str(&steps).unwrap_or_default();
                let steps = steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" · ");
                if !w.matches_any(&[&title, &notes, &steps]) {
                    return None;
                }
                let in_title = w.matches(&title);
                let more = [&notes, &steps].into_iter().find(|t| w.first(t).is_some()).map(|t| w.excerpt(t)).unwrap_or_else(|| clip(&notes, 160));
                let mut h = hit("task", id, title, more, at);
                (h.bot_id, h.note) = (bot, (status == "done").then_some("done"));
                Some((status == "done", !in_title, h))
            })
            .collect();
        v.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(b.2.at.cmp(&a.2.at)));
        Ok(v.into_iter().map(|x| x.2).collect())
    }

    /// Current memories (not replaced, not forgotten) of the person's own chats and the household. Read only: unlike a
    /// bot's search, finding one here isn't recalling it.
    fn find_memories(&self, w: &Words, limit: usize) -> Result<(Vec<Hit>, bool)> {
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT e.id, e.scope, e.title, e.body, e.created_at, e.bot_id, e.for_bot, e.tainted FROM entries_fts JOIN entries e ON e.id = entries_fts.rowid
             WHERE entries_fts MATCH ?2 AND e.superseded_by IS NULL AND e.invalid = 0
               AND (e.scope IN ('chat:0', ?3) OR e.scope IN (SELECT 'chat:' || chat_id FROM chats WHERE {MY_CHATS}))
             ORDER BY bm25(entries_fts, 3.0, 1.0) LIMIT ?4"
        ))?;
        let v: Vec<Hit> = st
            .query_map(params![crate::INCOGNITO_CHAT, w.fts(), crate::HOUSEHOLD, limit as i64 + 1], |r| {
                let (scope, body, bot, for_bot): (String, String, Option<i64>, i64) = (r.get(1)?, r.get(3)?, r.get(5)?, r.get(6)?);
                let mut h = hit("memory", r.get(0)?, r.get(2)?, w.excerpt(&body), r.get(4)?);
                h.chat_id = scope.strip_prefix("chat:").and_then(|s| s.parse().ok());
                h.bot_id = if for_bot != 0 { Some(for_bot) } else { bot };
                h.note = r.get::<_, bool>(7)?.then_some("unconfirmed");
                Ok(h)
            })?
            .collect::<Result<_, _>>()?;
        Ok(cut(v, limit))
    }

    fn find_cards(&self, w: &Words) -> Result<Vec<Hit>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT id, bot_id, chat_id, title, body, updated_at FROM cards WHERE {MY_CHATS} ORDER BY updated_at DESC"))?;
        let rows: Vec<(i64, i64, i64, String, String, i64)> =
            st.query_map([crate::INCOGNITO_CHAT], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter(|r| w.matches_any(&[&r.3, &r.4]))
            .map(|(id, bot, chat, title, body, at)| {
                let mut h = hit("card", id, title, w.excerpt(&body), at);
                (h.bot_id, h.chat_id) = (Some(bot), Some(chat));
                h
            })
            .collect())
    }

    /// Owner-only comparisons, including ones hidden from Today. Search titles only and stop
    /// after the extra match needed for "Show more". Never fetch the snapshot or issue text.
    fn find_trackers(&self, w: &Words, limit: usize) -> Result<Vec<Hit>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id,bot_id,title,checked,unreviewed,starred_changes,issue IS NOT NULL
             FROM trackers ORDER BY (unreviewed>0) DESC,checked DESC,id DESC",
        )?;
        let mut rows = st.query([])?;
        let mut hits = vec![];
        while let Some(row) = rows.next()? {
            let title = row.get_ref(2)?.as_str()?;
            if !w.matches(title) {
                continue;
            }
            let mut h = hit("tracker", row.get(0)?, title.to_owned(), String::new(), row.get(3)?);
            h.bot_id = Some(row.get(1)?);
            h.tracker = Some(TrackerStatus {
                unreviewed: row.get(4)?,
                starred_changes: row.get(5)?,
                failed: row.get(6)?,
            });
            hits.push(h);
            if hits.len() > limit {
                break;
            }
        }
        Ok(hits)
    }

    /// Routines of the person's own chats, by what they do; reminders (one-offs) too.
    fn find_routines(&self, w: &Words) -> Result<Vec<Hit>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT id, bot_id, chat_id, prompt, paused, once, next_fire FROM routines WHERE {MY_CHATS} ORDER BY paused, id DESC"))?;
        let rows: Vec<(i64, i64, i64, String, bool, bool, i64)> =
            st.query_map([crate::INCOGNITO_CHAT], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?.collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter(|r| w.matches(&r.3))
            .map(|(id, bot, chat, prompt, paused, once, next)| {
                // Its prompt is its name: an excerpt only when the name is cut short.
                let more = if plain(&prompt).chars().count() > 80 { w.excerpt(&prompt) } else { String::new() };
                let mut h = hit("routine", id, clip(&prompt, 80), more, if next >= IDLE { 0 } else { next });
                (h.bot_id, h.chat_id) = (Some(bot), Some(chat));
                h.note = if paused { Some("paused") } else if once { Some("reminder") } else { None };
                h
            })
            .collect())
    }

    /// Meetings by title, summary, notes and what was said, newest first; one hit each (a line's time when a line matched).
    fn find_meetings(&self, w: &Words, limit: usize) -> Result<Vec<Hit>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, title, started_at, summary, notes FROM meetings ORDER BY started_at DESC, id DESC")?;
        let meetings: Vec<(i64, String, i64, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
        let mut found: std::collections::HashMap<i64, Hit> = Default::default();
        for (id, title, at, summary, notes) in &meetings {
            if w.matches_any(&[title, summary, notes]) {
                let more = [summary, notes].into_iter().find(|t| w.first(t).is_some()).map(|t| w.excerpt(t)).unwrap_or_else(|| clip(summary, 160));
                found.insert(*id, hit("meeting", *id, title.clone(), more, *at));
            }
        }
        // What was said: the first line that has every word, for meetings not found already.
        let mut st = c.prepare(
            "SELECT l.meeting_id, l.ts, l.text FROM meeting_lines l JOIN meetings m ON m.id = l.meeting_id ORDER BY m.started_at DESC, l.meeting_id DESC, l.ts LIMIT ?1",
        )?;
        let mut rows = st.query([MEETING_LINES])?;
        while let Some(r) = rows.next()? {
            if found.len() > limit {
                break;
            }
            let id: i64 = r.get(0)?;
            if found.contains_key(&id) {
                continue;
            }
            let text: String = r.get(2)?;
            if w.matches(&text) {
                let Some((_, title, at, ..)) = meetings.iter().find(|m| m.0 == id) else { continue };
                let mut h = hit("meeting", id, title.clone(), w.excerpt(&text), *at);
                h.ts = Some(r.get(1)?);
                found.insert(id, h);
            }
        }
        let mut v: Vec<Hit> = found.into_values().collect();
        v.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        Ok(v)
    }

    /// Projects by name, objective, shared memory and their bots' answers; one hit each.
    fn find_projects(&self, w: &Words) -> Result<Vec<Hit>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, name, objective, memory, archived, updated_at FROM projects ORDER BY archived, updated_at DESC")?;
        let rows: Vec<(i64, String, String, String, bool, i64)> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<Result<_, _>>()?;
        let mut st = c.prepare("SELECT project_id, bot_id, prompt, answer, created_at FROM project_replies WHERE status = 'ok' ORDER BY id DESC LIMIT 5000")?;
        let replies: Vec<(i64, i64, String, String, i64)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<_, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, name, objective, memory, archived, at)| {
                let mut h = if w.matches_any(&[&name, &objective, &memory]) {
                    let more = [&objective, &memory].into_iter().find(|t| w.first(t).is_some()).map(|t| w.excerpt(t)).unwrap_or_else(|| clip(&objective, 160));
                    hit("project", id, name, more, at)
                } else {
                    let (_, bot, prompt, answer, when) = replies.iter().find(|r| r.0 == id && w.matches_any(&[&r.2, &r.3]))?;
                    let text = if w.first(answer).is_some() { answer } else { prompt };
                    let mut h = hit("project", id, name, w.excerpt(text), *when);
                    h.bot_id = Some(*bot);
                    h
                };
                h.note = archived.then_some("archived");
                Some(h)
            })
            .collect())
    }

    /// The Library's files (`files::library`, so each one found opens there): in the workspaces of the person's own chats
    /// and their bots' folders, by name and the text of text files, and files a bot sent to one of those chats, by name.
    /// Bytes and time spent reading are bounded.
    fn find_files(&self, w: &Words, limit: usize) -> Result<Vec<Hit>> {
        let own = crate::shelf::own_chats(self)?;
        let mut spaces: Vec<(i64, Option<i64>)> = own.iter().map(|c| (*c, None)).collect();
        spaces.extend(self.bots()?.iter().map(|b| (crate::files::bot_ws(b.id), Some(b.id))));
        let (start, mut budget) = (Instant::now(), READ_BUDGET);
        // (by name, changed, hit)
        let mut v: Vec<(bool, i64, Hit)> = vec![];
        for (ws, bot) in spaces {
            let root = crate::files::root(self, ws);
            for (rel, _, changed, size, _) in crate::files::library(self, ws) {
                let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                let by_name = w.matches(&rel);
                let text = (!by_name && is_text(&name) && size <= FILE_READ * 16 && budget > 0 && start.elapsed() < READ_TIME)
                    .then(|| read_head(&root.join(&rel), FILE_READ.min(budget)))
                    .flatten();
                if let Some(t) = &text {
                    budget = budget.saturating_sub(t.len() as u64);
                }
                let excerpt = match &text {
                    Some(t) if w.matches(t) => w.excerpt(t),
                    _ if by_name => rel.rsplit_once('/').map(|(dir, _)| dir.to_string()).unwrap_or_default(),
                    _ => continue,
                };
                let mut h = hit("file", 0, name, excerpt, changed);
                (h.ws, h.path, h.bot_id, h.chat_id) = (Some(ws), Some(rel), bot, bot.is_none().then_some(ws));
                v.push((by_name, changed, h));
            }
            if v.iter().filter(|x| x.0).count() > limit {
                break;
            }
        }
        // Files a bot sent: `sent-<chat>-<random>-<name>` in media/, for the person's own chats only.
        for e in std::fs::read_dir(self.dir().join("media")).into_iter().flatten().flatten() {
            let saved = e.file_name().to_string_lossy().to_string();
            let Some(chat) = crate::shelf::sent_chat(&saved).filter(|c| own.contains(c)) else { continue };
            let Some((_, shown)) = crate::files::sent_path(&self.dir(), chat, &saved) else { continue };
            if !w.matches(&shown) {
                continue;
            }
            let changed = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            let mut h = hit("sent", 0, shown, String::new(), changed);
            (h.chat_id, h.path) = (Some(chat), Some(saved));
            v.push((true, changed, h));
        }
        v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        Ok(v.into_iter().map(|x| x.2).collect())
    }
}

fn is_text(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| TEXT.contains(&ext.to_ascii_lowercase().as_str()))
}

/// The start of a text file, at most `max` bytes; None if it isn't text.
fn read_head(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let mut b = vec![];
    std::fs::File::open(path).ok()?.take(max).read_to_end(&mut b).ok()?;
    match String::from_utf8(b) {
        Ok(s) => Some(s),
        // Cut in the middle of a character: what came before it.
        Err(e) if e.utf8_error().error_len().is_none() => {
            let n = e.utf8_error().valid_up_to();
            Some(String::from_utf8_lossy(&e.into_bytes()[..n]).into_owned())
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HOUSEHOLD, INCOGNITO_CHAT};
    use std::collections::HashSet;

    /// A fresh database in a folder of its own (files live next to it).
    fn db() -> Db {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("mimir-find-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Db::open(&dir.join("mimir.db")).unwrap()
    }

    fn found(db: &Db, q: &str, kind: &str) -> Vec<Hit> {
        db.find(q, &[kind.to_string()], 50).unwrap().into_iter().flat_map(|g| g.hits).collect()
    }

    fn msg(db: &Db, bot: i64, chat: i64, role: &str, text: &str) -> i64 {
        db.log(bot, chat, role, text, None).unwrap();
        db.c().query_row("SELECT max(id) FROM messages", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_query_is_only_words() {
        let w = |q: &str| Words::of(q).map(|w| w.fts());
        assert_eq!(w("Call the bank"), Some("\"call\" \"the\" \"bank\"*".into()));
        assert_eq!(w("bank "), Some("\"bank\"".into()), "a space after it: the whole word");
        assert_eq!(w("\"x\" OR y* NEAR(a b) -c col:d"), Some("\"x\" \"or\" \"y\" \"near\" \"a\" \"b\" \"c\" \"col\" \"d\"*".into()), "operators are words");
        assert_eq!(w("50% off%"), Some("\"50\" \"off\"".into()), "LIKE's wildcards are nothing");
        assert_eq!(w("Café"), Some("\"cafe\"*".into()));
        assert_eq!(w("a"), None, "one letter alone waits for a second");
        assert_eq!(w("a b"), Some("\"a\" \"b\"*".into()));
        assert_eq!(w("?!… —"), None, "only punctuation");
        assert_eq!(w("🎉🎂"), None, "only emoji");
        assert_eq!(w("🎉 party"), Some("\"party\"*".into()));
        let long = "word ".repeat(10) + &(0..200).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ");
        assert_eq!(Words::of(&long).unwrap().all.len(), MAX_WORDS, "1,000 characters: the first words");
        assert!(Words::of(&"x".repeat(1000)).is_some());
    }

    #[test]
    fn every_word_must_match_the_last_by_its_beginning() {
        let w = Words::of("call ban").unwrap();
        assert!(w.matches("I need to call the Bank today"));
        assert!(!w.matches("calls to the bank"), "an earlier word is whole");
        assert!(!w.matches("call me"), "every word");
        assert!(Words::of("creme brul").unwrap().matches("Crème brûlée for dessert"), "accents aside");
        assert!(Words::of("CRÈME").unwrap().matches("creme"), "both ways");
        assert_eq!(excerpt("short", 0), "short");
        let long = format!("{} needle {}", "hay ".repeat(40), "straw ".repeat(60));
        let e = Words::of("needle").unwrap().excerpt(&long);
        assert!(e.starts_with('…') && e.ends_with('…') && e.contains("needle") && e.chars().count() < 200, "{e}");
        assert_eq!(plain("## **Bold** `code` - [x] done"), "Bold code - done");
    }

    #[test]
    fn messages_from_your_own_chats_only_without_what_mimir_wraps_around_them() {
        let db = db();
        db.pair(42, "Telegram me").unwrap();
        db.pair(43, "A guest").unwrap();
        db.chat_set_guest(43, true).unwrap();
        db.pair(-100, "Family").unwrap();
        db.chat_set_family(-100, true).unwrap();
        let mine = msg(&db, 1, 0, "user", "Book the dentist for Thursday");
        let tg = msg(&db, 1, 42, "assistant", "Your dentist is booked.\n[[file:sent-42-ab-dentist.pdf]]");
        msg(&db, 1, 43, "user", "dentist appointment for the guest");
        msg(&db, 1, -100, "user", "dentist for the kids");
        msg(&db, 1, INCOGNITO_CHAT, "user", "secret dentist");
        // Telegram guest mode: a conversation of its own, never a chat.
        let gm = db.guest_mode_conv(42).unwrap();
        msg(&db, 1, gm, "user", "dentist in guest mode");
        // Only in a quoted reply or a file's text: not what was said here.
        msg(&db, 1, 0, "user", "<replying_to_your_message>dentist booked</replying_to_your_message>\nthanks");
        msg(&db, 1, 0, "user", "here\n\n[Attached: notes.txt. Its text follows]\n<document name=\"notes.txt\">dentist</document>");
        let hits = found(&db, "dentist", "messages");
        let ids: HashSet<i64> = hits.iter().map(|h| h.id).collect();
        assert_eq!(ids, HashSet::from([mine, tg]), "{hits:#?}");
        let t = hits.iter().find(|h| h.id == tg).unwrap();
        assert_eq!((t.chat_id, t.bot_id, t.note, t.excerpt.as_str()), (Some(42), Some(1), None, "Your dentist is booked."));
        assert!(t.at > 0, "the time, for the jump");
        assert_eq!(hits.iter().find(|h| h.id == mine).unwrap().note, Some("you"));
        // Making the guest's chat yours brings its messages in (the same rule as Today).
        db.chat_set_guest(43, false).unwrap();
        assert_eq!(found(&db, "dentist", "messages").len(), 3);
    }

    #[test]
    fn current_memories_of_your_chats_and_the_household_and_looking_isnt_recall() {
        let db = db();
        db.pair(43, "A guest").unwrap();
        db.chat_set_guest(43, true).unwrap();
        db.household_ensure().unwrap();
        let mine = db.store("chat:0", "knowledge", "Passport", "Passport number ends in 4821, kept in the blue folder", "", None).unwrap();
        let home = db.store(HOUSEHOLD, "knowledge", "Wifi", "The passport photos are on the fridge", "", None).unwrap();
        db.store("chat:43", "knowledge", "Guest passport", "The guest's passport is Dutch", "", None).unwrap();
        let old = db.store("chat:0", "knowledge", "Passport office", "passport office opens at 9", "", None).unwrap();
        let now = db.store("chat:0", "knowledge", "Passport office", "the office opens at 10", "", Some(old)).unwrap();
        let gone = db.store("chat:0", "knowledge", "Old passport", "expired passport in the drawer", "", None).unwrap();
        db.forget("chat:0", gone).unwrap();
        let hits = found(&db, "passport", "memories");
        let ids: HashSet<i64> = hits.iter().map(|h| h.id).collect();
        assert_eq!(ids, HashSet::from([mine, home, now]), "the current version only; no guest's or forgotten memory: {hits:#?}");
        assert_eq!(hits.iter().find(|h| h.id == home).unwrap().chat_id, Some(crate::HOUSEHOLD_CHAT));
        let count = |id: i64| db.c().query_row("SELECT access_count, last_recalled IS NULL FROM entries WHERE id=?1", [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?))).unwrap();
        assert_eq!(count(mine), (0, true), "finding isn't recall");
        db.search_quiet("chat:0", 0, "passport", 10).unwrap();
        assert_eq!(count(mine), (0, true), "nor is the Memory page's own search box");
        db.search("chat:0", 0, "passport", 10).unwrap();
        assert_eq!(count(mine).0, 1, "a bot's search still counts");
    }

    #[test]
    fn tasks_cards_routines_meetings_and_projects() {
        let db = db();
        db.pair(43, "A guest").unwrap();
        db.chat_set_guest(43, true).unwrap();
        let open = db.task_save(&serde_json::json!({"title": "Renew the passport", "notes": "photos first"})).unwrap();
        let done = db.task_save(&serde_json::json!({"title": "Pay rent", "steps": [{"text": "check the passport fee", "done": true}]})).unwrap();
        db.task_save(&serde_json::json!({"id": done.id, "status": "done"})).unwrap();
        let tasks = found(&db, "passport", "tasks");
        assert_eq!(tasks.iter().map(|h| (h.id, h.note)).collect::<Vec<_>>(), vec![(open.id, None), (done.id, Some("done"))], "open first, steps count");
        assert_eq!(tasks[1].excerpt, "check the passport fee");

        let card = db.card_write(1, 0, "Shopping", "- [ ] oat milk\n- [ ] passport sleeve", false, false).unwrap();
        db.card_write(1, 43, "Guest list", "- [ ] passport sleeve", false, false).unwrap();
        assert_eq!(found(&db, "passport sleeve", "cards").iter().map(|h| h.id).collect::<Vec<_>>(), vec![card.id], "no guest's card");

        let r = db.routine_add(1, 0, "0 8 * * *", "Send me the morning brief: weather and calendar", false, None, false, Default::default()).unwrap();
        db.routine_add(1, 43, "0 8 * * *", "Send the guest a morning brief", false, None, false, Default::default()).unwrap();
        let rs = found(&db, "morning brief", "routines");
        assert_eq!(rs.iter().map(|h| (h.id, h.chat_id, h.bot_id)).collect::<Vec<_>>(), vec![(r.id, Some(0), Some(1))]);

        let m = db.meeting_save("Budget call", 100, 200, &[(110, "you".into(), "We agreed the café budget".into()), (120, "others".into(), "fine".into())]).unwrap();
        db.meeting_save("Standup", 300, 400, &[]).unwrap();
        let ms = found(&db, "cafe budget", "meetings");
        assert_eq!(ms.iter().map(|h| (h.id, h.ts)).collect::<Vec<_>>(), vec![(m, Some(110))], "a line, by its time, accents aside");
        db.meeting_notes(m, "Ask about the budget").unwrap();
        assert_eq!(found(&db, "budget", "meetings")[0].ts, None, "found by its notes: no line to go to");

        let p = db.project_save(&serde_json::json!({"name": "Kitchen", "objective": "A new kitchen by spring"})).unwrap();
        assert_eq!(found(&db, "kitchen spring", "projects").iter().map(|h| h.id).collect::<Vec<_>>(), vec![p.id]);
    }

    #[test]
    fn files_in_your_workspaces_by_name_and_text_never_through_a_link() {
        let db = db();
        db.pair(43, "A guest").unwrap();
        db.chat_set_guest(43, true).unwrap();
        crate::files::write(&db, 0, "Trips/lisbon.md", "Flight TP 1234 on Friday, hotel near Alfama", "create", false).unwrap();
        crate::files::write(&db, 0, "notes.md", "Nothing about it", "create", false).unwrap();
        crate::files::write(&db, 43, "guest.md", "The guest's Lisbon plans", "create", false).unwrap();
        crate::files::write(&db, crate::files::bot_ws(1), "lisbon-budget.csv", "item,cost", "create", false).unwrap();
        // A link out of the workspace, and a file there with the word: never read.
        let outside = db.dir().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret.md"), "lisbon secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, crate::files::root(&db, 0).join("linked")).unwrap();
        let hits = found(&db, "lisbon", "files");
        let paths: Vec<(Option<i64>, Option<String>)> = hits.iter().map(|h| (h.ws, h.path.clone())).collect();
        assert!(paths.contains(&(Some(0), Some("Trips/lisbon.md".into()))), "{hits:#?}");
        assert!(paths.contains(&(Some(crate::files::bot_ws(1)), Some("lisbon-budget.csv".into()))), "a bot's own folder");
        assert_eq!(hits.len(), 2, "no guest's file, nothing through a link: {hits:#?}");
        let by_text = found(&db, "alfama", "files");
        assert_eq!((by_text.len(), by_text[0].excerpt.as_str()), (1, "Flight TP 1234 on Friday, hotel near Alfama"));
        assert_eq!(by_text[0].chat_id, Some(0));
        // Files a bot sent: the chat's own, by the name it had.
        let media = db.dir().join("media");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("sent-0-ab12cd34-lisbon_map.pdf"), b"%PDF").unwrap();
        std::fs::write(media.join("sent-43-ab12cd34-lisbon_guest.pdf"), b"%PDF").unwrap();
        let sent: Vec<Hit> = found(&db, "lisbon map", "files");
        assert_eq!(sent.iter().map(|h| (h.kind, h.chat_id, h.path.as_deref())).collect::<Vec<_>>(), vec![("sent", Some(0), Some("sent-0-ab12cd34-lisbon_map.pdf"))]);
        assert!(found(&db, "lisbon guest", "files").is_empty(), "a guest chat's sent file");
        assert_eq!(crate::shelf::sent_chat("sent--100123-ab-x.pdf"), Some(-100123));
    }

    #[test]
    fn what_search_finds_the_library_opens() {
        let db = db();
        let (guest, api) = (43, 7_000_000_000_000_001);
        db.pair(guest, "A guest").unwrap();
        db.chat_set_guest(guest, true).unwrap();
        db.pair_api(api, "abc", "Chat API: speaker").unwrap();
        // A folder the person chose for a bot: their own files there are theirs, not Mimir's.
        let folder = db.dir().join("projects");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("tulip-mine.md"), "tulip").unwrap();
        db.c().execute("INSERT INTO bots(id, name, persona, workdir, created_at) VALUES (900, 'Dev', '', ?1, 1) ON CONFLICT DO NOTHING", [folder.display().to_string()]).unwrap();
        let ws = crate::files::bot_ws(900);
        for (chat, f) in [(0, "tulip.md"), (ws, "tulip-bot.md"), (guest, "tulip-guest.md"), (api, "tulip-api.md")] {
            crate::files::write(&db, chat, f, "tulip bulbs", "create", false).unwrap();
        }
        for chat in [0, guest, api] {
            db.card_write(1, chat, "Tulips", "- [ ] tulip bulbs", false, false).unwrap();
            db.store(&format!("chat:{chat}"), "knowledge", "Tulips", "tulip bulbs go in the shed", "", None).unwrap();
            db.routine_add(1, chat, "0 8 * * *", "Water the tulip bed", false, None, false, Default::default()).unwrap();
            msg(&db, 1, chat, "user", "plant the tulip bulbs");
        }
        for kind in ["messages", "memories", "cards", "routines"] {
            assert_eq!(found(&db, "tulip", kind).iter().map(|h| h.chat_id).collect::<Vec<_>>(), [Some(0)], "{kind}: not a guest's, nor an API token's chat");
        }
        let mut paths: Vec<String> = found(&db, "tulip", "files").into_iter().filter_map(|h| h.path).collect();
        paths.sort();
        assert_eq!(paths, ["tulip-bot.md", "tulip.md"], "in a chosen folder, only what Mimir wrote");
        for h in found(&db, "tulip", "files") {
            let r = crate::shelf::Ref::File { ws: h.ws.unwrap(), path: h.path.unwrap() };
            assert!(crate::shelf::find(&db, &db.dir(), &r).unwrap().is_some(), "{r:?}");
        }
    }

    #[test]
    fn a_reply_added_to_later_is_found_as_it_is_now() {
        let db = db();
        msg(&db, 1, 0, "assistant", "Booked the table.");
        db.amend_last_reply(1, 0, " (The osprey card is still waiting for you.)").unwrap();
        assert_eq!(found(&db, "osprey", "messages").len(), 1);
        db.c().execute("DELETE FROM messages", []).unwrap();
        db.c().execute_batch("INSERT INTO messages_fts(messages_fts) VALUES('integrity-check')").unwrap();
        assert!(found(&db, "table", "messages").is_empty());
    }

    #[test]
    fn a_busy_guest_chat_never_crowds_yours_out() {
        let db = db();
        db.pair(43, "A guest").unwrap();
        db.chat_set_guest(43, true).unwrap();
        let mine = msg(&db, 1, 0, "user", "the heron on the pond");
        {
            let mut c = db.c();
            let tx = c.transaction().unwrap();
            for i in 0..MESSAGES_RANKED + 100 {
                tx.execute("INSERT INTO messages(bot_id, chat_id, role, content, ts) VALUES (1, 43, 'user', ?1, 1)", [format!("heron {i}")]).unwrap();
            }
            tx.commit().unwrap();
        }
        assert_eq!(found(&db, "heron", "messages").iter().map(|h| h.id).collect::<Vec<_>>(), [mine]);
    }

    #[test]
    fn odd_input_never_errs() {
        let db = db();
        msg(&db, 1, 0, "user", "Let's meet at the café on 5th (2pm) — \"OK\"? 🎉");
        for q in ["\"", "\"\"", "'", "OR", "AND NOT", "*", "a*", "NEAR(", "col:x", "^x", "-x", "%", "_", "🎉", "x", "é", ".", "!!!", "\\", "'; DROP TABLE messages; --", &"z".repeat(1000), &"ab ".repeat(400)] {
            assert!(db.find(q, &[], 5).is_ok(), "{q}");
        }
        assert_eq!(found(&db, "cafe 5th", "messages").len(), 1);
        assert_eq!(found(&db, "\"ok\"", "messages").len(), 1, "quotes are just marks");
        assert_eq!(found(&db, "meet OR nothing", "messages").len(), 0, "OR is a word that has to be there");
        assert!(db.find("🎉", &[], 5).unwrap().is_empty());
    }

    /// 50,000 messages, 5,000 memories, 500 tasks and 300 files: a query answers in well under 150 ms. Run with
    /// `cargo test -p mimir-core --release find_is_fast -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn find_is_fast() {
        let db = db();
        let words = ["bank", "dentist", "lisbon", "invoice", "garden", "piano", "budget", "meeting", "passport", "school", "car", "rent", "flight", "doctor", "birthday", "gift"];
        let say = |i: usize| format!("{} about the {} and {} on day {i}", words[i % 16], words[(i / 16) % 16], words[(i / 7) % 16]);
        {
            let mut c = db.c();
            let tx = c.transaction().unwrap();
            for i in 0..50_000 {
                tx.execute("INSERT INTO messages(bot_id, chat_id, role, content, ts) VALUES (1, 0, ?1, ?2, ?3)", params![if i % 2 == 0 { "user" } else { "assistant" }, say(i), 1_700_000_000 + i as i64 * 60]).unwrap();
            }
            for i in 0..5_000 {
                tx.execute("INSERT INTO entries(scope, type, title, body, importance, created_at) VALUES ('chat:0', 'knowledge', ?1, ?2, 3, 1700000000)", params![format!("Note {i}"), say(i)]).unwrap();
            }
            for i in 0..500 {
                tx.execute("INSERT INTO tasks(title, notes, created_at, updated_at) VALUES (?1, ?2, 1, 1)", params![say(i), say(i + 1)]).unwrap();
            }
            tx.commit().unwrap();
        }
        for i in 0..300 {
            crate::files::write(&db, 0, &format!("notes/{}-{i}.md", words[i % 16]), &say(i).repeat(20), "create", false).unwrap();
        }
        for q in ["bank", "dentist lis", "garden piano bir", "zzz nothing", "ba", "invoice about the"] {
            let kinds: Vec<String> = FIND_KINDS.iter().map(|k| {
                let t = Instant::now();
                db.find(q, &[k.to_string()], 5).unwrap();
                format!("{k} {}", t.elapsed().as_millis())
            }).collect();
            let t = Instant::now();
            let n: usize = db.find(q, &[], 5).unwrap().iter().map(|g| g.hits.len()).sum();
            let ms = t.elapsed().as_millis();
            println!("{q:?}: {n} hits in {ms} ms ({})", kinds.join(", "));
            assert!(ms < 150, "{q}: {ms} ms");
        }
    }
}
