//! Secrets kept out of what Mimir says (#303). A bot that reads a password or a key in an email, a page or a tool
//! result can repeat it; this hides it, in one place, before a reply or a routine's result is saved, shown in the app or
//! sent to a chat app, a webhook or a digest: API keys and tokens (shapes, see `shapes`), sign-in tokens (JWTs), private
//! keys, app passwords and authenticator keys named as such, and anything a saved login holds.
//! Each becomes a short placeholder; the run log says that something was hidden and what kind, never the value.
//!
//! Saved logins are compared without keeping them: their values are read from the secret store once (and again only
//! after a login changes), and kept in memory as keyed hashes (SHA-256 under a key made at startup) of each value and
//! of its beginnings, so every message doesn't ask the keychain again and no copy of a password sits in memory.
//!
//! And the addresses that are secrets themselves (a private calendar link, a tool server with its key in the path):
//! `site` cuts one to what an error may show.

use crate::db::Db;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Shortest saved password hidden in replies: shorter ones are ordinary words and numbers too often.
const MIN_LOGIN: usize = 6;

/// What a reply says in place of a secret.
pub fn placeholder() -> &'static str {
    crate::say::tr("•••• (a secret, not shown)")
}

/// Text with its secrets hidden, and what kinds were (for the run log; never the values).
pub struct Masked {
    pub text: String,
    pub hidden: Vec<&'static str>,
}

/// Hide every secret in `text`.
pub fn mask(db: &Db, text: &str) -> Masked {
    let mut spans = shapes(text);
    spans.extend(logins(db, text).into_iter().map(|r| (r, LOGIN)));
    if spans.is_empty() {
        return Masked { text: text.to_string(), hidden: vec![] };
    }
    spans.sort_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let (mut out, mut at, mut hidden) = (String::with_capacity(text.len()), 0, vec![]);
    for (r, why) in spans {
        if !hidden.contains(&why) {
            hidden.push(why);
        }
        // Overlapping finds are one secret.
        if r.end <= at {
            continue;
        }
        if r.start >= at {
            out.push_str(&text[at..r.start]);
            out.push_str(placeholder());
        }
        at = r.end;
    }
    out.push_str(&text[at..]);
    Masked { text: out, hidden }
}

/// Text that is still being written (a streamed draft, in a chat app or the app): what's safe to show now. A secret
/// can arrive in pieces, so the end that could still turn out to be one waits for more: a word that begins like a key, a
/// saved login's beginning, a private key not yet closed, the rest of a line that names an authenticator key, and what
/// may be an app password (it comes in four words).
pub fn draft(db: &Db, text: &str) -> String {
    settled(db, text, true)
}

/// What was written when a reply was stopped: nothing more comes, so only an end that may be a secret cut short is
/// left off (a key's or a saved login's beginning, an unclosed private key, what may be an app password).
pub fn stopped(db: &Db, text: &str) -> String {
    settled(db, text, false)
}

fn settled(db: &Db, text: &str, writing: bool) -> String {
    let mut cut = text.len();
    // The word at the end, if it's a key's beginning. While it's being written the first letter of one counts too ("s"
    // may become "sk-…"); once stopped, only what is clearly one.
    let word = text.rfind(splits).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let (last, key) = (&text[word..], &text[word + lead(text, word)..]);
    let begins = |w: &str, p: &str| w.starts_with(p) || (writing && !w.is_empty() && p.starts_with(w));
    if KEY_PREFIXES.iter().chain(&["eyJ", "SG.", "otpauth"]).any(|p| begins(key, p)) || begins(last, "-----BEGIN") {
        cut = word;
    }
    // An authenticator link, up to a space; a Telegram token, from its number and colon on.
    let run = text.rfind(char::is_whitespace).unwrap_or(0);
    if let Some(i) = ["otpauth:", "otpauth-"].iter().filter_map(|p| text[run..].find(p)).min() {
        cut = cut.min(run + i);
    }
    if text[..word].ends_with(':')
        && let Some(i) = bot_number(text, word - 1)
    {
        cut = cut.min(i);
    }
    if let Some(b) = text.rfind("-----BEGIN")
        && !text[b..].contains("-----END")
    {
        cut = cut.min(b);
    }
    let line = text.rfind('\n').map_or(0, |i| i + 1);
    let (after_password, after_otp) = text[..line].rsplit('\n').find(|l| !between(l)).map_or((false, false), label);
    if let Some(from) = if after_otp { Some(0) } else { keyword_end(&text[line..], OTP_WORDS) } {
        // Being written: the rest of the line waits. Stopped: only an end that looks like (part of) a key is left off.
        if writing {
            cut = cut.min(line + from);
        } else if let Some(i) = base32_tail(&text[line + from..]) {
            cut = cut.min(line + from + i);
        }
    }
    if let Some(start) = app_password_tail(&text[line..], after_password, writing) {
        cut = cut.min(line + start);
    }
    // What it is may only be said after it ("JBSW… is your 2FA secret"): what has the shape of one waits for its line.
    let shape = base32_key(&text[line..]).into_iter().chain(app_password(&text[line..], false)).map(|r| r.start).min();
    if let Some(i) = shape.or_else(|| if writing { capitals_tail(&text[line..]).or_else(|| dashed_tail(&text[line..], false)) } else { None }) {
        cut = cut.min(line + i);
    }
    if let Some(start) = login_tail(db, text) {
        cut = cut.min(start);
    }
    mask(db, &text[..cut]).text
}

/// `looks_secret`'s shapes: a reason when `text` has a key, token, private key, app password or authenticator key in it.
pub(crate) fn shaped(text: &str) -> Option<&'static str> {
    shapes(text).first().map(|(_, why)| *why)
}

/// The scheme and host of an address (and its port), for an error about it: the path and query can be the secret.
pub fn site(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) if u.host_str().is_some() => format!("{}://{}{}", u.scheme(), u.host_str().unwrap_or(""), u.port().map(|p| format!(":{p}")).unwrap_or_default()),
        _ => "that address".into(),
    }
}

const KEY: &str = "what looks like an API key or token";
const JWT: &str = "what looks like a sign-in token";
const PRIVATE_KEY: &str = "a private key";
const APP_PASSWORD: &str = "an app password";
const OTP: &str = "an authenticator key";
const LOGIN: &str = "one of your saved logins";

/// Beginnings of keys and tokens services hand out (OpenAI and Anthropic, Stripe, Slack, GitHub, GitLab, AWS, Google,
/// Hugging Face, npm, PyPI, SendGrid): a word that starts with one and is long enough is one.
const KEY_PREFIXES: [&str; 22] = [
    "sk-", "sk_live_", "rk_live_", "sk_test_", "xoxb-", "xoxp-", "xoxa-", "xoxs-", "xapp-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-", "AKIA",
    "ASIA", "AIza", "hf_", "npm_", "pypi-",
];
/// Lines that may give an app password, in the languages Mimir speaks (and German). A password in plain words ("the wifi
/// password is …") isn't hidden: it's often just what was asked for (or made up on request), and there's no way to see it
/// after all.
const PASSWORD_WORDS: &[&str] = &["password", "passwd", "passcode", "passphrase", "wachtwoord", "passwort", "kennwort"];
/// Lines that give an authenticator key.
const OTP_WORDS: &[&str] = &["setup key", "secret key", "authenticator", "2fa", "totp", "otp secret", "otp key", "two-factor"];

/// Secrets found by their shape, as byte ranges of `text` with what each is.
fn shapes(text: &str) -> Vec<(Range<usize>, &'static str)> {
    let mut out = vec![];
    for w in words(text) {
        let s = &text[w.clone()];
        let sendgrid = s.starts_with("SG.") && s.len() >= 60 && s.matches('.').count() == 2;
        if key_shaped(s) || sendgrid {
            out.push((w, KEY));
        } else if jwt(s) {
            out.push((w, JWT));
        }
    }
    // A Telegram bot token: the bot's number, a colon, 35 characters (in the API's addresses right after "bot").
    for (i, _) in text.match_indices(':') {
        let key = text[i + 1..].bytes().take_while(|b| b.is_ascii_alphanumeric() || b"_-".contains(b)).count();
        if key == 35
            && let Some(start) = bot_number(text, i)
        {
            out.push((start..i + 1 + key, KEY));
        }
    }
    // An authenticator link, all of it (its key is in the query).
    for (i, _) in text.match_indices("otpauth").filter(|(i, m)| ["://", "-migration://"].iter().any(|p| text[i + m.len()..].starts_with(p))) {
        let end = text[i..].find(|c: char| c.is_whitespace() || "\"'`<>)]".contains(c)).map_or(text.len(), |e| i + e);
        out.push((i..end, OTP));
    }
    // A private key, from its first line to its last (or to the end, when it's cut off).
    let mut from = 0;
    while let Some(b) = text[from..].find("-----BEGIN ").map(|i| from + i) {
        let head_end = text[b + 11..].find("-----").map(|i| b + 11 + i);
        let Some(head_end) = head_end.filter(|&e| text[b..e].contains("PRIVATE KEY")) else {
            from = b + 11;
            continue;
        };
        let end = text[head_end..].find("-----END ").and_then(|i| text[head_end + i + 9..].find("-----").map(|j| head_end + i + 9 + j + 5)).unwrap_or(text.len());
        out.push((b..end, PRIVATE_KEY));
        from = end;
    }
    // Lines that say what they give (an app password, an authenticator key), and the line after one that ends in a colon.
    let (mut start, mut after) = (0, (false, false));
    for line in text.split_inclusive('\n') {
        if (after.0 || keyword_end(line, PASSWORD_WORDS).is_some())
            && let Some(r) = app_password(line, after.0)
        {
            out.push((start + r.start..start + r.end, APP_PASSWORD));
        }
        if (after.1 || keyword_end(line, OTP_WORDS).is_some())
            && let Some(r) = base32_key(line)
        {
            out.push((start + r.start..start + r.end, OTP));
        }
        if !between(line) {
            after = label(line);
        }
        start += line.len();
    }
    out
}

/// Whether a line announces what the next one gives ("**Setup key:**"): an app password, an authenticator key.
fn label(line: &str) -> (bool, bool) {
    let l = line.trim_end_matches(|c: char| c.is_whitespace() || "*_".contains(c));
    (l.ends_with(':') && keyword_end(l, PASSWORD_WORDS).is_some(), l.ends_with(':') && keyword_end(l, OTP_WORDS).is_some())
}

/// A line that can stand between a label and what it gives: an empty one, or the fence of a code block.
fn between(line: &str) -> bool {
    line.trim().is_empty() || line.trim_start().starts_with("```")
}

/// Where the 8 to 10 digits right before the colon at `colon` start (a Telegram bot's number).
fn bot_number(text: &str, colon: usize) -> Option<usize> {
    let n = text[..colon].bytes().rev().take_while(u8::is_ascii_digit).count();
    (8..=10).contains(&n).then_some(colon - n)
}

/// What a key can't have in it: where one word ends and the next begins (in an address too: "?key=AIza…&v=2").
fn splits(c: char) -> bool {
    !(c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// How much of the word at `at` comes before a key in it: markdown's "_", and what's left of an escape ("%3Dghp_…" in an
/// address, "\\nghp_…" in JSON).
fn lead(text: &str, at: usize) -> usize {
    let w = &text[at..];
    let escape = match text[..at].chars().next_back() {
        Some('%') if w.len() >= 2 && w.bytes().take(2).all(|b| b.is_ascii_hexdigit()) => 2,
        Some('\\') if w.starts_with(['n', 't', 'r']) => 1,
        _ => 0,
    };
    w.len() - w[escape..].trim_start_matches(['_', '.']).len()
}

/// Words of `text`, without what ends a sentence or is markdown's around them.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut start = None;
    for (i, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
        match (start, splits(c)) {
            (None, false) => start = Some(i),
            (Some(s), true) => {
                let w = text[s..i].trim_end_matches('.');
                let lead = lead(text, s);
                // The closing one of markdown's _…_ isn't the key's.
                let w = if w.starts_with('_') { w.trim_end_matches('_') } else { w };
                if lead < w.len() {
                    out.push(s + lead..s + w.len());
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// A word that starts like a service's key and is long enough to be one. AWS ids are exactly 20 capitals and digits, and
/// Hugging Face and npm tokens letters and digits only, so "ASIAN-CUISINE-GUIDE" or "hf_hub_download_helper" aren't; an
/// "sk-" key has a long unbroken part, so "sk-learn-pipeline-example" isn't.
fn key_shaped(s: &str) -> bool {
    let Some(p) = KEY_PREFIXES.iter().find(|p| s.starts_with(**p)) else { return false };
    let rest = &s[p.len()..];
    match *p {
        "AKIA" | "ASIA" => s.len() == 20 && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()),
        "hf_" | "npm_" => rest.len() >= 30 && rest.bytes().all(|b| b.is_ascii_alphanumeric()),
        "pypi-" => s.len() >= 50 && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "sk-" => s.len() >= 20 && rest.split(['-', '.']).any(|p| p.len() >= 16),
        _ => s.len() >= 20 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
    }
}

/// A JSON Web Token: three (or five) base64url parts, the first a JSON object's ("eyJ").
fn jwt(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    s.starts_with("eyJ")
        && s.len() >= 40
        && matches!(parts.len(), 3 | 5)
        && parts[..2].iter().all(|p| p.len() >= 10)
        && parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

/// Where the first of `keywords` ends in `line`, as a word of its own (not "check_password" or "passwords.rs").
fn keyword_end(line: &str, keywords: &[&str]) -> Option<usize> {
    // ASCII only (the keywords are): other letters can change length, and with it every position after them.
    let lower = line.to_ascii_lowercase();
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
    keywords
        .iter()
        .filter_map(|k| {
            lower.match_indices(k).find(|(i, _)| edge(lower[..*i].chars().next_back()) && edge(lower[i + k.len()..].chars().next())).map(|(i, _)| i + k.len())
        })
        .min()
}

/// Where what a line gives as its password may start: after each ":", "=" or "is" that follows the keyword
/// ("app password for my laptop: …"), past spaces and quotes. On a line that doesn't say it's an app password, only right
/// after the keyword ("password: …", not "password rules: …"), and "is" doesn't count.
fn password_starts(line: &str) -> Vec<usize> {
    let Some(end) = keyword_end(line, PASSWORD_WORDS) else { return vec![] };
    let app = line[..end].to_ascii_lowercase().contains("app");
    let mut out = vec![];
    for (i, c) in line[end..].char_indices().map(|(i, c)| (end + i, c)) {
        let after = if ":=".contains(c) && (app || line[end..i].chars().all(|c| c.is_whitespace() || "\"'`*".contains(c))) {
            i + 1
        } else if app && c.is_whitespace() && ["is", "ist"].iter().any(|w| line[i + c.len_utf8()..].split(|c: char| !c.is_alphanumeric()).next() == Some(*w)) {
            line[i + c.len_utf8()..].find(|c: char| !c.is_alphanumeric()).map_or(line.len(), |n| i + c.len_utf8() + n)
        } else {
            continue;
        };
        out.push(line[after..].find(|c: char| !(c.is_whitespace() || ":=\"'`*".contains(c))).map_or(line.len(), |n| after + n));
    }
    out
}

/// Everyday four-letter words. An app password's letters are random, so one of these in a group means it's a sentence
/// ("an app password is what lets your mail app …"); a real one has one by chance about once in 1,500.
const EVERYDAY: &[&str] = &[
    "also", "been", "both", "code", "does", "each", "from", "give", "have", "here", "into", "just", "keep", "kept", "know", "less", "like", "long", "made", "mail", "make", "many", "more",
    "most", "must", "need", "next", "once", "only", "open", "over", "same", "save", "sent", "show", "sign", "some", "such", "sure", "take", "than", "that", "them", "then", "they",
    "this", "type", "used", "very", "want", "were", "what", "when", "will", "with", "work", "your", "deze", "door", "geen", "heel", "jouw", "kunt", "maar", "meer", "moet", "naar", "niet",
    "voor", "waar", "zijn", "eine", "oder", "sind", "wird",
];

/// The first place on a line where something can be given, past spaces, quotes and list marks.
fn line_start(line: &str) -> usize {
    line.find(|c: char| !(c.is_whitespace() || "\"'`*_->".contains(c))).unwrap_or(line.len())
}

/// Google's and Apple's app passwords: four groups of four letters. With spaces ("abcd efgh ijkl mnop") only right where
/// the password is given, with dashes ("abcd-efgh-ijkl-mnop") anywhere on the line. `after`: the line before
/// said it.
fn app_password(line: &str, after: bool) -> Option<Range<usize>> {
    let b = line.as_bytes();
    let at = |i: usize, sep: u8| {
        b.len() >= i + 19
            && (0..4).all(|g| {
                let group = &b[i + g * 5..i + g * 5 + 4];
                group.iter().all(u8::is_ascii_lowercase) && (g == 3 || b[i + g * 5 + 4] == sep) && !EVERYDAY.iter().any(|w| w.as_bytes() == group)
            })
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
            && b.get(i + 19).is_none_or(|c| !c.is_ascii_alphanumeric())
    };
    let starts = password_starts(line).into_iter().chain(after.then(|| line_start(line)));
    let i = starts.into_iter().find(|&i| at(i, b' ')).or_else(|| (0..b.len()).find(|&i| at(i, b'-')))?;
    Some(i..i + 19)
}

/// Where an app password may be on its way at the end of `line`: one to four groups, all but the last of four letters.
/// A first group alone counts only while it's being written.
fn app_password_tail(line: &str, after: bool, writing: bool) -> Option<usize> {
    if !after && keyword_end(line, PASSWORD_WORDS).is_none() {
        return None;
    }
    let starts = password_starts(line).into_iter().chain(after.then(|| line_start(line)));
    starts.into_iter().find(|&i| groups(&line[i..], ' ', writing)).or_else(|| dashed_tail(line, !writing))
}

/// Where the last word starts if it's the beginning of an app password with dashes; `second`: only with a second group.
fn dashed_tail(line: &str, second: bool) -> Option<usize> {
    let i = line.rfind(|c: char| !(c.is_ascii_lowercase() || c == '-')).map_or(0, |i| i + line[i..].chars().next().map_or(1, char::len_utf8));
    (line[i..].contains('-') || !second).then_some(i).filter(|&i| groups(&line[i..], '-', !second))
}

/// Whether `s` can be the beginning of an app password: one (if `first` will do) to four groups, all but the last whole.
fn groups(s: &str, sep: char, first: bool) -> bool {
    // Five are too many already: no need to look at the rest of a long line.
    let groups: Vec<&str> = s.trim_end().split(sep).take(5).collect();
    let n = groups.len();
    let lower = groups.iter().all(|g| g.len() <= 4 && g.bytes().all(|b| b.is_ascii_lowercase()) && !EVERYDAY.contains(g));
    lower && !groups[0].is_empty() && n <= 4 && (n > 1 || first) && groups[..n - 1].iter().all(|g| g.len() == 4)
}

/// Letters and digits of base32, as an authenticator key has them.
fn b32(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphabetic() || (b'2'..=b'7').contains(&b))
}

/// Letters and digits both.
fn mixed(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().any(|b| b.is_ascii_alphabetic())
}

/// The runs of letters and digits in `line`.
fn runs(line: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    for (i, _) in line.bytes().enumerate().filter(|(_, b)| b.is_ascii_alphanumeric()) {
        match out.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// Whether one run follows the other as a key's next group: one space or dash between them.
fn joined(line: &str, a: &Range<usize>, b: &Range<usize>) -> bool {
    matches!(&line.as_bytes()[a.end..b.start], b" " | b"-")
}

/// An authenticator key on a line that names one: base32, as one run or in groups of four, with digits in it.
fn base32_key(line: &str) -> Option<Range<usize>> {
    let runs = runs(line);
    let mut i = 0;
    while i < runs.len() {
        let t = &line[runs[i].clone()];
        if t.len() >= 16 && b32(t) && mixed(t) && t.bytes().filter(u8::is_ascii_digit).count() >= 2 {
            return Some(runs[i].clone());
        }
        let group = |r: &Range<usize>| r.len() == 4 && b32(&line[r.clone()]);
        let mut j = i;
        while j < runs.len() && group(&runs[j]) && (j == i || joined(line, &runs[j - 1], &runs[j])) {
            j += 1;
        }
        // Words and a number ("your code 5432 will") aren't one: letters and digits mix in at least two groups.
        if j - i >= 4 && runs[i..j].iter().filter(|r| mixed(&line[(*r).clone()])).count() >= 2 {
            return Some(runs[i].start..runs[j - 1].end);
        }
        i = j.max(i + 1);
    }
    None
}

/// The runs at the end of `line` that can be an authenticator key's groups so far, all in the same case ("scan code
/// QR2345" is only its last).
fn key_tail(line: &str) -> Vec<Range<usize>> {
    let runs = runs(line);
    let Some(last) = runs.len().checked_sub(1).filter(|&l| b32(&line[runs[l].clone()])) else { return vec![] };
    // (Has small letters, has capitals.)
    let case = |r: &Range<usize>| (line[r.clone()].bytes().any(|b| b.is_ascii_lowercase()), line[r.clone()].bytes().any(|b| b.is_ascii_uppercase()));
    let (mut i, mut seen) = (last, case(&runs[last]));
    while i > 0 && runs[i - 1].len() == 4 && b32(&line[runs[i - 1].clone()]) && joined(line, &runs[i - 1], &runs[i]) {
        let c = case(&runs[i - 1]);
        seen = (seen.0 || c.0, seen.1 || c.1);
        if seen == (true, true) {
            break;
        }
        i -= 1;
    }
    runs[i..].to_vec()
}

/// Where an authenticator key cut short starts at the end of `line`: base32 with letters and digits mixed.
fn base32_tail(line: &str) -> Option<usize> {
    let all = key_tail(line);
    (all.iter().map(|r| r.len()).sum::<usize>() >= 8 && all.iter().any(|r| mixed(&line[r.clone()]))).then(|| all[0].start)
}

/// Where what may become an authenticator key starts at the end of a line being written: capitals (and digits) so far, in
/// the word being written or in whole groups of four.
fn capitals_tail(line: &str) -> Option<usize> {
    let all = key_tail(line);
    let last = all.last()?;
    let open = last.end == line.len() || last.len() == 4;
    (open && all.iter().all(|r| line[r.clone()].bytes().all(|b| !b.is_ascii_lowercase())) && line.as_bytes()[all[0].start].is_ascii_uppercase()).then(|| all[0].start)
}

// ---------------- saved logins, by keyed hash ----------------

/// Bumped whenever a saved login's value changes (host::secret_set), so the hashes are made again.
static CHANGED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn logins_changed() {
    CHANGED.fetch_add(1, Ordering::Relaxed);
}

struct Known {
    /// What they were made from: the change count and the list of saved logins (another process may have saved one).
    stamp: (u64, String),
    /// Set when the secret store couldn't be read (a locked keychain): when to try again.
    retry: Option<Instant>,
    key: [u8; 32],
    full: HashSet<[u8; 16]>,
    lens: BTreeSet<usize>,
    /// Hashes of each value's beginnings (3 characters up to all but one), for drafts.
    starts: HashSet<[u8; 16]>,
    start_lens: BTreeSet<usize>,
}

/// How long after a failed read of the secret store the saved logins are read again (not at every message: a locked
/// keychain may ask the person each time).
const STORE_RETRY: Duration = Duration::from_secs(60);

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// Held while the secret store is read for KNOWN.
static READING: Mutex<()> = Mutex::new(());

fn keyed(key: &[u8; 32], s: &[u8]) -> [u8; 16] {
    let d = Sha256::new().chain_update(key).chain_update(s).finalize();
    d[..16].try_into().unwrap_or_default()
}

impl Known {
    fn new(stamp: (u64, String)) -> Option<Known> {
        let mut key = [0u8; 32];
        key.copy_from_slice(&crate::random_hex(32).ok()?.as_bytes()[..32]);
        Some(Known { stamp, retry: None, key, full: HashSet::new(), lens: BTreeSet::new(), starts: HashSet::new(), start_lens: BTreeSet::new() })
    }

    /// Hashes these logins' values, as `read` gives them; one it can't read is asked for again later.
    fn add(&mut self, logins: &[crate::ext::VaultEntry], read: impl Fn(&str) -> anyhow::Result<Option<String>>) {
        for e in logins {
            for name in std::iter::once(format!("vault:{}", e.name)).chain(e.totp.then(|| format!("vault:{}:totp", e.name))) {
                let v = match read(&name) {
                    Ok(v) => v.unwrap_or_default(),
                    Err(_) => {
                        self.retry = Some(Instant::now() + STORE_RETRY);
                        continue;
                    }
                };
                if v.chars().count() < MIN_LOGIN {
                    continue;
                }
                self.full.insert(keyed(&self.key, v.as_bytes()));
                self.lens.insert(v.len());
                for (i, _) in v.char_indices().skip(3) {
                    self.starts.insert(keyed(&self.key, &v.as_bytes()[..i]));
                    self.start_lens.insert(i);
                }
            }
        }
    }
}

/// The hashes, made again when a login changed. None without a secret store or saved logins.
fn with_known<R>(db: &Db, f: impl FnOnce(&Known) -> R) -> Option<R> {
    let list = db.setting("vault").ok().flatten().unwrap_or_default();
    if list.is_empty() || list == "[]" {
        return None;
    }
    let stamp = (CHANGED.load(Ordering::Relaxed), format!("{:x}", Sha256::digest(list.as_bytes())));
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if due(known().as_ref(), &stamp, Instant::now()) {
        // Read by one at a time and without KNOWN held: a keychain may be waiting for the person's OK. Meanwhile the
        // others go on with what there is, if only its retry is due; else they wait, rather than let one through.
        let same = known().as_ref().is_some_and(|k| k.stamp == stamp);
        let reading = if same { READING.try_lock().ok() } else { Some(READING.lock().unwrap_or_else(|e| e.into_inner())) };
        if reading.is_some() && due(known().as_ref(), &stamp, Instant::now()) {
            let mut k = Known::new(stamp)?;
            k.add(&crate::ext::vault(db), crate::host::secret_try_get);
            *known() = Some(k);
        }
    }
    known().as_ref().map(f)
}

/// Whether the hashes are to be made (again): none yet, a login changed, or it's time to ask a locked store again.
fn due(known: Option<&Known>, stamp: &(u64, String), now: Instant) -> bool {
    known.is_none_or(|k| k.stamp != *stamp || k.retry.is_some_and(|t| now >= t))
}

/// Where saved logins' values are in `text`.
fn logins(db: &Db, text: &str) -> Vec<Range<usize>> {
    with_known(db, |k| {
        let mut out = vec![];
        for &len in &k.lens {
            for (i, _) in text.char_indices() {
                let end = i + len;
                if end > text.len() {
                    break;
                }
                if text.is_char_boundary(end) && k.full.contains(&keyed(&k.key, &text.as_bytes()[i..end])) {
                    out.push(i..end);
                }
            }
        }
        out
    })
    .unwrap_or_default()
}

/// Where `text` ends in the beginning of a saved login's value (it may be on its way).
fn login_tail(db: &Db, text: &str) -> Option<usize> {
    with_known(db, |k| k.start_lens.iter().rev().map(|l| text.len().saturating_sub(*l)).find(|&s| text.is_char_boundary(s) && s < text.len() && k.starts.contains(&keyed(&k.key, &text.as_bytes()[s..])))).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(name: &str) -> Db {
        let p = std::env::temp_dir().join(format!("mimir-redact-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Db::open(&p).unwrap()
    }

    /// Ordinary things a reply says pass untouched; secrets of every shape are hidden, and say what they were.
    #[test]
    fn hides_secrets_and_nothing_else() {
        let d = db("table");
        let fine = [
            "That's €1,299.00 incl. VAT, or $49.99 a month.",
            "Call +31 6 12345678 or (555) 123-4567.",
            "Order #112-3456789-1234567 shipped; tracking 1Z999AA10123456784.",
            "Order W123456789 and booking ref XK7P2Q.",
            "Fixed in a3f5c9e (3f2a9c1e5b7d4f6a8c0e2b4d6f8a0c2e4b6d8f0a).",
            "Your id is 123e4567-e89b-12d3-a456-426614174000.",
            "See https://example.com/path?id=123&ref=abc#top and www.example.org.",
            "let password = std::env::var(\"DB_PASSWORD\")?;",
            "const password = process.env.DB_PASSWORD;",
            "if (password.length < 8) { return false; }",
            "def check_password(pw: str) -> bool:",
            "password: String,",
            "Your password must be 8-64 characters long.",
            "Your password must have more than 8 characters.",
            "Password rules: they must have some more length.",
            "Use a password manager like 1Password, and hash with bcrypt/argon2.",
            "Two-factor: enter your code 5432 when asked.",
            "An app password is what lets your mail app sign in.",
            "The app password is then sent from your account.",
            "Your app password:\nthey must have some more length",
            "Read https://news.example/sk-telecom-launches-its-new-assistant?v=2 or the sk-learn-pipeline-example-notebook.",
            "At 12345678:30 the İİ password€€\u{212a} is odd.",
            // Often just what was asked for, or made up on request.
            "The wifi password is GuestNet-2024.",
            "A strong password: Tr0ub4dor&3-Horse",
            "The password is incorrect; reset it at https://acme.example/reset?token=42.",
            "Forgot your password? We sent a link to sam@example.com.",
            "Send pair 3F9A0C12BE to the bot, or open t.me/mimir_bot?start=3F9A0C12BE.",
            "Your sign-in code is 482910.",
            "Dentist is Dr. Lee; sk-ip the queue on Tuesdays",
            "Prefers AKIA-style naming? no",
            "when will they come home",
            "Set up your authenticator app: open it and scan the code.",
            "IBAN NL91ABNA0417164300, VIN WDB2030461A234567.",
            "`git log --oneline | head -5`",
            "fn main() { println!(\"hi\"); }",
            "The ASIAN-CUISINE-RESTAURANTS list, and hf_hub_download_helper_function.",
        ];
        for t in fine {
            let m = mask(&d, t);
            assert_eq!(m.text, t, "changed: {t}");
            assert!(m.hidden.is_empty() && shaped(t).is_none(), "{t}: {:?}", m.hidden);
        }
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        let secret = [
            ("my key is sk-proj-abcdefghijklmnopqrstuvwx", "sk-proj", KEY),
            ("token: ghp_1234567890abcdefghijABCDEFGHIJ.", "ghp_", KEY), // gitleaks:allow (a made-up key)
            ("Slack bot: `xoxb-made-up-for-this-test-only`", "xoxb-", KEY),
            ("https://maps.googleapis.com/maps/api/js?key=AIzaSyA1234567890abcdefghijklmnopqrstu&libraries=places", "AIza", KEY),
            ("https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawz/getMe", "AAHdq", KEY),
            ("git clone https://x-access-token:ghs_1234567890abcdefghijABCDEF@github.com/a/b", "ghs_", KEY), // gitleaks:allow (a made-up key)
            ("token:ghp_1234567890abcdefghijABCDEFGHIJ", "ghp_", KEY), // gitleaks:allow (a made-up key)
            ("It's _sk-proj-abcdefghijklmnopqrstuvwx_", "sk-proj", KEY),
            ("AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE", "AKIAIOSFODNN7EXAMPLE", KEY),
            ("bot token 123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawz", "AAHdq", KEY),
            (&format!("Authorization: Bearer {jwt}"), "eyJhbGci", JWT),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----\nThat's it.", "b3BlbnNz", PRIVATE_KEY),
            ("Your app password is: abcd efgh ijkl mnop", "efgh", APP_PASSWORD),
            ("Apple app-specific password abcd-efgh-ijkl-mnop.", "efgh", APP_PASSWORD),
            ("**App password for my laptop:** `abcd efgh ijkl mnop`", "efgh", APP_PASSWORD),
            ("Het app-wachtwoord is abcd efgh ijkl mnop.", "efgh", APP_PASSWORD),
            ("Authenticator setup key: jbsw y3dp ehpk 3pxp", "y3dp", OTP),
            ("2FA secret JBSWY3DPEHPK3PXP", "JBSWY3DP", OTP),
            ("2FA secret: `JBSWY3DPEHPK3PXP`", "JBSWY3DP", OTP),
            ("**Setup key: JBSW Y3DP EHPK 3PXP**", "Y3DP", OTP),
            ("Authenticator (JBSWY3DPEHPK3PXP)", "JBSWY3DP", OTP),
            ("**Setup key:**\n\n`JBSW Y3DP EHPK 3PXP`", "Y3DP", OTP),
            ("Your app password:\n\n`abcd efgh ijkl mnop`", "efgh", APP_PASSWORD),
            ("Setup key:\n```\nJBSWY3DPEHPK3PXP\n```", "JBSWY3DP", OTP),
            ("Your app password:\n\n```text\nabcd efgh ijkl mnop\n```", "efgh", APP_PASSWORD),
            ("JBSWY3DPEHPK3PXP is your 2FA secret.", "JBSWY3DP", OTP),
            ("abcd-efgh-ijkl-mnop is your Apple app password.", "efgh", APP_PASSWORD),
            ("otpauth-migration://offline?data=CjEKCkhlbGxvId6tvu8", "CjEK", OTP),
            ("https://acme.example/?next=%3Dghp_1234567890abcdefghijABCDEFGHIJ", "ghp_", KEY), // gitleaks:allow (a made-up key)
            (r#"{"text": "hi\nghp_1234567890abcdefghijABCDEFGHIJ"}"#, "ghp_", KEY), // gitleaks:allow (a made-up key)
            ("otpauth://totp/Acme:sam?secret=JBSWY3DPEHPK3PXP&issuer=Acme", "JBSWY3DP", OTP),
        ];
        for (t, part, why) in secret {
            let m = mask(&d, t);
            assert!(!m.text.contains(part) && m.text.contains(placeholder()), "{t} → {}", m.text);
            assert_eq!(m.hidden, [why], "{t}");
            assert!(shaped(t).is_some(), "{t}");
        }
        // What's around a secret stays.
        assert_eq!(mask(&d, "Your app password is abcd efgh ijkl mnop.").text, format!("Your app password is {}.", placeholder()));
        assert_eq!(mask(&d, "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\nok").text, format!("{}\nok", placeholder()));
        assert_eq!(mask(&d, "It's _sk-proj-abcdefghijklmnopqrstuvwx_ ok").text, format!("It's _{}_ ok", placeholder()));
        // A certificate is public.
        let cert = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----";
        assert_eq!(mask(&d, cert).text, cert);
    }

    /// A saved login's value is hidden wherever it shows up, its user name isn't, and a change of password is seen.
    #[test]
    fn saved_logins_are_hidden_by_hash() {
        let d = db("logins");
        crate::host::install_secrets(std::sync::Arc::new(crate::host::DbSecrets(d.clone())));
        let entry = |name: &str| crate::ext::VaultEntry { name: name.into(), domains: vec!["acme.example".into()], bot: None, totp: false, user: true };
        crate::ext::vault_save(&d, entry("ACME_REDACT"), Some("correct horse 9"), None).unwrap();
        crate::host::secret_set("vault:ACME_REDACT:user", "sam.lee").unwrap();
        // A passphrase on its way, in a draft: its beginning waits.
        assert_eq!(draft(&d, "It's correct horse "), "It's ");
        let m = mask(&d, "Signed in as sam.lee with correct horse 9, done.");
        assert_eq!(m.text, format!("Signed in as sam.lee with {}, done.", placeholder()));
        assert_eq!(m.hidden, [LOGIN]);
        crate::ext::vault_save(&d, entry("ACME_REDACT"), Some("n3w-Secret"), None).unwrap();
        assert_eq!(mask(&d, "now n3w-Secret").text, format!("now {}", placeholder()));
        assert_eq!(mask(&d, "old correct horse 9").text, "old correct horse 9", "the old one isn't a secret any more");
        // In a draft, the beginning of one waits for the rest.
        assert_eq!(draft(&d, "Your password: n3w-Se"), "Your password: ");
        assert_eq!(draft(&d, "Here it is: n3w-"), "Here it is: ");
        assert_eq!(draft(&d, "Here it is: n3w-Secret and more "), format!("Here it is: {} and more ", placeholder()));
        crate::ext::vault_delete(&d, "ACME_REDACT").unwrap();
    }

    /// A secret that arrives over several chunks never shows in part: each draft along the way is a beginning of
    /// the final, masked reply.
    #[test]
    fn a_secret_split_over_chunks_never_flashes() {
        let d = db("draft");
        let reply = "Found it.\nThe key is sk-proj-abcdefghijklmnopqrstuvwx and the app password is abcd efgh ijkl mnop\nApple app-specific password abcd-efgh-ijkl-mnop.\nBot https://api.telegram.org/bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawz/getMe\nSetup key:\n`JBSW Y3DP EHPK 3PXP`\notpauth://totp/Acme:sam?secret=JBSWY3DPEHPK3PXP&issuer=Acme ok\nJBSWY3DPEHPK3PXP is your 2FA secret.\nabcd-efgh-ijkl-mnop (your app password)\nSetup key:\n```\nJBSW Y3DP EHPK 3PXP\n```\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBg\n-----END PRIVATE KEY-----\nBye now.";
        let done = mask(&d, reply).text;
        for n in (1..=reply.len()).filter(|n| reply.is_char_boundary(*n)) {
            let shown = draft(&d, &reply[..n]);
            for part in ["sk-p", "abcd", "efgh", "ijkl", "mnop", "MIIE", "-----BEGIN", "AAH", "JBSW", "Y3DP", "otpauth:"] {
                assert!(!shown.contains(part), "{n}: {shown}");
            }
            // (A bot's number shows until its colon says it's a token's.)
            assert!(done.starts_with(shown.trim_end_matches(|c: char| c.is_ascii_digit())), "{n}: {shown:?} isn't a beginning of {done:?}");
        }
        assert_eq!(draft(&d, "_Changing course…_"), "_Changing course…_", "ordinary words show as they're written");
        assert_eq!(draft(&d, "AWS_ACCESS_KEY_ID=AKIAIOSF"), "AWS_ACCESS_KEY_ID=");
        // Stopped: the words written stay, but not a key cut short.
        assert_eq!(stopped(&d, "Checking courts"), "Checking courts");
        assert_eq!(stopped(&d, "I'd go for plan A"), "I'd go for plan A");
        assert_eq!(stopped(&d, "Your key is sk-proj-abc"), "Your key is ");
        assert_eq!(stopped(&d, "Your app password is abcd ef"), "Your app password is ");
        assert_eq!(stopped(&d, "Apple app-specific password abcd-efgh-ij"), "Apple app-specific password ");
        assert_eq!(stopped(&d, "Your 2FA key is JBSW Y3DP EH"), "Your 2FA key is ");
        assert_eq!(stopped(&d, "Turn on 2FA, then scan code QR2345"), "Turn on 2FA, then scan code QR2345");
        assert_eq!(stopped(&d, "Turn on 2FA in your account's settings"), "Turn on 2FA in your account's settings");
        assert_eq!(stopped(&d, "Your password must have more than"), "Your password must have more than");
    }

    /// The AI repeats a key planted in what it read: the reply, the saved conversation the app shows, the run log and a
    /// webhook out all have it hidden; the run log says a secret was hidden, and what kind.
    #[tokio::test]
    async fn a_planted_key_echoed_by_the_ai_is_hidden_everywhere() {
        let d = db("echo");
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let body = r#"{"choices":[{"message":{"role":"assistant","content":"The email says your key is sk-proj-PLANTED1234567890abcdef, for order #112-3456789."}}],"usage":{"prompt_tokens":3,"completion_tokens":2}}"#;
            while let Ok((mut s, _)) = l.accept().await {
                let _ = s.read(&mut vec![0u8; 1 << 20]).await;
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let provider = crate::provider::Provider::new("openai", Some("m".into()), Some(format!("http://{addr}/v1")), Some("k".into()), std::env::temp_dir()).unwrap();
        let ctx = crate::tools::ToolCtx::new(d.clone(), 1, 0);
        let reply = crate::turn(&provider, &ctx, crate::Trigger::Message("what's in that email?")).await.unwrap();
        assert!(!reply.contains("PLANTED") && reply.contains(placeholder()) && reply.contains("#112-3456789"), "{reply}");
        let saved = d.recent(1, ctx.conv, 4).unwrap();
        assert!(saved.iter().any(|(role, t)| role == "assistant" && t.contains(placeholder())) && !saved.iter().any(|(_, t)| t.contains("PLANTED")), "{saved:?}");
        let run = &d.runs(None, 1).unwrap()[0];
        assert!(!run.reply.clone().unwrap_or_default().contains("PLANTED"));
        let calls = d.tool_calls(run.id).unwrap();
        let note = calls.iter().find(|c| c.tool == "secret_hidden").expect("the run log says so");
        assert_eq!(note.summary, "Hid a secret from the reply: what looks like an API key or token");
        d.set_setting("webhook_out_events", "reply_sent").unwrap();
        d.set_setting("webhook_out_text", "on").unwrap();
        let (_, body) = crate::hooks::body(&d, 1, 0, &crate::hooks::Event::Reply { text: "your key is sk-proj-PLANTED1234567890abcdef" }).unwrap();
        assert!(!body.contains("PLANTED") && body.contains("••••"), "{body}");
    }

    /// A locked keychain isn't "no saved logins": they're read again later, not left unmasked for good.
    #[test]
    fn a_store_that_cant_be_read_is_asked_again() {
        let d = db("locked");
        d.set_setting("vault", &serde_json::to_string(&[crate::ext::VaultEntry { name: "LOCKED_REDACT".into(), domains: vec!["acme.example".into()], bot: None, totp: false, user: false }]).unwrap()).unwrap();
        let retry = |r: anyhow::Result<Option<String>>| {
            let mut k = Known::new((0, String::new())).unwrap();
            k.add(&crate::ext::vault(&d), |_| r.as_ref().map(Clone::clone).map_err(|e| anyhow::anyhow!("{e}")));
            (k.retry.is_some(), k.full.len())
        };
        assert_eq!(retry(Err(anyhow::anyhow!("locked"))), (true, 0));
        assert_eq!(retry(Ok(Some("n3w-Secret".into()))), (false, 1));
        assert_eq!(retry(Ok(None)), (false, 0));
        let (stamp, now) = ((0, String::new()), Instant::now());
        let known = |retry| Some(Known { retry, ..Known::new(stamp.clone()).unwrap() });
        assert!(due(None, &stamp, now) && !due(known(None).as_ref(), &stamp, now), "read once");
        assert!(due(known(None).as_ref(), &(1, String::new()), now), "again when a login changed");
        assert!(!due(known(Some(now + STORE_RETRY)).as_ref(), &stamp, now) && due(known(Some(now)).as_ref(), &stamp, now), "and a minute after it couldn't be");
    }

    /// Letters that change length when lowercased move every position after them: no panic, and nothing missed.
    #[test]
    fn odd_letters_dont_break_it() {
        let d = db("letters");
        for t in ["İİ password€€\u{212a}: abcd", "İİ 2fa€€\u{212a} JBSW", "İẞ app password is abcd efgh ijkl mnop", "é: 12345678:", "€", "123456789:é"] {
            for n in (0..=t.len()).filter(|n| t.is_char_boundary(*n)) {
                let _ = (draft(&d, &t[..n]), stopped(&d, &t[..n]), mask(&d, &t[..n]).text);
            }
        }
        assert_eq!(mask(&d, "İẞ app password is abcd efgh ijkl mnop").hidden, [APP_PASSWORD]);
    }

    /// A long reply costs time in proportion, as drafts look at it again and again.
    #[test]
    fn a_long_line_stays_quick() {
        let d = db("long");
        for again in ["abcd ", "is ", "a: ", "ABCD ", "abcd-", "1:", "otpauth "] {
            let t = format!("2fa app password: {}", again.repeat(20_000));
            let at = Instant::now();
            let _ = (draft(&d, &t), mask(&d, &t).text);
            assert!(at.elapsed() < Duration::from_secs(5), "{again}: {:?}", at.elapsed());
        }
    }

    #[test]
    fn sites_only() {
        assert_eq!(site("https://calendar.google.com/calendar/ical/me/private-abc/basic.ics"), "https://calendar.google.com");
        assert_eq!(site("http://127.0.0.1:8080/mcp/KEY/sse"), "http://127.0.0.1:8080");
        assert_eq!(site("not a url"), "that address");
    }
}
