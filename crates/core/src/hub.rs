//! Models from Hugging Face: searches, and turns a repository into models Fragua can load.
//! These requests carry nothing of the user, only the words they typed.

use crate::error::{Code, Error, Result};
use crate::models::{best, external_profile, safe, Model, Part};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

/// Tokens of conversation that a model keeps in mind. More would take memory from the card.
const CONTEXT: u32 = 16384;

pub struct Hub {
    http: reqwest::Client,
    base: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    pub id: String,
    pub downloads: u64,
    pub likes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Files {
    pub repo: String,
    pub license: String,
    /// False if the file says nothing about how to talk to it: it may not be a chat model.
    pub chat: bool,
    /// From the smallest to the biggest.
    pub models: Vec<Model>,
    /// The one to choose for the memory that was asked about.
    pub best: Option<String>,
}

/// Words give repositories; the name or link of a repository gives its files.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub repos: Vec<Repo>,
    pub files: Option<Files>,
}

#[derive(Deserialize)]
struct Hit {
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
}

#[derive(Deserialize)]
struct Card {
    license: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Gguf {
    context_length: Option<u32>,
    chat_template: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Lfs {
    sha256: String,
}

#[derive(Deserialize)]
struct Sibling {
    rfilename: String,
    size: Option<u64>,
    lfs: Option<Lfs>,
}

#[derive(Deserialize)]
struct Info {
    id: String,
    sha: String,
    /// `false`, or the kind of permission it asks for.
    #[serde(default)]
    gated: serde_json::Value,
    #[serde(rename = "cardData")]
    card: Option<Card>,
    gguf: Option<Gguf>,
    #[serde(default)]
    siblings: Vec<Sibling>,
}

impl Hub {
    pub fn new() -> Result<Self> {
        Self::at("https://huggingface.co")
    }

    pub fn at(base: &str) -> Result<Self> {
        // Its own client: this one follows redirects (renamed repositories) and never sees a token.
        let http = reqwest::Client::builder()
            .user_agent(concat!("fragua/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(25))
            .redirect(reqwest::redirect::Policy::limited(3))
            .build()?;
        Ok(Self { http, base: base.into() })
    }

    pub async fn find(&self, text: &str, memory: u32) -> Result<Found> {
        match parse(text) {
            Some((repo, only)) => {
                Ok(Found { repos: vec![], files: Some(self.files(&repo, only.as_deref(), memory).await?) })
            }
            None => Ok(Found { repos: self.search(text.trim()).await?, files: None }),
        }
    }

    async fn search(&self, words: &str) -> Result<Vec<Repo>> {
        if words.is_empty() {
            return Ok(vec![]);
        }
        let ask = [("search", words), ("filter", "gguf"), ("sort", "downloads"), ("limit", "15")];
        let r = self.http.get(format!("{}/api/models", self.base)).query(&ask).send().await?;
        let hits: Vec<Hit> = fine(r)?.json().await?;
        Ok(hits.into_iter().map(|h| Repo { id: h.id, downloads: h.downloads, likes: h.likes }).collect())
    }

    async fn files(&self, repo: &str, only: Option<&str>, memory: u32) -> Result<Files> {
        let r = self.http.get(format!("{}/api/models/{repo}?blobs=true", self.base)).send().await?;
        let info: Info = fine(r)?.json().await?;
        if !matches!(info.gated, serde_json::Value::Null | serde_json::Value::Bool(false)) {
            return Err(Error::new(Code::ModelGated, repo));
        }
        let mut models = group(&info, memory);
        if let Some(only) = only {
            let low = only.to_lowercase();
            let exact = models.iter().any(|m| m.file == only);
            models.retain(|m| if exact { m.file == only } else { m.file.to_lowercase().contains(&low) });
        }
        if models.is_empty() {
            return Err(Error::new(Code::NoModel, only.unwrap_or(repo)));
        }
        Ok(Files {
            best: best(&models, memory).map(|m| m.id.clone()),
            license: license(&info),
            chat: info.gguf.as_ref().is_none_or(|g| g.chat_template.is_some()),
            repo: info.id,
            models,
        })
    }
}

fn fine(r: reqwest::Response) -> Result<reqwest::Response> {
    match r.status().as_u16() {
        200 => Ok(r),
        // It answers 401 also for a repository that does not exist.
        401 | 404 | 400 => Err(Error::new(Code::ModelNotFound, "Hugging Face does not have it")),
        403 => Err(Error::new(Code::ModelGated, "it asks for permission")),
        429 => Err(Error::new(Code::RateLimited, "Hugging Face")),
        n => Err(Error::new(Code::Network, format!("Hugging Face answered {n}"))),
    }
}

/// `owner/repo`, `owner/repo:Q4_K_M`, `owner/repo/file.gguf`, or a link to any of them.
fn parse(text: &str) -> Option<(String, Option<String>)> {
    let t = text.trim();
    let bare = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).unwrap_or(t);
    let link = bare.strip_prefix("huggingface.co/").or_else(|| bare.strip_prefix("hf.co/"));
    let path = link.unwrap_or(t).split(['?', '#']).next()?.trim_end_matches('/');
    let (path, tag) = path.split_once(':').map_or((path, None), |(p, t)| (p, Some(t.to_string())));
    let parts: Vec<&str> = path.split('/').collect();
    let [owner, repo, rest @ ..] = parts.as_slice() else { return None };
    if !safe(owner) || !safe(repo) {
        return None;
    }
    let file = match rest {
        ["blob" | "resolve", _, file @ ..] => file.join("/"),
        ["tree", ..] => String::new(),
        file => file.join("/"),
    };
    Some((format!("{owner}/{repo}"), tag.or(Some(file)).filter(|f| !f.is_empty())))
}

/// `x-00002-of-00003.gguf` is the second piece of three of `x`.
fn piece(file: &str) -> Option<(&str, usize, usize)> {
    let (rest, all) = file.strip_suffix(".gguf")?.rsplit_once("-of-")?;
    let (name, n) = rest.rsplit_once('-')?;
    (n.len() == 5 && all.len() == 5).then_some((name, n.parse().ok()?, all.parse().ok()?))
}

fn license(info: &Info) -> String {
    match info.card.as_ref().and_then(|c| c.license.as_ref()) {
        Some(serde_json::Value::String(s)) => s.clone(),
        _ => "?".into(),
    }
}

/// What lets the models of a repository see photos, and its size. It comes in several precisions: the T4 works in
/// F16, not in BF16. If they belong to different models there is no telling which one goes with each.
fn eyes(info: &Info) -> Option<(Part, u64)> {
    let mut all = vec![];
    for s in &info.siblings {
        let low = s.rfilename.to_lowercase();
        let Some(lfs) = s.lfs.as_ref().filter(|l| l.sha256.len() == 64 && l.sha256.bytes().all(|b| b.is_ascii_hexdigit())) else { continue };
        if !low.contains("mmproj") || !low.ends_with(".gguf") || !safe(&s.rfilename) {
            continue;
        }
        let kind = ["bf16", "f16", "f32", "q8_0"].into_iter().find(|k| low.contains(k)).unwrap_or("");
        let rank = ["f16", "q8_0", "bf16", "f32", ""].iter().position(|k| *k == kind);
        let part = Part { file: s.rfilename.clone(), sha256: lfs.sha256.clone() };
        all.push((if kind.is_empty() { low.clone() } else { low.replace(kind, "") }, rank, part, s.size.filter(|n| *n > 0)?));
    }
    let same = all.windows(2).all(|w| w[0].0 == w[1].0);
    all.into_iter().filter(|_| same).min_by_key(|e| e.1).map(|e| (e.2, e.3))
}

/// One model per version in the repository, joining those that come in several files.
fn group(info: &Info, available: u32) -> Vec<Model> {
    let mut all: BTreeMap<&str, Vec<(usize, usize, &Sibling, &Lfs)>> = BTreeMap::new();
    for s in &info.siblings {
        let low = s.rfilename.to_lowercase();
        // These go with a model, but are not one.
        let extra = ["mmproj", "imatrix"].iter().any(|x| low.contains(x));
        let Some(lfs) = s.lfs.as_ref().filter(|l| l.sha256.len() == 64 && l.sha256.bytes().all(|b| b.is_ascii_hexdigit())) else { continue };
        if !low.ends_with(".gguf") || extra || !safe(&s.rfilename) {
            continue;
        }
        let (name, n, of) = piece(&s.rfilename).unwrap_or((&s.rfilename, 1, 1));
        all.entry(name).or_default().push((n, of, s, lfs));
    }
    let license = license(info);
    let eyes = eyes(info);
    let requested = info.gguf.as_ref().and_then(|g| g.context_length).filter(|n| *n > 0).unwrap_or(8192).min(CONTEXT);
    let mut models: Vec<Model> = all
        .into_values()
        .filter_map(|mut parts| {
            parts.sort_by_key(|p| p.0);
            let whole = parts.iter().enumerate().all(|(i, p)| p.0 == i + 1 && p.1 == parts.len());
            if !whole {
                return None;
            }
            // A missing shard size would silently underestimate both disk and GPU memory.
            let bytes = parts.iter().try_fold(0_u64, |sum, p| sum.checked_add(p.2.size.filter(|n| *n > 0)?))?;
            let gb = |bytes: u64| (bytes as f64 / 1e7).ceil() as f32 / 100.0;
            let (memory, context) = external_profile(gb(bytes), requested, available)?;
            // Seeing photos is worth its memory only if the model keeps the same card and the same window.
            let eyes = eyes.clone().filter(|e| external_profile(gb(bytes + e.1), requested, available) == Some((memory, context)));
            let gigabytes = gb(bytes + eyes.as_ref().map_or(0, |e| e.1));
            let first = parts[0].2;
            let about = format!("{} · {license}", info.id);
            let stem = first.rfilename.rsplit('/').next()?;
            let name = piece(stem).map_or(stem.trim_end_matches(".gguf"), |p| p.0);
            Some(Model {
                id: format!("{}/{}", info.id, first.rfilename),
                name: name.into(),
                repo: info.id.clone(),
                file: first.rfilename.clone(),
                revision: info.sha.clone(),
                sha256: parts[0].3.sha256.clone(),
                more: parts[1..].iter().map(|p| Part { file: p.2.rfilename.clone(), sha256: p.3.sha256.clone() }).collect(),
                eyes: eyes.map(|e| e.0),
                gigabytes,
                context,
                memory,
                memory_estimated: true,
                context_reduced: context < requested,
                es: about.clone(),
                en: about,
                license: license.clone(),
            })
        })
        .collect();
    models.sort_by(|a, b| a.gigabytes.total_cmp(&b.gigabytes));
    models
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(files: &[(&str, f64)]) -> Info {
        let files: Vec<_> = files
            .iter()
            .map(|(n, gb)| json!({ "rfilename": n, "size": (gb * 1e9) as u64, "lfs": { "sha256": "a".repeat(64) } }))
            .collect();
        let v = json!({ "id": "a/b", "sha": "c".repeat(40), "gated": false, "cardData": { "license": "mit" },
            "gguf": { "context_length": 262144, "chat_template": "x" }, "siblings": files });
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn understands_names_and_links() {
        let yes = |t: &str, file: Option<&str>| assert_eq!(parse(t), Some(("a/b-GGUF".into(), file.map(Into::into))), "{t}");
        yes("a/b-GGUF", None);
        yes(" https://huggingface.co/a/b-GGUF/ ", None);
        yes("https://huggingface.co/a/b-GGUF/tree/main", None);
        yes("https://huggingface.co/a/b-GGUF/blob/main/Q4/x.gguf?download=true", Some("Q4/x.gguf"));
        yes("hf.co/a/b-GGUF:Q4_K_M", Some("Q4_K_M"));
        yes("a/b-GGUF/x.gguf", Some("x.gguf"));
        for words in ["qwen 8b", "", "a/../b", "https://example.com/a/b"] {
            assert_eq!(parse(words), None, "{words}");
        }
    }

    #[test]
    fn prefers_a_smaller_file_with_a_full_window_and_rejects_unknown_shard_sizes() {
        let mut repo = info(&[
            ("x-Q4_K_M.gguf", 12.0),
            ("x-Q4_0.gguf", 10.0),
            ("z-00001-of-00002.gguf", 3.0),
            ("z-00002-of-00002.gguf", 3.0),
        ]);
        repo.siblings[3].size = None;
        let t4 = group(&repo, 15);
        assert_eq!(t4.len(), 2);
        assert!(t4.iter().all(|m| m.memory_estimated));
        assert!(t4[1].context_reduced);
        assert_eq!(best(&t4, 15).unwrap().file, "x-Q4_0.gguf");
        let l4 = group(&repo, 22);
        assert_eq!(best(&l4, 22).unwrap().file, "x-Q4_K_M.gguf");
        assert!(!l4[1].context_reduced);
    }

    #[test]
    fn one_model_per_version_and_only_what_can_be_loaded() {
        let got = group(&info(&[
            ("x-Q8_0.gguf", 14.5),
            ("x-Q4_K_M.gguf", 7.0),
            ("mmproj-x.gguf", 1.0),
            ("README.md", 0.1),
            ("bad name;rm.gguf", 1.0),
            ("Q6/x-Q6_K-00002-of-00002.gguf", 4.0),
            ("Q6/x-Q6_K-00001-of-00002.gguf", 8.0),
            ("half-00001-of-00002.gguf", 3.0),
            ("huge.gguf", 500.0),
        ]), 15);
        let seen: Vec<_> = got.iter().map(|m| (m.name.as_str(), m.memory, m.more.len())).collect();
        assert_eq!(seen, [("x-Q4_K_M", 15, 0), ("x-Q6_K", 15, 1), ("x-Q8_0", 22, 0)]);
        assert_eq!((got[1].file.as_str(), got[1].context), ("Q6/x-Q6_K-00001-of-00002.gguf", 8192));
        assert_eq!(best(&got, 15).unwrap().name, "x-Q4_K_M");
        assert!(best(&got, 0).is_none());
        assert_eq!(got.iter().map(|m| m.eyes.is_some()).collect::<Vec<_>>(), [true, false, true], "only where it costs nothing else");
        assert_eq!(got[0].gigabytes, 8.0);
    }

    #[test]
    fn finds_what_lets_a_model_see() {
        let see = |files: &[&str]| {
            let all: Vec<_> = files.iter().map(|f| (*f, 0.9)).chain([("x-Q4_K_M.gguf", 6.0)]).collect();
            group(&info(&all), 15).remove(0).eyes.map(|e| e.file)
        };
        assert_eq!(see(&["mmproj-BF16.gguf", "mmproj-F16.gguf", "mmproj-F32.gguf"]).unwrap(), "mmproj-F16.gguf");
        assert_eq!(see(&["x.mmproj-Q8_0.gguf", "x.mmproj-f16.gguf"]).unwrap(), "x.mmproj-f16.gguf");
        assert_eq!(see(&["mmproj-small-F16.gguf", "mmproj-big-F16.gguf"]), None, "of which one?");
        assert_eq!(see(&["mmproj.txt"]), None);
        assert_eq!(see(&[]), None);
    }
}
