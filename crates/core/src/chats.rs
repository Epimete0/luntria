//! Conversations, kept on this device: one file each. They outlive every machine.

use crate::engine::{File, Photo, Recap, Turn};
use crate::error::{Code, Error, Result};
use crate::store;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// Unix milliseconds of the last change.
    pub updated: u64,
    /// All of them, always: `recap` is only what the model reads in the place of the first ones.
    pub turns: Vec<Turn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap: Option<Recap>,
    #[serde(default)]
    pub incomplete: bool,
}

/// Text as the window reads it (`plain` in attach.tsx): UTF-8, UTF-16 with its mark, or windows-1252, which Excel writes in a CSV.
fn plain(body: &[u8]) -> Option<String> {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = body[2..].chunks_exact(2).map(|c| unit([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&units))
    };
    match body {
        [0xff, 0xfe, ..] => return wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    // No text has these bytes, and every other kind of file has them soon.
    let pdf = body[..body.len().min(1024)].windows(5).any(|w| w == b"%PDF-");
    if pdf || body.iter().any(|c| matches!(c, 0..=8 | 14..=26)) {
        return None;
    }
    Some(match std::str::from_utf8(body) {
        Ok(text) => text.trim_start_matches('\u{feff}').into(),
        Err(_) => body.iter().map(|&c| if let 0x80..=0x9f = c { HIGH[c as usize - 0x80] } else { c as char }).collect(),
    })
}

/// A conversation with its last answer.
#[derive(Debug, Clone, Serialize)]
pub struct Answered {
    #[serde(flatten)]
    pub chat: Chat,
    /// What cut the answer, if something did. The part that came is in the chat.
    pub problem: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub updated: u64,
}

type Index = HashMap<PathBuf, (SystemTime, u64, Summary)>;
pub struct Chats(PathBuf, Mutex<Index>);

/// The window makes them much smaller: this only stops what is not a photo of a chat.
const BIGGEST_PHOTO: usize = 8_000_000;
/// In letters. No model of Fragua reads more at once, and the window has the same limit.
const LONGEST_FILE: usize = 400_000;

impl Chats {
    pub fn new(home: &Path) -> Self {
        Self(home.join("chats"), Mutex::default())
    }

    fn file(&self, id: &str) -> Result<PathBuf> {
        // Only ids made by us: a name from outside must never leave the folder.
        let id = uuid::Uuid::parse_str(id).map_err(|_| Error::new(Code::BadInput, "bad chat id"))?;
        Ok(self.0.join(format!("{id}.json")))
    }

    fn photo_file(&self, name: &str) -> Result<PathBuf> {
        if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::new(Code::BadInput, "bad photo name"));
        }
        Ok(self.0.with_file_name("photos").join(name))
    }

    /// Keeps a photo beside the chats and gives its name: its checksum.
    pub fn add_photo(&self, body: &[u8]) -> Result<String> {
        if body.is_empty() || body.len() > BIGGEST_PHOTO {
            return Err(Error::new(Code::TooBig, format!("{} MB", BIGGEST_PHOTO / 1_000_000)));
        }
        if !body.starts_with(b"\xff\xd8\xff") && !body.starts_with(b"\x89PNG") {
            return Err(Error::new(Code::WrongFile, "jpg, png"));
        }
        let name = crate::hex(&Sha256::digest(body));
        let path = self.photo_file(&name)?;
        if !path.exists() {
            store::write_bytes(&path, body)?;
        }
        Ok(name)
    }

    /// Puts a file in a question: a photo, or anything that is plain text. A PDF needs a reader, which is in the window.
    pub fn attach(&self, turn: &mut Turn, name: &str, body: &[u8]) -> Result<()> {
        if body.starts_with(b"\xff\xd8\xff") || body.starts_with(b"\x89PNG") {
            turn.photos.push(Photo { name: name.into(), sha256: self.add_photo(body)? });
            return Ok(());
        }
        let text = plain(body).ok_or_else(|| Error::new(Code::WrongFile, "txt, md, csv, json, jpg, png…"))?;
        if text.trim().is_empty() || text.chars().count() > LONGEST_FILE {
            return Err(Error::new(Code::TooBig, format!("{LONGEST_FILE} letras")));
        }
        turn.files.push(File { name: name.into(), text });
        Ok(())
    }

    pub fn photo(&self, name: &str) -> Result<Vec<u8>> {
        std::fs::read(self.photo_file(name)?).map_err(|_| Error::new(Code::Storage, "that photo is no longer on this device"))
    }

    /// Deletes the photos that no chat shows: those of `gone`, and the ones that were never sent once a day has passed.
    fn sweep(&self, gone: &[String]) {
        let Ok(photos) = std::fs::read_dir(self.0.with_file_name("photos")) else { return };
        let all: Vec<_> = photos.flatten().map(|f| f.path()).collect();
        if all.is_empty() {
            return;
        }
        let Ok(chats) = std::fs::read_dir(&self.0) else { return };
        let mut used = String::new();
        for chat in chats.flatten() {
            // If one cannot be read there is no telling which photos it shows.
            let Ok(text) = std::fs::read_to_string(chat.path()) else { return };
            used += &text;
        }
        for path in all {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let old = path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(86400));
            if (old || gone.iter().any(|g| *g == name)) && !used.contains(&*name) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }

    fn metadata(index: &mut Index, path: &Path) -> Option<Summary> {
        let file = std::fs::metadata(path).ok()?;
        let modified = file.modified().ok()?;
        if let Some((date, len, entry)) = index.get(path) {
            if modified == *date && file.len() == *len {
                return Some(entry.clone());
            }
        }
        // Skip the message bodies even on the first scan.
        let entry = store::read::<Summary>(path).ok()??;
        if path.file_stem()?.to_str()? != entry.id {
            return None;
        }
        index.insert(path.to_owned(), (modified, file.len(), entry.clone()));
        Some(entry)
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        let dir = match std::fs::read_dir(&self.0) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            d => d?,
        };
        let mut index = self.1.lock().unwrap_or_else(|e| e.into_inner());
        let mut all: Vec<Summary> = dir
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            // One broken file must not hide the others.
            .filter_map(|p| Self::metadata(&mut index, &p))
            .collect();
        all.sort_by_key(|chat| std::cmp::Reverse(chat.updated));
        Ok(all)
    }

    pub fn open(&self, id: &str) -> Result<Chat> {
        store::read(&self.file(id)?)?.ok_or_else(|| Error::new(Code::BadInput, "no such chat"))
    }

    /// The summary to go on with, if the conversation still begins as when it was made.
    pub fn recap(&self, id: Option<&str>, turns: &[Turn]) -> Option<Recap> {
        let kept = self.open(id?).ok()?;
        let recap = kept.recap?;
        let same = turns.get(..recap.turns)? == kept.turns.get(..recap.turns)?;
        (same && turns.get(recap.turns)?.role == "user").then_some(recap)
    }

    /// A stopped answer is worth keeping, but thoughts alone must not leave an unanswered turn.
    pub fn save_answer(&self, id: Option<&str>, mut turns: Vec<Turn>, recap: Option<Recap>, answer: String, result: Result<()>) -> Result<Answered> {
        if answer.trim().is_empty() {
            result?;
            return Err(Error::new(Code::Remote, "the model returned no answer"));
        }
        turns.push(Turn::new("assistant", answer));
        let chat = self.persist(id, turns, recap, result.is_err())?;
        Ok(Answered { chat, problem: result.err().filter(|e| e.code != Code::Cancelled) })
    }

    /// Saves the turns under `id`, or as a new chat without one.
    pub fn save(&self, id: Option<&str>, turns: Vec<Turn>, recap: Option<Recap>) -> Result<Chat> {
        self.persist(id, turns, recap, false)
    }

    pub(crate) fn persist(&self, id: Option<&str>, turns: Vec<Turn>, recap: Option<Recap>, incomplete: bool) -> Result<Chat> {
        let id = id.map_or_else(|| uuid::Uuid::new_v4().to_string(), String::from);
        let path = self.file(&id)?;
        let first = turns.iter().find(|t| t.role == "user");
        let attached = || first.and_then(|t| t.files.first().map(|f| &f.name).or(t.photos.first().map(|p| &p.name)));
        let line = first.and_then(|t| t.content.trim().lines().next()).or_else(|| attached().map(|n| n.trim())).unwrap_or("");
        let mut title: String = line.chars().take(60).collect();
        if line.chars().count() > 60 {
            title.push('…');
        }
        let updated = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let mut index = self.1.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = Self::metadata(&mut index, &path) {
            title = entry.title;
        } else if path.exists() {
            return Err(Error::new(Code::Storage, "unable to read existing conversation"));
        }
        let chat = Chat { id, title, updated, turns, recap, incomplete };
        store::write(&path, &chat)?;
        index.remove(&path);
        Ok(chat)
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 80 || title.chars().any(char::is_control) {
            return Err(Error::new(Code::BadInput, "invalid title"));
        }
        let path = self.file(id)?;
        let mut index = self.1.lock().unwrap_or_else(|e| e.into_inner());
        let mut chat = self.open(id)?;
        chat.title = title.into();
        store::write(&path, &chat)?;
        index.remove(&path);
        Ok(())
    }

    pub fn export(&self, id: &str, folder: &Path) -> Result<PathBuf> {
        let mut chat = self.open(id)?;
        // No worker identifiers or generated memory in a user export.
        chat.recap = None;
        let mut data = serde_json::to_value(&chat).map_err(|e| Error::new(Code::Storage, e))?;
        for photo in chat.turns.iter().flat_map(|t| &t.photos) {
            if let Ok(body) = self.photo(&photo.sha256) {
                data["photos"][&photo.sha256] = STANDARD.encode(body).into();
            }
        }
        let data = serde_json::to_vec_pretty(&data).map_err(|e| Error::new(Code::Storage, e))?;
        crate::plugins::save(folder, &format!("fragua-{id}.json"), &data)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let path = self.file(id)?;
        let photos: Vec<_> = self.open(id).map_or(vec![], |c| c.turns.into_iter().flat_map(|t| t.photos).map(|p| p.sha256).collect());
        let mut index = self.1.lock().unwrap_or_else(|e| e.into_inner());
        index.remove(&path);
        std::fs::remove_file(path)?;
        self.sweep(&photos);
        Ok(())
    }
}

#[test]
fn photos_live_as_long_as_the_chats_that_show_them() {
    let home = tempfile::tempdir().unwrap();
    let chats = Chats::new(home.path());
    assert_eq!(chats.add_photo(b"GIF89a").unwrap_err().code, Code::WrongFile);
    assert_eq!(chats.add_photo(b"").unwrap_err().code, Code::TooBig);
    assert_eq!(chats.photo("../chats").unwrap_err().code, Code::BadInput);
    let body = b"\xff\xd8\xffphoto";
    let name = chats.add_photo(body).unwrap();
    assert_eq!((chats.add_photo(body).unwrap(), chats.photo(&name).unwrap()), (name.clone(), body.to_vec()));
    let draft = chats.add_photo(b"\x89PNG").unwrap();
    let mut turn = Turn::new("user", "");
    chats.attach(&mut turn, "cat.jpg", body).unwrap();
    chats.attach(&mut turn, "a.csv", "\u{feff}ñ;1".as_bytes()).unwrap();
    assert_eq!((turn.photos[0].sha256.as_str(), turn.files[0].text.as_str()), (name.as_str(), "ñ;1"));
    for (text, body) in [("año: 5 €", &b"a\xf1o: 5 \x80"[..]), ("ñ1", b"\xff\xfe\xf1\x001\0"), ("ñ1", b"\xfe\xff\0\xf1\x001")] {
        chats.attach(&mut turn, "x", body).unwrap();
        assert_eq!(turn.files.last().unwrap().text, text);
    }
    for bad in [&b"%PDF-1.7\nplain"[..], b"a\0b", b"PK\x03\x04"] {
        assert_eq!(chats.attach(&mut turn, "x", bad).unwrap_err().code, Code::WrongFile);
    }
    for bad in ["  ".to_string(), "a".repeat(LONGEST_FILE + 1)] {
        assert_eq!(chats.attach(&mut turn, "x", bad.as_bytes()).unwrap_err().code, Code::TooBig);
    }
    turn.files.clear();
    let one = chats.save(None, vec![turn.clone()], None).unwrap();
    let two = chats.save(None, vec![turn], None).unwrap();
    assert_eq!(one.title, "cat.jpg");
    let file = chats.export(&one.id, home.path()).unwrap();
    assert_eq!(store::read::<serde_json::Value>(&file).unwrap().unwrap()["photos"][&name], STANDARD.encode(body));
    chats.delete(&one.id).unwrap();
    assert!(chats.photo(&name).is_ok(), "the other chat shows it too");
    chats.delete(&two.id).unwrap();
    assert_eq!(chats.photo(&name).unwrap_err().code, Code::Storage);
    assert!(chats.photo(&draft).is_ok(), "it may be about to be sent");
}

#[test]
fn interrupted_chat_survives_and_keeps_its_title() {
    let home = tempfile::tempdir().unwrap();
    let chats = Chats::new(home.path());
    let turns = vec![Turn::new("user", "hola")];
    let c = chats.persist(None, turns.clone(), None, true).unwrap();
    assert!(chats.open(&c.id).unwrap().incomplete);
    assert_eq!(chats.list().unwrap()[0].title, "hola");
    assert!(chats.rename(&c.id, "  ").is_err());
    chats.rename(&c.id, "  otro  ").unwrap();
    assert_eq!(chats.list().unwrap()[0].title, "otro");
    chats.save_answer(Some(&c.id), turns, Some(Recap::default()), "answer".into(), Ok(())).unwrap();
    let path = chats.export(&c.id, home.path()).unwrap();
    let saved = store::read::<Chat>(&path).unwrap().unwrap();
    assert_eq!(saved.title, "otro");
    assert!(!saved.incomplete);
    assert!(saved.recap.is_none());
    assert_eq!(saved.turns.len(), 2);
}
