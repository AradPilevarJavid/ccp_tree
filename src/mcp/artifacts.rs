use super::{invalid, limit, Cancellation, ErrorKind, Result, ServiceError};
use crate::estimate_tokens;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) const MAX_BYTES: usize = 2 * 1024 * 1024;
const SESSION_BYTES: usize = 8 * 1024 * 1024;
const MAX_ARTIFACTS: usize = 16;
const TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub(super) struct Artifacts(Mutex<BTreeMap<String, (Instant, String)>>);

impl Artifacts {
    pub fn insert(&self, text: String, cancellation: &Cancellation) -> Result<Value> {
        if text.len() > MAX_BYTES {
            return Err(limit("Artifact exceeds 2 MiB"));
        }
        let mut random = [0; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| ServiceError::new(ErrorKind::Io, "Cannot create artifact ID"))?;
        let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let summary = json!({
            "artifact_id": id,
            "bytes": text.len(),
            "estimated_tokens": estimate_tokens(&text),
            "preview": prefix(&text, 1024),
            "expires_in_seconds": TTL.as_secs()
        });
        let mut entries = self.0.lock().expect("artifact store");
        entries.retain(|_, (created, _)| created.elapsed() < TTL);
        if entries.len() >= MAX_ARTIFACTS
            || entries.values().map(|(_, text)| text.len()).sum::<usize>() + text.len()
                > SESSION_BYTES
        {
            return Err(limit("Session artifact capacity reached"));
        }
        cancellation.check()?;
        entries.insert(id, (Instant::now(), text));
        Ok(summary)
    }

    pub fn access(&self, id: &str, read: impl FnOnce(&str) -> Result<Value>) -> Result<Value> {
        if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid("Expected an artifact ID"));
        }
        let mut entries = self.0.lock().expect("artifact store");
        entries.retain(|_, (created, _)| created.elapsed() < TTL);
        let (_, text) = entries.get(id).ok_or_else(|| {
            ServiceError::new(ErrorKind::NotReady, "Artifact is unknown or expired")
        })?;
        read(text)
    }
}

pub(super) fn prefix(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(super) fn read(text: &str, offset: usize, bytes: usize) -> Result<Value> {
    let remainder = text
        .get(offset..)
        .ok_or_else(|| invalid("Expected a valid UTF-8 byte offset"))?;
    let page = prefix(remainder, bytes);
    if page.is_empty() && !remainder.is_empty() {
        return Err(limit("Page cannot fit the next character"));
    }
    let end = offset + page.len();
    Ok(json!({
        "text": page, "offset": offset, "end_offset": end,
        "next_offset": (end < text.len()).then_some(end)
    }))
}

pub(super) fn read_lines(text: &str, start: usize, count: usize, bytes: usize) -> Result<Value> {
    let lines = text.split_inclusive('\n').skip(start - 1);
    let mut page = String::new();
    let mut end = start - 1;
    let mut next = None;
    for line in lines {
        if end - (start - 1) == count || page.len() + line.len() > bytes {
            next = Some(end + 1);
            break;
        }
        page.push_str(line);
        end += 1;
    }
    if page.is_empty() && next.is_some() {
        return Err(limit(
            "Page cannot fit the next line. Read using byte offsets",
        ));
    }
    Ok(json!({
        "text": page, "start_line": start, "end_line": (end >= start).then_some(end),
        "next_line": next
    }))
}

pub(super) fn search(
    text: &str,
    literal: &str,
    start: usize,
    context: usize,
    count: usize,
    cancellation: &Cancellation,
) -> Result<Value> {
    let lines: Vec<_> = text.lines().collect();
    let mut matches = Vec::new();
    let mut next = None;
    for (index, line) in lines.iter().enumerate().skip(start - 1) {
        cancellation.check()?;
        if !line.contains(literal) {
            continue;
        }
        if matches.len() == count {
            next = Some(index + 1);
            break;
        }
        let first = index.saturating_sub(context);
        let last = (index + context + 1).min(lines.len());
        let preview = lines[first..last]
            .iter()
            .map(|line| prefix(line, 256))
            .collect::<Vec<_>>();
        matches.push(json!({
            "line": index + 1, "start_line": first + 1, "end_line": last,
            "preview": preview,
            "truncated": lines[first..last].iter().any(|line| line.len() > 256)
        }));
    }
    Ok(json!({"matches": matches, "next_line": next}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_ids_are_session_scoped_and_expire() {
        let session = Artifacts::default();
        let summary = session
            .insert("café\n".into(), &Cancellation::default())
            .unwrap();
        let id = summary["artifact_id"].as_str().unwrap();
        assert_eq!(
            session.access(id, |text| read(text, 0, 4)).unwrap()["text"],
            "caf"
        );
        assert!(Artifacts::default().access(id, |_| unreachable!()).is_err());
        session.0.lock().unwrap().get_mut(id).unwrap().0 -= TTL;
        assert!(session.access(id, |_| unreachable!()).is_err());
    }
}
