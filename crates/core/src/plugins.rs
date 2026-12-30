//! Plugins: other work for the graphics card, besides talking.
//!
//! A plugin is a folder in `plugins/` with a manifest (`plugin.json`) and one program
//! (`program.py`). The program runs only on the Colab machine, never on the computer of the
//! user: it gets one file and some options, and leaves one result. See `docs/PLUGINS.md`.

use crate::error::{Code, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The biggest file a plugin takes. Colab wants less than 50 MB in one go.
pub const BIGGEST: usize = 30_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plugin {
    pub id: String,
    pub version: String,
    /// Smallest GPU memory it needs, in GB.
    pub memory: u32,
    /// The program is ended after this long: it must not keep the machine on by hanging.
    pub minutes: u32,
    /// Endings of the files it takes.
    pub accept: Vec<String>,
    /// Name of the file it leaves.
    pub result: String,
    pub options: Vec<Choice>,
    pub es: Words,
    pub en: Words,
    pub license: String,
    #[serde(default)]
    pub packages: Vec<Value>,
    #[serde(default)]
    pub files: Vec<File>,
}

/// A number between `min` and `max`, or a yes or no.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub es: String,
    pub en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Words {
    pub name: String,
    pub about: String,
    /// What it is doing, what went wrong and what to look at in the result, by the key the program says.
    pub steps: BTreeMap<String, String>,
    pub errors: BTreeMap<String, String>,
    pub notes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub url: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// What a plugin left on the machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Made {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub report: Value,
}

macro_rules! bundled {
    ($($name:literal),*) => { [$((
        include_str!(concat!("../../../plugins/", $name, "/plugin.json")),
        include_str!(concat!("../../../plugins/", $name, "/program.py")),
    )),*] };
}

/// The ones that come with Fragua. To add one, put its folder in `plugins/` and its name here.
const ALL: [(&str, &str); 1] = bundled!["foto-a-stl"];

pub fn list() -> Vec<Plugin> {
    ALL.iter().map(|(manifest, _)| serde_json::from_str(manifest).expect("every plugin.json is checked by a test")).collect()
}

/// A plugin and its program.
pub fn find(id: &str) -> Result<(Plugin, &'static str)> {
    let i = list().into_iter().zip(ALL).find(|(p, _)| p.id == id);
    i.map(|(p, (_, program))| (p, program)).ok_or_else(|| Error::new(Code::BadInput, format!("no plugin is called {id}")))
}

impl Plugin {
    /// The ending of a file it takes, from its name.
    pub fn ending(&self, file: &str) -> Result<String> {
        let end = file.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        if self.accept.contains(&end) {
            return Ok(end);
        }
        Err(Error::new(Code::WrongFile, self.accept.join(", ")))
    }

    /// Every option with its value: the one that was given, if it is fine, or its own.
    pub fn options(&self, given: &Map<String, Value>) -> Result<Map<String, Value>> {
        let bad = |what: String| Err(Error::new(Code::BadInput, what));
        if let Some(k) = given.keys().find(|k| self.options.iter().all(|c| c.id != **k)) {
            return bad(format!("{} has no option {k}", self.id));
        }
        let mut all = Map::new();
        for c in &self.options {
            let v = given.get(&c.id).unwrap_or(&c.default);
            let (min, max) = (c.min.unwrap_or(f64::MIN), c.max.unwrap_or(f64::MAX));
            let fine = v.as_f64().map_or(v.is_boolean() && c.default.is_boolean(), |n| c.default.is_number() && n >= min && n <= max);
            if !fine {
                return bad(format!("{} = {v}: {min} – {max}", c.id));
            }
            all.insert(c.id.clone(), v.clone());
        }
        Ok(all)
    }
}

/// Saves `body` in `folder` with a name nothing else has there. `name` is only a wish.
pub fn save(folder: &Path, name: &str, body: &[u8]) -> Result<PathBuf> {
    let clean: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    let (stem, end) = clean.rsplit_once('.').unwrap_or((&clean, "bin"));
    let stem = Some(stem.trim_matches([' ', '.'])).filter(|s| !s.is_empty()).unwrap_or("fragua");
    std::fs::create_dir_all(folder)?;
    for n in 1.. {
        let path = folder.join(if n == 1 { format!("{stem}.{end}") } else { format!("{stem} ({n}).{end}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(body)?;
                return Ok(path);
            }
            // The same thing, already saved: the app asks again when it is reopened.
            Err(_) if std::fs::read(&path).is_ok_and(|b| b == body) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!("there is always a free number")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_plugin_is_pinned_and_explained() {
        for p in list() {
            assert!(!p.accept.is_empty() && p.minutes > 0 && p.minutes <= 60, "{}", p.id);
            p.options(&Map::new()).unwrap();
            for f in &p.files {
                assert!(f.sha256.len() == 64 && f.bytes > 0 && f.url.starts_with("https://"), "{}", f.path);
                let version = f.url.split('/').any(|s| s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(version && !f.path.contains(".."), "{} has no fixed version", f.url);
            }
            for k in &p.packages {
                assert!(k["name"].as_str().unwrap().contains("==") && !k["sha256"].as_array().unwrap().is_empty());
            }
            for (a, b) in [(&p.es.steps, &p.en.steps), (&p.es.errors, &p.en.errors), (&p.es.notes, &p.en.notes)] {
                assert!(a.keys().eq(b.keys()), "{} is not in both languages", p.id);
            }
        }
    }

    #[test]
    fn takes_only_what_the_plugin_asks_for() {
        let (p, _) = find("foto-a-stl").unwrap();
        assert_eq!(p.ending("Mi foto.JPG").unwrap(), "jpg");
        assert_eq!(p.ending("foto.heic").unwrap_err().code, Code::WrongFile);
        let with = |v: Value| p.options(v.as_object().unwrap());
        let got = with(json!({ "height_mm": 120 })).unwrap();
        assert_eq!((&got["height_mm"], &got["flat"], &got["attempt"]), (&json!(120), &json!(true), &json!(1)));
        for bad in [json!({ "height_mm": 9 }), json!({ "height_mm": "80" }), json!({ "flat": 1 }), json!({ "height_mm": true }), json!({ "x": 1 })] {
            assert_eq!(with(bad.clone()).unwrap_err().code, Code::BadInput, "{bad}");
        }
        assert!(find("otro").is_err());
    }

    #[test]
    fn never_writes_over_another_file() {
        let d = tempfile::tempdir().unwrap();
        let name = |n: &str, body: &str| save(d.path(), n, body.as_bytes()).unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!([name("casa.stl", "a"), name("casa.stl", "b"), name("casa.stl", "c")], ["casa.stl", "casa (2).stl", "casa (3).stl"]);
        assert_eq!(name("casa.stl", "b"), "casa (2).stl", "the same thing does not need another copy");
        assert_eq!([name("../a:b.stl", "x"), name(".stl", "x"), name("ñandú.v2.stl", "x")], ["_a_b.stl", "fragua.stl", "ñandú.v2.stl"]);
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 6);
    }
}
