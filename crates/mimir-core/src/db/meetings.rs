use super::*;

impl Db {
    pub fn meeting_save(&self, title: &str, started: i64, ended: i64, lines: &[(i64, String, String)]) -> Result<i64> {
        let mut c = self.c();
        let tx = c.transaction()?;
        tx.execute("INSERT INTO meetings(title, started_at, ended_at) VALUES (?1,?2,?3)", params![title.trim(), started, ended])?;
        let id = tx.last_insert_rowid();
        for (ts, who, text) in lines {
            tx.execute("INSERT INTO meeting_lines(meeting_id, ts, who, text) VALUES (?1,?2,?3,?4)", params![id, ts, who, text])?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Meetings, newest first: (id, title, started, ended, words).
    pub fn meetings(&self) -> Result<Vec<serde_json::Value>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT m.id, m.title, m.started_at, m.ended_at, (SELECT coalesce(sum(length(text) - length(replace(text, ' ', '')) + 1), 0) FROM meeting_lines l WHERE l.meeting_id = m.id), m.notes, m.speakers, m.attendees, m.summary
             FROM meetings m ORDER BY m.id DESC LIMIT 200",
        )?;
        let v = st
            .query_map([], |r| Ok(serde_json::json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "started_at": r.get::<_, i64>(2)?, "ended_at": r.get::<_, i64>(3)?, "words": r.get::<_, i64>(4)?, "notes": r.get::<_, String>(5)?, "speakers": serde_json::from_str::<serde_json::Value>(&r.get::<_, String>(6)?).unwrap_or_default(), "attendees": serde_json::from_str::<serde_json::Value>(&r.get::<_, String>(7)?).unwrap_or_default(), "summary": r.get::<_, String>(8)?})))?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// One meeting's lines, in order.
    pub fn meeting_lines(&self, id: i64) -> Result<Vec<(i64, String, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT ts, who, text FROM meeting_lines WHERE meeting_id=?1 ORDER BY ts, id")?;
        let v = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// A line transcribed during a meeting that's still going (saved as it comes, so nothing is lost if the app quits).
    pub fn meeting_line(&self, id: i64, ts: i64, who: &str, text: &str) -> Result<()> {
        let c = self.c();
        c.execute("INSERT INTO meeting_lines(meeting_id, ts, who, text) VALUES (?1,?2,?3,?4)", params![id, ts, who, text])?;
        c.execute("UPDATE meetings SET ended_at=max(ended_at, ?2) WHERE id=?1", params![id, now()])?;
        Ok(())
    }

    pub fn meeting_update(&self, id: i64, title: Option<&str>, ended: Option<i64>) -> Result<bool> {
        let c = self.c();
        Ok(c.execute("UPDATE meetings SET title=coalesce(?2, title), ended_at=coalesce(?3, ended_at) WHERE id=?1", params![id, title.map(str::trim), ended])? > 0)
    }

    /// The other side's lines, (line id, ts), for telling speakers apart.
    pub fn meeting_others(&self, id: i64) -> Result<Vec<(i64, i64)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id, ts FROM meeting_lines WHERE meeting_id=?1 AND who LIKE 'others%' ORDER BY ts, id")?;
        let v = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Who said each line, once speakers are told apart ("others:2").
    pub fn meeting_relabel(&self, labels: &[(i64, String)]) -> Result<()> {
        let mut c = self.c();
        let tx = c.transaction()?;
        for (line, who) in labels {
            tx.execute("UPDATE meeting_lines SET who=?2 WHERE id=?1", params![line, who])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn meeting_summary(&self, id: i64, summary: &str) -> Result<bool> {
        Ok(self.c().execute("UPDATE meetings SET summary=?2 WHERE id=?1", params![id, summary.trim()])? > 0)
    }

    pub fn meeting_attendees(&self, id: i64, names: &[String]) -> Result<bool> {
        Ok(self.c().execute("UPDATE meetings SET attendees=?2 WHERE id=?1", params![id, serde_json::to_string(names)?])? > 0)
    }

    /// Name a speaker ("others:2" → "Sam"); an empty name forgets it.
    pub fn meeting_speaker(&self, id: i64, key: &str, name: &str) -> Result<bool> {
        let c = self.c();
        let cur: String = c.query_row("SELECT speakers FROM meetings WHERE id=?1", [id], |r| r.get(0))?;
        let mut map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&cur).unwrap_or_default();
        if name.trim().is_empty() {
            map.remove(key);
        } else {
            map.insert(key.into(), name.trim().into());
        }
        Ok(c.execute("UPDATE meetings SET speakers=?2 WHERE id=?1", params![id, serde_json::Value::Object(map).to_string()])? > 0)
    }

    /// What the person jotted down during the meeting (their own words: what mattered to them).
    pub fn meeting_notes(&self, id: i64, notes: &str) -> Result<bool> {
        Ok(self.c().execute("UPDATE meetings SET notes=?2 WHERE id=?1", params![id, notes])? > 0)
    }

    pub fn has_meetings(&self) -> bool {
        self.c().query_row("SELECT EXISTS(SELECT 1 FROM meeting_lines)", [], |r| r.get(0)).unwrap_or(false)
    }

    /// Lines that mention `query` (any case), newest meetings first: (meeting id, title, started, ts, who, text).
    #[allow(clippy::type_complexity)]
    pub fn meeting_search(&self, query: &str, limit: usize) -> Result<Vec<(i64, String, i64, i64, String, String)>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT m.id, m.title, m.started_at, l.ts, l.who, l.text FROM meeting_lines l JOIN meetings m ON m.id = l.meeting_id
             WHERE instr(lower(l.text), lower(?1)) > 0 ORDER BY m.started_at DESC, l.ts LIMIT ?2",
        )?;
        let v = st.query_map(params![query.trim(), limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn meeting_delete(&self, id: i64) -> Result<bool> {
        let mut conn = self.c();
        let c = conn.transaction()?;
        c.execute("DELETE FROM meeting_marks WHERE meeting_id=?1", [id])?;
        c.execute("DELETE FROM meeting_lines WHERE meeting_id=?1", [id])?;
        c.execute("DELETE FROM settings WHERE key=?1", [format!("meeting_follow:{id}")])?;
        let deleted = c.execute("DELETE FROM meetings WHERE id=?1", [id])? > 0;
        c.commit()?;
        Ok(deleted)
    }
}

/// Something said in a meeting that someone has to do: an action item or a promise from the summary.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Commitment {
    /// Stable across visits (and a summary written again with the same line): what the choice is remembered by.
    pub key: String,
    pub text: String,
    /// Who it's on, as the summary names them ("" = it doesn't say).
    pub who: String,
    /// Yours: you said you'd do it (or the summary says it's on you).
    pub mine: bool,
    /// What you chose: "" (not yet), "mine" (a reminder for you), "theirs" (the bot checks on it), "ignore".
    pub chose: String,
    pub routine_id: Option<i64>,
    pub bot_id: Option<i64>,
}

const COMMIT_HEADS: [&str; 10] = ["action", "to do", "todo", "promise", "commit", "next step", "follow-up", "follow up", "owner", "who does what"];
const ME: [&str; 8] = ["me", "i", "you", "my", "mine", "yours", "your", "myself"];

/// The action items and promises in a meeting summary: list lines under a heading about them. The summary is the
/// bot's free text, so this reads the common shapes ("**Sam**: send the deck", "Send the deck (Sam)", "Sam — …").
pub fn commitments(summary: &str) -> Vec<Commitment> {
    let mut out: Vec<Commitment> = vec![];
    let (mut under, mut mine_here) = (false, false);
    for raw in summary.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let item = ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "- ", "* ", "+ ", "• "].iter().find_map(|p| line.strip_prefix(p)).or_else(|| {
            let d = line.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
            (d > 0 && d <= 2).then(|| line[d..].strip_prefix(". ").or_else(|| line[d..].strip_prefix(") "))).flatten()
        });
        let Some(item) = item else {
            // A heading: markdown, bold on its own line, or a line ending in a colon.
            let h = line.trim_start_matches('#').trim().trim_matches('*').trim_matches('_').trim().trim_end_matches(':').to_lowercase();
            let heading = line.starts_with('#') || (line.starts_with("**") && line.ends_with("**")) || line.ends_with(':');
            if heading {
                under = COMMIT_HEADS.iter().any(|k| h.contains(k));
                let w: Vec<&str> = h.split(|c: char| !c.is_alphanumeric()).collect();
                mine_here = under && (w.iter().any(|x| ME.contains(x)) && h.contains("promise") || w.contains(&"my") || w.contains(&"your") || w.contains(&"yours"));
            }
            continue;
        };
        if !under {
            continue;
        }
        let (who, text) = owner(item.trim());
        if text.chars().filter(|c| c.is_alphanumeric()).count() < 4 {
            continue;
        }
        let me = ME.contains(&who.to_lowercase().as_str());
        let words: Vec<String> = text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
        let says_mine = words.first().is_some_and(|w| w == "i" || w == "you") || words.windows(2).any(|w| w[0] == "i" && ["will", "ll", "promised", "said"].contains(&w[1].as_str()));
        let key = format!("{:016x}", fnv(&words.join(" ")));
        if out.iter().any(|c| c.key == key) {
            continue;
        }
        out.push(Commitment {
            key,
            mine: me || (who.is_empty() && (mine_here || says_mine)),
            who: if me { String::new() } else { who },
            text,
            chose: String::new(),
            routine_id: None,
            bot_id: None,
        });
    }
    out
}

/// Split "**Sam**: send the deck" / "Sam: …" / "… (Sam)" / "… — Sam" / "Owner: Sam" into (who, what).
fn owner(item: &str) -> (String, String) {
    let clean = |s: &str| s.replace("**", "").replace("__", "").trim().trim_matches(|c: char| c == ':' || c == '-' || c == '—' || c == '–').trim().to_string();
    let name_like = |s: &str| {
        let s = clean(s);
        let n = s.split_whitespace().count();
        (1..=3).contains(&n) && s.len() <= 30 && !s.contains(['.', ',']) && s.chars().next().is_some_and(|c| c.is_uppercase() || ME.contains(&s.to_lowercase().as_str()))
    };
    if let Some((a, b)) = item.split_once(':')
        && name_like(a)
        && !b.trim().is_empty()
    {
        let a = clean(a);
        if !["owner", "who", "due", "note"].contains(&a.to_lowercase().as_str()) {
            return (a, clean(b));
        }
    }
    if let Some(open) = item.rfind('(')
        && item.trim_end().ends_with(')')
    {
        let inner = item[open + 1..item.trim_end().len() - 1].trim_start_matches("owner:").trim_start_matches("Owner:");
        if name_like(inner) {
            return (clean(inner), clean(&item[..open]));
        }
    }
    for dash in [" — ", " – ", " - "] {
        if let Some((a, b)) = item.rsplit_once(dash)
            && name_like(b)
        {
            return (clean(b), clean(a));
        }
    }
    (String::new(), clean(item))
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

impl Db {
    /// A meeting's commitments, with what you chose for each (kept per meeting, so coming back never adds them twice).
    pub fn meeting_commitments(&self, id: i64) -> Result<Vec<Commitment>> {
        let summary: String = self.c().query_row("SELECT summary FROM meetings WHERE id=?1", [id], |r| r.get(0)).optional()?.context("no such meeting")?;
        let chose = self.meeting_choices(id)?;
        Ok(commitments(&summary)
            .into_iter()
            .map(|mut c| {
                if let Some(v) = chose.get(&c.key) {
                    c.chose = v["chose"].as_str().unwrap_or("").into();
                    c.routine_id = v["routine_id"].as_i64();
                    c.bot_id = v["bot_id"].as_i64();
                }
                c
            })
            .collect())
    }

    fn meeting_choices(&self, id: i64) -> Result<serde_json::Map<String, serde_json::Value>> {
        Ok(self.setting(&format!("meeting_follow:{id}"))?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
    }

    /// Remember what you chose for one commitment ("" forgets it). Choose first, then make the reminder and choose
    /// again with its id. Returns false if it was already chosen: the first click wins, so two can't make two reminders.
    pub fn meeting_choose(&self, id: i64, key: &str, chose: &str, routine_id: Option<i64>, bot_id: Option<i64>) -> Result<bool> {
        if !["", "mine", "theirs", "ignore"].contains(&chose) {
            bail!("choose mine, theirs or ignore");
        }
        let mut c = self.c();
        let tx = c.transaction()?;
        let k = format!("meeting_follow:{id}");
        let cur: Option<String> = tx.query_row("SELECT value FROM settings WHERE key=?1", [&k], |r| r.get(0)).optional()?;
        let mut map: serde_json::Map<String, serde_json::Value> = cur.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if chose.is_empty() {
            map.remove(key);
        } else if let Some(v) = map.get_mut(key) {
            // Filling in the reminder made for a choice already kept; any other second choice loses.
            if v["chose"] != chose || !v["routine_id"].is_null() || routine_id.is_none() {
                return Ok(false);
            }
            v["routine_id"] = routine_id.into();
            v["bot_id"] = bot_id.into();
        } else {
            map.insert(key.into(), serde_json::json!({"chose": chose, "routine_id": routine_id, "bot_id": bot_id, "at": now()}));
        }
        tx.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![k, serde_json::Value::Object(map).to_string()],
        )?;
        tx.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summarys_commitments_are_read_once_and_chosen_once() {
        let summary = "## Decisions\n- Ship on Friday\n\n## Action items\n- **Sam**: send the deck to finance\n- Book the venue (Priya)\n- Draft the press note — me\n- Chase legal about the contract\n\n**What you promised**\n1. Call the plumber about the leak\n\n## Notes\n- The budget is fine\n";
        let c = commitments(summary);
        let got: Vec<(&str, &str, bool)> = c.iter().map(|c| (c.who.as_str(), c.text.as_str(), c.mine)).collect();
        assert_eq!(
            got,
            [
                ("Sam", "send the deck to finance", false),
                ("Priya", "Book the venue", false),
                ("", "Draft the press note", true),
                ("", "Chase legal about the contract", false),
                ("", "Call the plumber about the leak", true),
            ],
            "decisions and notes aren't commitments"
        );
        // The same line written again (other case, other bullet) is the same commitment.
        assert_eq!(commitments("Action items:\n* Sam: Send the deck to finance.")[0].key, c[0].key);
        assert_eq!(commitments("I'll book a room.\n- not under a heading").len(), 0);

        let p = std::env::temp_dir().join(format!("mimir-meet-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let d = Db::open(&p).unwrap();
        let id = d.meeting_save("Launch", 100, 400, &[]).unwrap();
        d.meeting_summary(id, summary).unwrap();
        let k = c[0].key.clone();
        assert!(d.meeting_choose(id, &k, "theirs", None, None).unwrap());
        assert!(!d.meeting_choose(id, &k, "mine", None, None).unwrap(), "the first choice wins: no second reminder");
        assert!(d.meeting_choose(id, &k, "theirs", Some(7), Some(1)).unwrap(), "its reminder filled in");
        assert!(!d.meeting_choose(id, &k, "theirs", Some(8), Some(1)).unwrap(), "only once");
        let mc = d.meeting_commitments(id).unwrap();
        assert_eq!((mc[0].chose.as_str(), mc[0].routine_id, mc[1].chose.as_str()), ("theirs", Some(7), ""));
        assert!(d.meeting_choose(id, &k, "", None, None).unwrap());
        assert_eq!(d.meeting_commitments(id).unwrap()[0].chose, "");
        assert!(d.meeting_choose(id, &k, "later", None, None).is_err());
        d.meeting_delete(id).unwrap();
        assert_eq!(d.setting(&format!("meeting_follow:{id}")).unwrap(), None);
        let _ = std::fs::remove_file(&p);
    }
}
