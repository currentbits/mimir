//! A file workspace per chat, like memory (files from a private chat can't be read in a group): notes, lists, drafts
//! and research too long for a memory. Plain text only, inside the chat's folder (no "..", no absolute paths, no
//! symlinks), with size limits. Replacing a file keeps the previous version under .history/ (the last 20), so it can
//! be looked at and brought back (the Library, shelf.rs).
//! A file written after reading outside content stays marked, and reading it marks the conversation again; a file
//! Mimir didn't write (dropped into the folder by hand) counts as outside content too.

use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};

const MAX_FILE: usize = 1_000_000;
const MAX_CHAT: u64 = 50_000_000;
const HISTORY: &str = ".history";
/// Earlier versions kept per file: the newest are never the ones that go. They count in the workspace's 50 MB.
pub const KEEP_VERSIONS: usize = 20;

/// A workspace is a chat's, or a bot's own: its working folder if the person chose one, else files/bot-<id> (for the
/// tasks other bots hand it). A bot's has an id far below any chat's, so marks and every function here take it like a
/// chat's. See `workspace`.
const BOT_WS: i64 = -(1 << 40);

pub fn bot_ws(bot: i64) -> i64 {
    BOT_WS - bot
}

fn ws_bot(ws: i64) -> Option<i64> {
    (ws <= BOT_WS).then(|| BOT_WS - ws)
}

/// The working folder the person chose for this workspace's bot, if any.
fn workdir(db: &crate::db::Db, ws: i64) -> Option<PathBuf> {
    ws_bot(ws).and_then(|b| db.bot(b).ok()).map(|b| b.workdir).filter(|w| !w.trim().is_empty()).map(PathBuf::from)
}

pub fn root(db: &crate::db::Db, ws: i64) -> PathBuf {
    if let Some(w) = workdir(db, ws) {
        return w;
    }
    match ws_bot(ws) {
        Some(bot) => db.dir().join("files").join(format!("bot-{bot}")),
        None => db.dir().join("files").join(format!("chat-{ws}")),
    }
}

/// Earlier versions of rewritten files: in the workspace, except for a folder of the person's (kept out of it, in
/// Mimir's data).
fn history(db: &crate::db::Db, ws: i64) -> PathBuf {
    match (workdir(db, ws), ws_bot(ws)) {
        (Some(_), Some(bot)) => db.dir().join("files").join(format!("bot-{bot}-history")),
        _ => root(db, ws).join(HISTORY),
    }
}

/// Whether this workspace is a folder the person chose (its files are theirs: overwriting or deleting always asks).
pub fn is_users(db: &crate::db::Db, ws: i64) -> bool {
    workdir(db, ws).is_some()
}

/// The workspace a bot's file tools use: its working folder if the person chose one (which must be there: never
/// another folder instead), its own when it works on a task another bot handed it, else the chat's. A bot's own and
/// chosen folders hold the person's files from every chat, so only for the person alone (`mine`: asked from their
/// own chat or the app); for a guest or a group, the chat's workspace, as it always was.
pub fn workspace(db: &crate::db::Db, bot: i64, chat: i64, delegated: bool, mine: bool) -> Result<i64> {
    let Ok(b) = db.bot(bot) else { return Ok(chat) };
    if !mine {
        return Ok(chat);
    }
    if !b.workdir.trim().is_empty() {
        if !Path::new(&b.workdir).is_dir() || std::fs::read_dir(&b.workdir).is_err() {
            bail!(
                "{}'s working folder {} is missing or can't be read on {} (moved or renamed, a drive that isn't connected, or \
                 a path this machine doesn't have). Nothing was read or written anywhere else. Tell the user, so they can \
                 reconnect it or choose another folder in {}'s settings.",
                b.name,
                b.workdir,
                machine(),
                b.name
            );
        }
        return Ok(bot_ws(bot));
    }
    Ok(if delegated { bot_ws(bot) } else { chat })
}

/// A working folder the person picked, checked: a full path (~ is the home folder) to a folder that exists and can be
/// read, not the disk's root, the home folder itself, system folders or Mimir's data. Returns it with links resolved.
pub fn check_workdir(db: &crate::db::Db, dir: &str) -> Result<String> {
    let real = real_dir(db, dir)?;
    if !real.is_dir() || std::fs::read_dir(&real).is_err() {
        bail!("{} isn't a folder that can be read on {}", real.display(), machine());
    }
    Ok(real.display().to_string())
}

/// A bot's working folder changes from `was` to `now` (empty: its own in Mimir's data). Which files Mimir wrote and their
/// earlier versions belong to the folder: put aside with the old one and taken up again with the new, so a file of the
/// same name in another folder never gets them, and coming back finds them.
pub fn folder_changed(db: &crate::db::Db, bot: i64, was: &str, now: &str) -> Result<()> {
    use sha2::{Digest, Sha256};
    let ws = bot_ws(bot);
    let tag = |d: &str| Sha256::digest(d.trim().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect::<String>();
    let marks = |d: &str| format!("file_marks:{bot}:{}", tag(d));
    // Earlier versions of files in Mimir's own folder are in that folder: they stay where they are.
    let dir = db.dir().join("files").join(format!("bot-{bot}-history"));
    let aside = |d: &str| db.dir().join("files").join(format!("bot-{bot}-history-{}", tag(d)));
    if !was.trim().is_empty() && dir.symlink_metadata().is_ok() {
        std::fs::rename(&dir, aside(was)).context("couldn't put the old folder's earlier versions aside")?;
    }
    if !now.trim().is_empty() && aside(now).symlink_metadata().is_ok() {
        std::fs::rename(aside(now), &dir).context("couldn't bring back that folder's earlier versions")?;
    }
    let old: Vec<(String, bool, i64)> = {
        let c = db.c();
        let mut st = c.prepare("SELECT path, tainted, mtime FROM files WHERE chat_id=?1")?;
        st.query_map([ws], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?
    };
    db.set_setting(&marks(was), &serde_json::to_string(&old)?)?;
    db.c().execute("DELETE FROM files WHERE chat_id=?1", [ws])?;
    if let Some(back) = db.setting_take(&marks(now))? {
        for (path, tainted, at) in serde_json::from_str::<Vec<(String, bool, i64)>>(&back)? {
            db.file_mark(ws, &path, tainted, at)?;
        }
    }
    Ok(())
}

/// Copy what a bot's workspaces hold (its own, and the app chat's) into its new working folder, keeping anything
/// already there. Returns how many files were copied.
pub fn copy_into_workdir(db: &crate::db::Db, bot: i64, dir: &Path) -> Result<usize> {
    let mut n = 0;
    for from in [db.dir().join("files").join(format!("bot-{bot}")), root(db, 0)] {
        for (rel, _) in list_in(&from, "", usize::MAX)? {
            let to = dir.join(&rel);
            if to.symlink_metadata().is_ok() {
                continue;
            }
            std::fs::create_dir_all(to.parent().context("no folder")?)?;
            std::fs::copy(from.join(&rel), &to)?;
            // Mimir put it there (so the Library shows it); a copy counts as outside content, as any file it didn't write.
            db.file_mark(bot_ws(bot), &key(&rel), true, mtime(&to))?;
            n += 1;
        }
    }
    Ok(n)
}

/// The machine the workspaces are on, for a bot (or the app) to tell the person: its name, and in Docker that the path
/// is the container's (on the host, it's wherever the data volume is mounted).
pub fn machine() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let name = std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|n| !n.is_empty());
        let name = name.map(|n| format!("the computer {n}")).unwrap_or_else(|| "this computer".into());
        if Path::new("/.dockerenv").exists() {
            format!("{name}, a Docker container (on its host, the folder is inside the volume mounted for Mimir's data)")
        } else {
            name
        }
    })
}

/// Where a workspace really is: "<absolute path> on <machine>".
pub fn whereabouts(root: &Path) -> String {
    format!("{} on {}", root.display(), machine())
}

/// Open a folder in Finder, Explorer or the file manager (the desktop app only).
pub fn reveal(dir: &Path) -> Result<()> {
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    std::process::Command::new(opener).arg(dir).spawn().with_context(|| format!("couldn't open {}", dir.display()))?;
    Ok(())
}

/// A file's name for its mark: the path as the file system sees it (no ./ or //), in lower case, since macOS and
/// Windows treat Notes/A.md and notes/a.md as one file (on Linux two such files share a mark, the stricter way).
pub(crate) fn key(rel: &str) -> String {
    Path::new(rel.trim())
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// When a file was last changed, in milliseconds (0 if unknown).
fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

/// The file a relative path names inside `root`, or why it can't be used.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf> {
    resolve_to(root, rel, PATH_MAX)
}

/// A workspace path's length in bytes, and what a version's name adds to it (`@<milliseconds>-c`).
const PATH_MAX: usize = 200;
const VERSION_MAX: usize = 24;

fn resolve_to(root: &Path, rel: &str, max: usize) -> Result<PathBuf> {
    let rel = rel.trim().trim_start_matches("./");
    let p = Path::new(rel);
    if rel.is_empty() || rel.len() > max || p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("use a path inside the workspace, like notes/trip.md");
    }
    if p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        bail!("names starting with a dot are kept for Mimir");
    }
    let full = root.join(p);
    // Nothing on the way may be a symlink (it could point anywhere).
    let mut at = root.to_path_buf();
    for c in p.components() {
        at.push(c);
        if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            bail!("{rel} is a link; only plain files and folders");
        }
    }
    Ok(full)
}

fn size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

/// Files (relative paths and sizes) under `dir` in the workspace, folders first, at most 200.
pub fn list(db: &crate::db::Db, chat: i64, dir: &str) -> Result<Vec<(String, u64)>> {
    list_in(&root(db, chat), dir, 200)
}

/// A folder that goes as a whole (an export, a zip) holds at most this many files: refused past it, never cut short.
const WHOLE_MAX: usize = 2000;

/// Every file under `dir` (relative paths), or why not: more than WHOLE_MAX.
fn whole(db: &crate::db::Db, chat: i64, dir: &str) -> Result<Vec<(String, u64)>> {
    let all = list_in(&root(db, chat), dir, WHOLE_MAX + 1)?;
    if all.len() > WHOLE_MAX {
        bail!("{dir} holds more than {WHOLE_MAX} files; pick a smaller folder");
    }
    Ok(all)
}

fn list_in(root: &Path, dir: &str, max: usize) -> Result<Vec<(String, u64)>> {
    let root = root.to_path_buf();
    let base = if dir.trim().is_empty() { root.clone() } else { resolve(&root, dir)? };
    let mut out = vec![];
    fn walk(root: &Path, d: &Path, out: &mut Vec<(String, u64)>, max: usize) {
        let mut entries: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || out.len() >= max {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            // Always with "/", also on Windows: the same path a bot (or you) passes back to read it.
            let rel = e
                .path()
                .strip_prefix(root)
                .map(|p| p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
                .unwrap_or(name);
            if m.is_dir() {
                walk(root, &e.path(), out, max);
            } else if m.is_file() {
                out.push((rel, m.len()));
            }
        }
    }
    walk(&root, &base, &mut out, max);
    Ok(out)
}

/// A workspace folder as one zip (its files, at most 200, under the folder's name), named after it; None if `rel`
/// isn't a folder.
pub fn zip_folder(db: &crate::db::Db, chat: i64, rel: &str) -> Result<Option<(String, Vec<u8>)>> {
    let root = root(db, chat);
    if !resolve(&root, rel)?.is_dir() {
        return Ok(None);
    }
    let files = whole(db, chat, rel)?;
    if files.is_empty() {
        bail!("{rel} is an empty folder");
    }
    let base = rel.trim().trim_start_matches("./").trim_end_matches('/');
    let name = base.rsplit('/').next().unwrap_or(base);
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (path, _) in &files {
        let inner = path.strip_prefix(base).unwrap_or(path).trim_start_matches('/');
        z.start_file(format!("{name}/{inner}"), zip::write::SimpleFileOptions::default())?;
        std::io::Write::write_all(&mut z, &std::fs::read(root.join(path))?)?;
    }
    Ok(Some((format!("{name}.zip"), z.finish()?.into_inner())))
}

/// Folders an export never goes into, wherever a link points: the system's, and in the home folder where a file could
/// run or let someone in. (The home folder itself, the disk's root and Mimir's own data are refused too.)
const NO_EXPORT: [&str; 16] = [
    "/System", "/usr", "/bin", "/sbin", "/etc", "/private/etc", "/Library", "/Applications", "/boot", "/dev", "/proc", "/sys", "/lib", "/lib64",
    "C:\\Windows", "C:\\Program Files",
];
const NO_EXPORT_HOME: [&str; 7] = [".ssh", ".gnupg", ".aws", ".kube", "Library/LaunchAgents", ".config/autostart", ".mimir"];

/// The folders the person allows exports into (Settings → Permissions → Export folders), as they really are. Empty:
/// any folder `real_dir` allows.
pub fn export_folders(db: &crate::db::Db) -> Vec<String> {
    db.setting("export_folders").ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

/// Set the export folders: each one checked like a destination and kept as it really is (links resolved).
pub fn set_export_folders(db: &crate::db::Db, folders: &[String]) -> Result<Vec<String>> {
    let mut kept = vec![];
    for f in folders.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        let real = real_dir(db, f)?.display().to_string();
        if !kept.contains(&real) {
            kept.push(real);
        }
    }
    db.set_setting("export_folders", &serde_json::to_string(&kept)?)?;
    Ok(kept)
}

/// The folder an export goes to, as it really is (links resolved), or why not: one `real_dir` allows, and inside an
/// export folder when the person set any.
pub fn export_dir(db: &crate::db::Db, dest: &str) -> Result<PathBuf> {
    let real = real_dir(db, dest)?;
    let allowed = export_folders(db);
    if !allowed.is_empty() && !allowed.iter().any(|a| real.starts_with(a)) {
        bail!(
            "not into {}: the user allows exports only into {} (Settings → Permissions → Export folders). Pick one of those, or ask them to add it",
            real.display(),
            allowed.join(", ")
        );
    }
    Ok(real)
}

/// A folder named by a full path (`~` is the user's home), as it really is (links resolved), or why it can't be
/// used: the disk's root, the home folder itself, Mimir's data, system folders and ~/.ssh-style ones.
pub(crate) fn real_dir(db: &crate::db::Db, dest: &str) -> Result<PathBuf> {
    let home = crate::user_home().context("no home folder")?;
    let dest = dest.trim();
    let p = match dest.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(dest),
    };
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        bail!("give the destination folder as a full path, like ~/.claude/skills");
    }
    // The real place: the nearest folder on the way that exists, with any link in it resolved, then the rest.
    let (mut at, mut rest) = (p.clone(), vec![]);
    while !at.exists() {
        rest.push(at.file_name().context("no such folder")?.to_owned());
        at = at.parent().context("no such folder")?.to_path_buf();
    }
    let mut real = at.canonicalize()?;
    real.extend(rest.iter().rev());
    let home = home.canonicalize().unwrap_or(home);
    let data = db.dir().canonicalize().unwrap_or_else(|_| db.dir());
    if real.parent().is_none()
        || real == home
        || real.starts_with(&data)
        || NO_EXPORT.iter().any(|s| real.starts_with(s))
        || NO_EXPORT_HOME.iter().any(|s| real.starts_with(home.join(s)))
    {
        bail!("not into {}: pick a folder of the user's own, like ~/Documents/<name> or ~/.claude/skills", real.display());
    }
    if real.exists() && !real.is_dir() {
        bail!("{} is a file, not a folder", real.display());
    }
    Ok(real)
}

/// What an export would copy: the folder it goes to, (workspace file, where it lands) for each, and how many of
/// those are already there (replaced only when asked to).
pub type ExportPlan = (PathBuf, Vec<(String, PathBuf)>, usize);

pub fn export_plan(db: &crate::db::Db, chat: i64, rel: &str, dest: &str) -> Result<ExportPlan> {
    let src = resolve(&root(db, chat), rel)?;
    let dir = export_dir(db, dest)?;
    let base = rel.trim().trim_start_matches("./").trim_end_matches('/');
    let name = base.rsplit('/').next().unwrap_or(base);
    let files: Vec<(String, PathBuf)> = if src.is_dir() {
        whole(db, chat, rel)?
            .into_iter()
            .map(|(p, _)| {
                let to = dir.join(name).join(p.strip_prefix(base).unwrap_or(&p).trim_start_matches('/'));
                (p, to)
            })
            .collect()
    } else if src.is_file() {
        vec![(base.to_string(), dir.join(name))]
    } else {
        bail!("no file or folder {rel} in the workspace");
    };
    if files.is_empty() {
        bail!("{rel} is an empty folder");
    }
    // A link anywhere below the destination (a folder in it pointing at ~/.ssh) would carry the copy somewhere else
    // than the card says: refused before anyone is asked.
    for (_, to) in &files {
        no_link_below(&dir, to)?;
    }
    let there = files.iter().filter(|(_, to)| to.symlink_metadata().is_ok()).count();
    Ok((dir, files, there))
}

/// Nothing between `dir` (already resolved) and `to`, `to` included, may be a link.
fn no_link_below(dir: &Path, to: &Path) -> Result<()> {
    let rest = to.strip_prefix(dir).context("outside the destination")?;
    let mut at = dir.to_path_buf();
    for c in rest.components() {
        at.push(c);
        if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
            bail!("{} is a link; not writing through it", at.display());
        }
    }
    Ok(())
}

/// Copy a workspace file or folder (as a folder of that name) into `dest` on this machine. Refuses to replace what's
/// there unless `replace`, and never writes through a link.
pub fn export(db: &crate::db::Db, chat: i64, rel: &str, dest: &str, replace: bool) -> Result<String> {
    let (dir, files, there) = export_plan(db, chat, rel, dest)?;
    if there > 0 && !replace {
        bail!("{there} of these already exist in {}; ask again with replace: true to overwrite them (the card says so)", dir.display());
    }
    let root = root(db, chat);
    for (from, to) in &files {
        // Again right before writing: something could have changed while the card waited.
        no_link_below(&dir, to)?;
        std::fs::create_dir_all(to.parent().context("no folder")?)?;
        std::fs::copy(root.join(from), to).with_context(|| format!("couldn't write {}", to.display()))?;
    }
    let base = rel.trim().trim_start_matches("./").trim_end_matches('/');
    Ok(format!("Copied {} file(s) to {} on {}", files.len(), dir.join(base.rsplit('/').next().unwrap_or(base)).display(), machine()))
}

/// A workspace file's full path, checked like reading it: inside the workspace, no links, and a plain file.
pub fn path_of(db: &crate::db::Db, chat: i64, rel: &str) -> Result<PathBuf> {
    let p = resolve(&root(db, chat), rel)?;
    if !p.is_file() {
        bail!("no file {rel} in the workspace");
    }
    Ok(p)
}

/// A file's text, and whether it's outside content (written after reading some, or not written by Mimir at all).
pub fn read(db: &crate::db::Db, chat: i64, rel: &str) -> Result<(String, bool)> {
    let path = resolve(&root(db, chat), rel)?;
    // Only a plain file, and its size before reading it (a huge one dropped in, or a pipe, would hang or fill memory).
    let meta = std::fs::metadata(&path).with_context(|| format!("no file {rel}"))?;
    if !meta.is_file() {
        bail!("{rel} isn't a file");
    }
    if meta.len() > MAX_FILE as u64 {
        bail!("{rel} is over 1 MB; too big to read here");
    }
    let text = String::from_utf8(std::fs::read(&path)?).map_err(|_| anyhow::anyhow!("{rel} isn't a text file"))?;
    Ok((text, outside(db, chat, rel, &path)?))
}

/// Write a file: create, replace (the old version kept under .history/) or append. Returns what was done.
pub fn write(db: &crate::db::Db, chat: i64, rel: &str, content: &str, mode: &str, tainted: bool) -> Result<String> {
    Ok(put(db, chat, rel, content, mode, tainted)?.0)
}

/// `write`, and the earlier version it kept when it replaced the file.
fn put(db: &crate::db::Db, chat: i64, rel: &str, content: &str, mode: &str, tainted: bool) -> Result<(String, Option<String>)> {
    let root = root(db, chat);
    let path = resolve(&root, rel)?;
    let exists = path.is_file();
    let new_len = content.len() + if mode == "append" && exists { std::fs::metadata(&path)?.len() as usize } else { 0 };
    if new_len > MAX_FILE {
        bail!("a file can be up to 1 MB");
    }
    // ponytail: no size cap in a folder of the person's (walking all of ~/Projects on each write would be slow; it's their disk).
    if !is_users(db, chat) && size(&root) + content.len() as u64 > MAX_CHAT {
        bail!("this chat's workspace is full (50 MB); remove some files first");
    }
    std::fs::create_dir_all(path.parent().context("no folder")?)?;
    let mut kept = None;
    let done = match (mode, exists) {
        ("create", true) => bail!("{rel} already exists; replace it, append to it, or pick another name"),
        ("append", true) => {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(&path)?.write_all(content.as_bytes())?;
            "appended to"
        }
        ("replace", true) => {
            kept = Some(keep_version(db, chat, rel, &path)?);
            std::fs::write(&path, content)?;
            "replaced (the previous version is kept)"
        }
        ("create" | "replace" | "append", false) => {
            std::fs::write(&path, content)?;
            "created"
        }
        _ => bail!("mode is create, replace or append"),
    };
    // Once marked, a file stays marked: appending clean text doesn't make outside content clean.
    let was = db.file_tainted(chat, &key(rel))?.map(|(t, _)| t).unwrap_or(exists);
    db.file_mark(chat, &key(rel), tainted || (mode == "append" && was), mtime(&path))?;
    Ok((format!("{done} {rel}"), kept))
}

/// Delete a file, and its earlier versions with it (nothing else can reach them once it's gone).
pub fn delete(db: &crate::db::Db, chat: i64, rel: &str) -> Result<()> {
    let path = resolve(&root(db, chat), rel)?;
    if !path.is_file() {
        bail!("no file {rel}");
    }
    let old = versions(db, chat, rel)?;
    std::fs::remove_file(&path)?;
    for v in old {
        let _ = std::fs::remove_file(version_path(db, chat, rel, &v.id)?);
    }
    db.c().execute("DELETE FROM kept WHERE ws=?1 AND lower(path)=lower(?2)", rusqlite::params![chat, norm(rel)])?;
    crate::comment::forget(db, |c| matches!(&c.item, crate::comment::Item::File { ws, path } if *ws == chat && key(path) == key(rel)))?;
    db.file_forget(chat, &key(rel))
}

/// Whether a file counts as outside content now: unless Mimir wrote it from a clean conversation and nothing has
/// changed it since.
pub fn outside(db: &crate::db::Db, chat: i64, rel: &str, path: &Path) -> Result<bool> {
    Ok(match db.file_tainted(chat, &key(rel))? {
        Some((tainted, at)) => tainted || at != mtime(path),
        None => true,
    })
}

/// An earlier version of a file. `id` names it among that file's versions only: `<milliseconds>-c` (clean) or
/// `-o` (outside content), or `L<seconds>` for one kept by an older Mimir (whose mark wasn't kept: outside content).
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Version {
    pub id: String,
    /// When it was put aside (replaced), in seconds.
    pub at: i64,
    pub outside: bool,
    pub size: u64,
}

/// Versions are kept as <history>/v/<the file's path>@<id>: the path as it is, so two files can never share a name
/// (an older Mimir flattened "a/b.md" to "a__b.md", the same as a file called that). Everything after the last "@" is
/// the id, so a file named "x@1-c" has versions "x@1-c@<id>", never taken for x's.
const VERSIONS: &str = "v";

/// macOS and Windows see Notes/A.md and notes/a.md as one file.
fn fold(s: &str) -> String {
    if cfg!(any(target_os = "macos", windows)) { s.to_lowercase() } else { s.to_string() }
}

/// A path as the file system sees it: no ./ or //.
fn norm(rel: &str) -> String {
    Path::new(rel.trim()).components().filter_map(|c| match c {
        Component::Normal(n) => Some(n.to_string_lossy().to_string()),
        _ => None,
    }).collect::<Vec<_>>().join("/")
}

/// An older Mimir's name for a file's versions.
fn legacy(rel: &str) -> String {
    norm(rel).replace('/', "__")
}

/// Every file's versions in a workspace's history, by file (folded path); older Mimir's by their flattened name.
#[derive(Default)]
pub struct History {
    new: std::collections::HashMap<String, Vec<Version>>,
    old: std::collections::HashMap<String, Vec<Version>>,
}

/// The history folder, if it's there and no link (a link could point anywhere).
fn history_dir(db: &crate::db::Db, ws: i64) -> Option<PathBuf> {
    let h = history(db, ws);
    (h.symlink_metadata().is_ok_and(|m| m.is_dir())).then_some(h)
}

pub fn history_of(db: &crate::db::Db, ws: i64) -> History {
    let mut out = History::default();
    let Some(h) = history_dir(db, ws) else { return out };
    let size = |p: &Path| std::fs::symlink_metadata(p).map_or(0, |m| m.len());
    for e in std::fs::read_dir(&h).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some((base, secs)) = name.rsplit_once('.').filter(|(_, d)| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
            && e.file_type().is_ok_and(|t| t.is_file())
            && let Ok(secs) = secs.parse::<i64>()
        {
            out.old.entry(fold(base)).or_default().push(Version { id: format!("L{secs}"), at: secs, outside: true, size: size(&e.path()) });
        }
    }
    fn walk(dir: &Path, at: &str, out: &mut History) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let (name, Ok(t)) = (e.file_name().to_string_lossy().to_string(), e.file_type()) else { continue };
            let rel = if at.is_empty() { name.clone() } else { format!("{at}/{name}") };
            if t.is_dir() {
                walk(&e.path(), &rel, out);
            } else if t.is_file()
                && let Some((base, id)) = rel.rsplit_once('@')
                && let Some((ms, mark)) = id.split_once('-')
                && (mark == "c" || mark == "o")
                && let Ok(ms) = ms.parse::<i64>()
            {
                let size = e.metadata().map_or(0, |m| m.len());
                out.new.entry(fold(base)).or_default().push(Version { id: id.to_string(), at: ms / 1000, outside: mark == "o", size });
            }
        }
    }
    if !h.join(VERSIONS).symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        walk(&h.join(VERSIONS), "", &mut out);
    }
    out
}

impl History {
    /// A file's versions, newest first. `known` is every file in the workspace: an older Mimir's version is shown only
    /// when no other file there has the same flattened name (it can't be told whose it was).
    pub fn of(&self, rel: &str, known: &[String]) -> Vec<Version> {
        let mut v = self.new.get(&fold(&norm(rel))).cloned().unwrap_or_default();
        let flat = fold(&legacy(rel));
        if let Some(old) = self.old.get(&flat)
            && !known.iter().any(|k| fold(&norm(k)) != fold(&norm(rel)) && legacy(k).to_lowercase() == flat.to_lowercase())
        {
            v.extend(old.iter().cloned());
        }
        let order = |x: &Version| x.id.strip_prefix('L').map_or_else(|| x.id.split('-').next().and_then(|m| m.parse().ok()).unwrap_or(0), |s| s.parse::<i64>().unwrap_or(0) * 1000);
        v.sort_by_key(|x| std::cmp::Reverse(order(x)));
        v
    }
}

/// The files of a workspace an older Mimir's version could belong to: what's in it now (for a folder the person chose,
/// what Mimir wrote there).
fn known(db: &crate::db::Db, ws: i64) -> Vec<String> {
    if is_users(db, ws) { marked(db, ws).into_iter().map(|(rel, ..)| rel).collect() } else { list_in(&root(db, ws), "", 5000).unwrap_or_default().into_iter().map(|(r, _)| r).collect() }
}

/// A file's earlier versions, newest first.
pub fn versions(db: &crate::db::Db, ws: i64, rel: &str) -> Result<Vec<Version>> {
    resolve(&root(db, ws), rel)?;
    Ok(history_of(db, ws).of(rel, &known(db, ws)))
}

/// Where one of a file's versions is, from its id (never a path a caller gave).
fn version_path(db: &crate::db::Db, ws: i64, rel: &str, id: &str) -> Result<PathBuf> {
    let h = history(db, ws);
    let ok = match id.strip_prefix('L') {
        Some(secs) => !secs.is_empty() && secs.chars().all(|c| c.is_ascii_digit()),
        None => id.split_once('-').is_some_and(|(ms, m)| !ms.is_empty() && ms.chars().all(|c| c.is_ascii_digit()) && (m == "c" || m == "o")),
    };
    if !ok {
        bail!("no such version");
    }
    Ok(match id.strip_prefix('L') {
        Some(secs) => h.join(format!("{}.{secs}", legacy(rel))),
        None => resolve_to(&h.join(VERSIONS), &format!("{}@{id}", norm(rel)), PATH_MAX + VERSION_MAX)?,
    })
}

/// A version's text, and whether it's outside content. Only one listed for this file.
pub fn version_text(db: &crate::db::Db, ws: i64, rel: &str, id: &str) -> Result<(String, bool)> {
    let v = versions(db, ws, rel)?.into_iter().find(|v| v.id == id).context("that version is gone")?;
    let bytes = std::fs::read(version_path(db, ws, rel, id)?)?;
    Ok((String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("that version isn't text"))?, v.outside))
}

/// Put the file's current text aside as its newest earlier version, with its mark; keeps the last KEEP_VERSIONS.
/// Returns the version's id. Several in one second (or millisecond) each get their own, in order.
fn keep_version(db: &crate::db::Db, ws: i64, rel: &str, path: &Path) -> Result<String> {
    let mark = if outside(db, ws, rel, path)? { "o" } else { "c" };
    let dir = history(db, ws).join(VERSIONS);
    if [history(db, ws), dir.clone()].iter().any(|d| d.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())) {
        bail!("the workspace's history folder is a link; not writing through it");
    }
    let mut ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    // Never before the newest one already kept (a clock set back), so the newest is always the last put aside.
    if let Some(last) = history_of(db, ws).new.get(&fold(&norm(rel))).and_then(|v| v.iter().filter_map(|x| x.id.split('-').next()?.parse::<i64>().ok()).max()) {
        ms = ms.max(last + 1);
    }
    let base = norm(rel);
    let free = |ms: i64| ["c", "o"].iter().all(|m| dir.join(format!("{base}@{ms}-{m}")).symlink_metadata().is_err());
    while !free(ms) {
        ms += 1;
    }
    let id = format!("{ms}-{mark}");
    let to = resolve_to(&dir, &format!("{base}@{id}"), PATH_MAX + VERSION_MAX)?;
    std::fs::create_dir_all(to.parent().context("no folder")?)?;
    std::fs::copy(path, &to)?;
    for v in versions(db, ws, rel)?.into_iter().skip(KEEP_VERSIONS) {
        let _ = std::fs::remove_file(version_path(db, ws, rel, &v.id)?);
    }
    Ok(id)
}

/// Bring an earlier version back as the newest: the current text is kept as a version first (so this can be undone
/// by bringing that one back), and the file takes the version's mark. Returns the id of the version it replaced.
pub fn restore(db: &crate::db::Db, ws: i64, rel: &str, id: &str) -> Result<String> {
    let (text, outside) = version_text(db, ws, rel, id)?;
    if !resolve(&root(db, ws), rel)?.is_file() {
        bail!("no file {rel}");
    }
    put(db, ws, rel, &text, "replace", outside)?.1.context("nothing was replaced")
}

/// What the Library shows of a workspace: (path, outside content, when changed in seconds, size, Mimir wrote it). In a
/// folder the person chose, only what Mimir wrote there.
pub fn library(db: &crate::db::Db, ws: i64) -> Vec<(String, bool, i64, u64, bool)> {
    if is_users(db, ws) {
        return marked(db, ws).into_iter().map(|(r, o, at, n)| (r, o, at, n, true)).collect();
    }
    let root = root(db, ws);
    list_in(&root, "", 5000)
        .unwrap_or_default()
        .into_iter()
        .map(|(rel, n)| {
            let p = root.join(&rel);
            let mark = db.file_tainted(ws, &key(&rel)).ok().flatten();
            let outside = mark.is_none_or(|(t, at)| t || at != mtime(&p));
            (rel, outside, mtime(&p) / 1000, n, mark.is_some())
        })
        .collect()
}

/// The files Mimir wrote in a workspace (marked), as they're named on disk, with (outside content, when changed in
/// seconds, size). For a folder the person chose, which may hold thousands of their own.
pub fn marked(db: &crate::db::Db, ws: i64) -> Vec<(String, bool, i64, u64)> {
    let root = root(db, ws);
    let keys: Vec<(String, bool, i64)> = {
        let c = db.c();
        let Ok(mut st) = c.prepare("SELECT path, tainted, mtime FROM files WHERE chat_id=?1") else { return vec![] };
        st.query_map([ws], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map(|v| v.flatten().collect()).unwrap_or_default()
    };
    let mut out = vec![];
    for (key, tainted, at) in keys {
        // The mark's name is in lower case: the file as the disk has it, one folder at a time.
        let mut real = vec![];
        let mut dir = root.clone();
        for part in key.split('/') {
            let hit = if dir.join(part).symlink_metadata().is_ok() {
                Some(part.to_string())
            } else {
                std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.to_lowercase() == part)
            };
            let Some(hit) = hit else { break };
            dir.push(&hit);
            real.push(hit);
        }
        if real.len() != key.split('/').count() {
            continue;
        }
        let rel = real.join("/");
        let Ok(path) = resolve(&root, &rel) else { continue };
        let Ok(m) = std::fs::metadata(&path) else { continue };
        if m.is_file() {
            out.push((rel, tainted || at != mtime(&path), mtime(&path) / 1000, m.len()));
        }
    }
    out
}

/// A file a bot sends to its chat: saved under <home>/media (pruned with the photos after 60 days) as
/// `sent-<chat>-<random>-<name>`, and named at the end of the reply by a `[[file:…]]` line. The chat apps turn the
/// line into an upload, the app shows it in place. The random part means a name can't be guessed from another chat.
pub const SENT_MARK: &str = "[[file:";

/// Save a file to send with this run's reply.
pub fn send(db: &crate::db::Db, chat: i64, run: i64, name: &str, bytes: &[u8]) -> Result<String> {
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).take(80).collect();
    let saved = format!("sent-{chat}-{}-{}", crate::random_hex(8)?, name.trim_start_matches('.'));
    let dir = db.dir().join("media");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(&saved), bytes)?;
    let key = format!("outbox:{run}");
    let mut all: Vec<String> = db.setting(&key)?.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    if all.len() >= 5 {
        bail!("at most 5 files with one reply");
    }
    all.push(saved);
    db.set_setting(&key, &serde_json::to_string(&all)?)?;
    Ok(name)
}

/// The `[[file:…]]` lines for the files this run sent.
pub fn sent_lines(db: &crate::db::Db, run: i64) -> String {
    let all: Vec<String> = db.setting(&format!("outbox:{run}")).ok().flatten().and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    all.iter().map(|n| format!("\n{SENT_MARK}{n}]]")).collect()
}

/// A reply's text without its `[[file:…]]` lines, and the files they name.
pub fn split_sent(text: &str) -> (String, Vec<String>) {
    let mut files = vec![];
    let kept: Vec<&str> = text
        .lines()
        .filter(|l| match l.trim().strip_prefix(SENT_MARK).and_then(|r| r.strip_suffix("]]")) {
            Some(n) => {
                files.push(n.to_string());
                false
            }
            None => true,
        })
        .collect();
    (kept.join("\n").trim_end().to_string(), files)
}

/// A sent file on disk, if `name` is one this chat sent (and nothing else: no paths, no other chat's files), with the
/// name it had before it was saved.
pub fn sent_path(home: &Path, chat: i64, name: &str) -> Option<(PathBuf, String)> {
    let rest = name.strip_prefix(&format!("sent-{chat}-"))?;
    let (_, shown) = rest.split_once('-')?;
    if name.contains(['/', '\\']) || name.contains("..") || shown.is_empty() {
        return None;
    }
    let p = home.join("media").join(name);
    p.is_file().then(|| (p, shown.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sent_files_go_with_the_reply_of_their_chat_only() {
        let home = std::env::temp_dir().join(format!("mimir-sent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let db = crate::db::Db::open(&home.join("mimir.db")).unwrap();
        assert_eq!(send(&db, 3, 7, "my report (v2).md", b"hi").unwrap(), "my_report__v2_.md");
        let lines = sent_lines(&db, 7);
        let (text, files) = split_sent(&format!("Here it is.{lines}"));
        assert_eq!(text, "Here it is.");
        assert_eq!(files.len(), 1);
        assert_eq!(sent_path(&home, 3, &files[0]).unwrap().1, "my_report__v2_.md");
        assert!(sent_path(&home, 4, &files[0]).is_none(), "another chat's file");
        assert!(sent_path(&home, 3, "sent-3-x-../../mimir.db").is_none());
        assert_eq!(sent_lines(&db, 8), "", "another run");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_folder_goes_as_one_zip() {
        let home = std::env::temp_dir().join(format!("mimir-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let db = crate::db::Db::open(&home.join("mimir.db")).unwrap();
        for f in ["skills/seo/SKILL.md", "skills/seo/refs/a.md", "skills/seo/refs/b.md", "other.md"] {
            write(&db, 3, f, f, "create", false).unwrap();
        }
        assert!(zip_folder(&db, 3, "other.md").unwrap().is_none(), "a file isn't a folder");
        let (name, bytes) = zip_folder(&db, 3, "skills/seo/").unwrap().unwrap();
        assert_eq!(name, "seo.zip");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<String> = z.file_names().map(String::from).collect();
        names.sort();
        assert_eq!(names, ["seo/SKILL.md", "seo/refs/a.md", "seo/refs/b.md"]);
        let mut text = String::new();
        std::io::Read::read_to_string(&mut z.by_name("seo/refs/b.md").unwrap(), &mut text).unwrap();
        assert_eq!(text, "skills/seo/refs/b.md");
        assert!(zip_folder(&db, 3, "../x").is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_export_copies_into_a_folder_of_the_users_and_nowhere_else() {
        let home = std::env::temp_dir().join(format!("mimir-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("data")).unwrap();
        let db = crate::db::Db::open(&home.join("data").join("mimir.db")).unwrap();
        for f in ["skills/seo/SKILL.md", "skills/seo/refs/a.md"] {
            write(&db, 3, f, f, "create", false).unwrap();
        }
        let out = home.join("out").join("skills");
        let said = export(&db, 3, "skills/seo", out.to_str().unwrap(), false).unwrap();
        assert!(said.starts_with("Copied 2 file(s) to ") && said.contains("seo"), "{said}");
        assert_eq!(std::fs::read_to_string(out.join("seo/refs/a.md")).unwrap(), "skills/seo/refs/a.md");
        // Again: it's there now, so only with replace.
        assert!(export(&db, 3, "skills/seo", out.to_str().unwrap(), false).unwrap_err().to_string().contains("already exist"));
        assert_eq!(export_plan(&db, 3, "skills/seo", out.to_str().unwrap()).unwrap().2, 2);
        export(&db, 3, "skills/seo", out.to_str().unwrap(), true).unwrap();
        // Never the system's folders, the root, the home folder itself, Mimir's own data, or relative paths.
        let me = crate::user_home().unwrap();
        for bad in ["/", "/etc", "/usr/local/x", "~", "~/.ssh", "relative/dir", "/tmp/../etc"] {
            assert!(export_dir(&db, bad).is_err(), "{bad}");
        }
        assert!(export_dir(&db, home.join("data").join("x").to_str().unwrap()).is_err(), "Mimir's data");
        assert!(export_dir(&db, &format!("{}/.claude/skills", me.display())).is_ok());
        // Export folders set: only into one of those (and below), never elsewhere.
        assert_eq!(set_export_folders(&db, &[out.display().to_string()]).unwrap().len(), 1);
        assert!(export(&db, 3, "skills/seo", out.to_str().unwrap(), true).is_ok());
        let e = export_dir(&db, &format!("{}/.claude/skills", me.display())).unwrap_err().to_string();
        assert!(e.contains("Export folders"), "{e}");
        assert!(set_export_folders(&db, &["/etc".into()]).is_err(), "not a system folder either");
        set_export_folders(&db, &[]).unwrap();
        // A link below the destination (its "seo" folder pointing elsewhere) is refused, before and while copying.
        #[cfg(unix)]
        {
            let (dest, elsewhere) = (home.join("dest"), home.join("elsewhere"));
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::create_dir_all(&elsewhere).unwrap();
            std::os::unix::fs::symlink(&elsewhere, dest.join("seo")).unwrap();
            let e = export_plan(&db, 3, "skills/seo", dest.to_str().unwrap()).unwrap_err().to_string();
            assert!(e.contains("is a link"), "{e}");
            assert!(export(&db, 3, "skills/seo", dest.to_str().unwrap(), true).is_err());
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing written through the link");
        }
        // A folder too big to go whole is refused, not cut short.
        for i in 0..=WHOLE_MAX {
            write(&db, 3, &format!("big/f{i}.md"), "x", "create", false).unwrap();
        }
        assert!(export_plan(&db, 3, "big", out.to_str().unwrap()).unwrap_err().to_string().contains("more than 2000"));
        assert!(zip_folder(&db, 3, "big").is_err());
        assert_eq!(list(&db, 3, "big").unwrap().len(), 200, "listing still shows the first 200");
        // A link to a system folder is followed to where it really goes, and refused there.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", home.join("etc-link")).unwrap();
            assert!(export_dir(&db, home.join("etc-link").join("x").to_str().unwrap()).is_err());
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn paths_stay_inside_and_files_keep_their_mark() {
        let home = std::env::temp_dir().join(format!("mimir-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let db = crate::db::Db::open(&home.join("mimir.db")).unwrap();
        for bad in ["../x", "/etc/passwd", "a/../../x", ".history/x", "", "notes/.secret"] {
            assert!(write(&db, 3, bad, "x", "create", false).is_err(), "{bad}");
        }
        assert_eq!(write(&db, 3, "notes/todo.md", "- milk\n", "create", false).unwrap(), "created notes/todo.md");
        assert!(write(&db, 3, "notes/todo.md", "x", "create", false).is_err(), "create won't overwrite");
        write(&db, 3, "notes/todo.md", "- eggs\n", "append", false).unwrap();
        assert_eq!(read(&db, 3, "notes/todo.md").unwrap(), ("- milk\n- eggs\n".into(), false));
        assert!(write(&db, 3, "notes/todo.md", "- bread\n", "replace", false).unwrap().contains("previous version"));
        assert_eq!(list(&db, 3, "").unwrap(), vec![("notes/todo.md".to_string(), 8)], "history isn't listed");
        assert!(read(&db, 4, "notes/todo.md").is_err(), "another chat's workspace");
        // Written after outside content: marked, and appending clean text keeps the mark.
        write(&db, 3, "page.md", "from a page", "create", true).unwrap();
        write(&db, 3, "page.md", " more", "append", false).unwrap();
        assert!(read(&db, 3, "page.md").unwrap().1);
        // Dropped in by hand: outside content.
        std::fs::write(root(&db, 3).join("dropped.txt"), "hello").unwrap();
        assert!(read(&db, 3, "dropped.txt").unwrap().1);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", root(&db, 3).join("etc")).unwrap();
            assert!(read(&db, 3, "etc/hosts").is_err(), "no following links out");
        }
        // Another name for the same file shares its mark; a change made outside Mimir counts as outside content.
        write(&db, 3, "clean.md", "mine", "create", false).unwrap();
        write(&db, 3, "./Clean.md", "a page's words", "replace", true).unwrap();
        assert!(read(&db, 3, "clean.md").unwrap().1, "the alias's mark is the file's mark");
        write(&db, 3, "mine.md", "mine", "create", false).unwrap();
        assert!(!read(&db, 3, "mine.md").unwrap().1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root(&db, 3).join("mine.md"), "edited by hand").unwrap();
        assert!(read(&db, 3, "mine.md").unwrap().1, "changed outside Mimir");
        delete(&db, 3, "notes/todo.md").unwrap();
        assert!(read(&db, 3, "notes/todo.md").is_err());
        let _ = std::fs::remove_dir_all(&home);
    }
}
