//! The models Fragua can load: its own list and the ones the user adds from Hugging Face.
//! Each has a fixed version and checksum: what was chosen is what runs, also months later.

use crate::error::{Code, Error, Result};
use crate::store;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    /// Short name in the list of Fragua; `owner/repo/file` for the ones of the user.
    pub id: String,
    pub name: String,
    pub repo: String,
    pub file: String,
    pub revision: String,
    pub sha256: String,
    /// The files that follow, when it comes in several.
    #[serde(default)]
    pub more: Vec<Part>,
    /// What lets it see photos. Without it, it only reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eyes: Option<Part>,
    /// All of its files together.
    pub gigabytes: f32,
    pub context: u32,
    /// Smallest GPU memory it is offered for, in GB. 0 also runs without a GPU.
    pub memory: u32,
    /// External configurations are heuristic, never a claim of measured capacity.
    #[serde(default)]
    pub memory_estimated: bool,
    /// The selected card required a shorter window than the normal application cap.
    #[serde(default)]
    pub context_reduced: bool,
    /// What it is good for, in Spanish and English.
    pub es: String,
    pub en: String,
    pub license: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Part {
    pub file: String,
    pub sha256: String,
}

pub fn catalog() -> Vec<Model> {
    serde_json::from_str(include_str!("../../../remote/models.json")).expect("models.json is checked by a test")
}

/// Letters that can go in an address and in a file name of the machine. `engine.py` has the same rule.
pub fn safe(name: &str) -> bool {
    !name.is_empty() && !name.contains("..") && !name.starts_with('/') && name != "."
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

/// Memory of each graphics card, in GB. The A100 can come with 40 or 80: count on 40.
pub fn gpu_memory(accelerator: &str) -> u32 {
    match accelerator {
        "T4" => 15,
        "L4" => 22,
        "A100" => 40,
        "G4" => 95,
        "H100" => 80,
        _ => 0,
    }
}

/// The default window when no context length was advertised.
pub fn memory_for(gigabytes: f32) -> Option<u32> {
    memory_for_context(gigabytes, 8192)
}

/// Conservative planning estimate, not a measurement. Downloads use decimal GB,
/// whereas card capacities are in GiB. Reserve 10% plus 1 GiB for the runtime.
/// Until GGUF architecture metadata is available, budget KV as if there were
/// 32 layers, 8 KV heads and 128 channels, storing both K and V at 2 bytes each.
fn memory_for_context(gigabytes: f32, context: u32) -> Option<u32> {
    if !gigabytes.is_finite() || gigabytes <= 0.0 || context == 0 {
        return None;
    }
    if gigabytes < 2.0 {
        return Some(0);
    }
    const GIB: f64 = (1_u64 << 30) as f64;
    const KV_BYTES: f64 = (32 * 8 * 128 * 2 * 2) as f64;
    let required = 1.0 + (f64::from(gigabytes) * 1.1e9 + f64::from(context) * KV_BYTES) / GIB;
    [15, 22, 40, 80, 95].into_iter().find(|m| required < f64::from(*m))
}

/// First try the full window. If no configuration fits this card, display the
/// smallest card that could run it, rather than hiding the file or claiming a fit.
pub(crate) fn external_profile(gigabytes: f32, requested: u32, available: u32) -> Option<(u32, u32)> {
    let mut fallback = None;
    for context in [requested, 8192, 4096, 2048] {
        if context > requested {
            continue;
        }
        if let Some(memory) = memory_for_context(gigabytes, context) {
            if memory <= available {
                return Some((memory, context));
            }
            if fallback.is_none_or(|(m, _)| memory < m) {
                fallback = Some((memory, context));
            }
        }
    }
    fallback
}

/// Among versions of the same model, the usual balance of quality and size; if it does not fit, the biggest that does.
pub fn best(models: &[Model], memory: u32) -> Option<&Model> {
    let full = models.iter().any(|m| m.memory <= memory && !m.context_reduced);
    let fit = || models.iter().filter(|m| m.memory <= memory && (!full || !m.context_reduced));
    ["Q4_K_M", "Q4_K_XL", "Q5_K_M", "Q4_K_S", "Q4_0"]
        .iter()
        .find_map(|q| fit().find(|m| m.file.contains(q)))
        .or_else(|| fit().max_by(|a, b| a.gigabytes.total_cmp(&b.gigabytes)))
}

/// The list of Fragua plus the models of the user, which stay in this computer.
pub struct Models {
    path: PathBuf,
    writing: Mutex<()>,
}

impl Models {
    pub fn new(home: &Path) -> Self {
        Self { path: home.join("models.json"), writing: Mutex::default() }
    }

    fn mine(&self) -> Result<Vec<Model>> {
        let mut mine: Vec<Model> = store::read(&self.path)?.unwrap_or_default();
        for model in &mut mine {
            if !model.memory_estimated {
                // Older saved files predate context-aware estimates.
                if let Some((memory, context)) = external_profile(model.gigabytes, model.context, model.memory) {
                    model.context_reduced = context < model.context;
                    model.context = context;
                    model.memory = memory;
                }
                model.memory_estimated = true;
            }
        }
        Ok(mine)
    }

    pub fn list(&self) -> Result<Vec<Model>> {
        Ok(catalog().into_iter().chain(self.mine()?).collect())
    }

    pub fn find(&self, id: &str) -> Result<Option<Model>> {
        Ok(self.list()?.into_iter().find(|m| m.id == id))
    }

    pub fn add(&self, model: Model) -> Result<()> {
        let hex = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_hexdigit());
        let files = model.more.iter().chain(&model.eyes).map(|p| (&p.file, &p.sha256)).chain([(&model.file, &model.sha256)]);
        let fine = files.into_iter().all(|(f, sha)| safe(f) && hex(sha, 64)) && safe(&model.repo) && hex(&model.revision, 40);
        if !fine || model.id != format!("{}/{}", model.repo, model.file) {
            return Err(Error::new(Code::BadInput, "that model is not well described"));
        }
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut mine = self.mine()?;
        mine.retain(|m| m.id != model.id);
        mine.push(model);
        store::write(&self.path, &mine)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let mut mine = self.mine()?;
        mine.retain(|m| m.id != id);
        store::write(&self.path, &mine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_is_pinned_and_fits_where_it_is_offered() {
        for m in catalog() {
            assert_eq!((m.revision.len(), m.sha256.len()), (40, 64), "{}", m.id);
            assert_eq!(memory_for_context(m.gigabytes, m.context), Some(m.memory), "{}", m.id);
            assert!(!m.memory_estimated && !m.context_reduced);
            assert!(safe(&m.repo) && safe(&m.file) && !m.id.contains('/'), "{}", m.id);
            assert!(m.eyes.iter().all(|e| safe(&e.file) && e.sha256.len() == 64), "{}", m.id);
        }
    }

    #[test]
    fn the_same_weights_can_fit_with_a_shorter_window() {
        assert_eq!(external_profile(12.0, 16384, 15), Some((15, 8192)));
        assert_eq!(external_profile(12.0, 16384, 22), Some((22, 16384)));
        assert_eq!(external_profile(12.0, 1024, 15), Some((15, 1024)));
        assert_eq!(external_profile(14.5, 16384, 15), Some((22, 16384)));
        assert_eq!(external_profile(500.0, 16384, 15), None);
        assert_eq!(external_profile(0.0, 16384, 15), None);
        assert_eq!(external_profile(8.0, 0, 15), None);
    }

    #[test]
    fn keeps_the_models_of_the_user() {
        let home = tempfile::tempdir().unwrap();
        let all = Models::new(home.path());
        let mut m = catalog().remove(0);
        assert_eq!(all.add(m.clone()).unwrap_err().code, Code::BadInput, "that id belongs to the list of Fragua");
        m.id = format!("{}/{}", m.repo, m.file);
        all.add(m.clone()).unwrap();
        all.add(m.clone()).unwrap();
        assert_eq!(all.list().unwrap().len(), catalog().len() + 1);
        assert_eq!(all.find(&m.id).unwrap().unwrap().revision, m.revision);
        all.remove(&m.id).unwrap();
        assert!(all.find(&m.id).unwrap().is_none());
        m.eyes = Some(Part { file: "../x".into(), sha256: m.sha256.clone() });
        assert!(all.add(m.clone()).is_err());
        m.eyes = None;
        m.file = "../../x".into();
        m.id = format!("{}/{}", m.repo, m.file);
        assert!(all.add(m).is_err());
    }
}
