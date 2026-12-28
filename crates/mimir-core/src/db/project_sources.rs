//! One explicitly attached passage. The picker gets labels first, then opens one
//! source. Only the reviewed text, never the label or path, reaches the model.
use super::*;
use crate::shelf;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(serde::Deserialize)]
pub struct ProjectSource {
    pub item: Value,
    pub version: String,
    pub text: String,
}

fn available(e: &EntryRow) -> bool {
    e.status == "active" && e.for_bot == 0 && e.valid_until.is_none_or(|end| end > now())
}

fn memory_label(e: &EntryRow) -> Value {
    json!({"item": {"kind":"memory", "id":e.id}, "key":format!("memory:{}", e.id),
        "section":"memory", "name":e.title, "bot_id":e.bot_id, "at":e.created_at, "outside":e.tainted})
}

impl Db {
    pub(crate) fn project_sources(&self) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        for item in shelf::list(self, &self.dir())? {
            if item.size <= 1_000_000 {
                items.push(serde_json::to_value(item)?);
            }
        }
        items.extend(self.entries("chat:0")?.iter().filter(|e| available(e)).map(memory_label));
        Ok(items)
    }

    pub(crate) fn project_source(&self, item: &Value) -> Result<Value> {
        let (label, text) = if item["kind"] == "memory" {
            let id = item["id"].as_i64().context("choose a memory")?;
            let entry = self.entries("chat:0")?.into_iter().find(|e| e.id == id && available(e))
                .context("that memory is no longer available to share")?;
            (memory_label(&entry), entry.body)
        } else {
            // Use the Library's ownership and path checks on preview AND dispatch.
            let mut opened = shelf::open(self, &self.dir(), &shelf::Ref::from_json(item)?)?
                .context("that source is no longer in the Library")?;
            let Value::String(text) = opened["text"].take() else { bail!("choose a text file up to 1 MB, a kept reply or a card") };
            (opened["item"].take(), text)
        };
        if text.len() > 1_000_000 || text.contains('\0') || text.trim().is_empty() {
            bail!("choose a nonempty text source up to 1 MB");
        }
        // Cover the entire original, even a same-second rewrite outside the selection.
        let version = format!("{:x}", Sha256::new().chain_update(serde_json::to_vec(&label)?).chain_update(text.as_bytes()).finalize());
        // Browser text selections use LF even for Windows files.
        Ok(json!({"label":label, "version":version, "text":text.replace("\r\n", "\n").replace('\r', "\n")}))
    }

    pub(super) fn check_project_source(&self, source: &ProjectSource) -> Result<()> {
        if source.text.trim().is_empty() || source.text.chars().count() > 8000 {
            bail!("select between 1 and 8,000 characters");
        }
        let current = self.project_source(&source.item)?;
        if current["version"] != source.version || !current["text"].as_str().is_some_and(|s| s.contains(&source.text)) {
            bail!("the source changed. Remove it and review the current version before asking");
        }
        Ok(())
    }
}
