//! `VoiceIdentityRegistry`, deterministic `context_kv_cache` keying/invalidation with per-identity
//! hit/eviction counters, and legacy `(wav, txt)` persona upgrades.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::{
    art_err, compute_file_sha256, ct_eq_bytes, digest_to_hex, first_str, inv_err, lookup_err,
    normalize_sha256, opt_str, pin_voice_artifact, push_hex_u16, require_non_empty,
    resolve_artifact_path, PinVoiceRequest, VoiceIdentityEntry, VoiceIdentityError,
    VoiceSourceKind, KV_CACHE_KEY_PREFIX, LATENT_SUFFIXES, SCHEMA_VERSION, SPEAKER_EMBED_SUFFIX,
    WAV_SUFFIXES,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedVoiceSummary {
    pub voice_id: String,
    pub source_kind: VoiceSourceKind,
    pub primary_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationFailure {
    pub voice_id: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryValidationReport {
    pub schema: String,
    pub valid: bool,
    pub checked: usize,
    pub verified: Vec<VerifiedVoiceSummary>,
    pub errors: Vec<ValidationFailure>,
}

#[derive(Debug, Default, Clone)]
pub struct VoiceIdentityRegistry {
    entries: BTreeMap<String, VoiceIdentityEntry>,
    aliases: BTreeMap<String, String>,
    default_voice: Option<String>,
    base_dir: Option<PathBuf>,
}

impl VoiceIdentityRegistry {
    pub fn new(base_dir: Option<PathBuf>, default_voice: Option<String>) -> Self {
        Self {
            entries: BTreeMap::new(),
            aliases: BTreeMap::new(),
            default_voice,
            base_dir,
        }
    }

    pub fn base_dir(&self) -> Option<&Path> {
        self.base_dir.as_deref()
    }

    pub fn contains(&self, voice_id: &str) -> bool {
        let resolved = self
            .aliases
            .get(voice_id)
            .map(String::as_str)
            .unwrap_or(voice_id);
        self.entries.contains_key(resolved)
    }

    pub fn register(
        &mut self,
        entry: VoiceIdentityEntry,
        verify: bool,
        base_dir: Option<&Path>,
    ) -> Result<VoiceIdentityEntry, VoiceIdentityError> {
        let root = base_dir.or(self.base_dir.as_deref());
        let checked = if verify {
            entry.verify(root, true)?
        } else {
            entry.normalized()?
        };
        self.entries
            .insert(checked.voice_id.clone(), checked.clone());
        Ok(checked)
    }

    pub fn add_alias(
        &mut self,
        alias: &str,
        target_voice_id: &str,
    ) -> Result<(), VoiceIdentityError> {
        let key = require_non_empty(alias, "alias")?;
        let target = require_non_empty(target_voice_id, "target_voice_id")?;
        if !self.entries.contains_key(&target) {
            return Err(lookup_err(format!(
                "alias '{key}' points to unknown voice '{target}'"
            )));
        }
        self.aliases.insert(key, target);
        Ok(())
    }

    pub fn default_voice(&self) -> Option<&str> {
        self.default_voice.as_deref()
    }

    pub fn voice_ids(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn resolve(
        &self,
        voice_id: Option<&str>,
        verify: bool,
        base_dir: Option<&Path>,
    ) -> Result<VoiceIdentityEntry, VoiceIdentityError> {
        let lookup = voice_id
            .or(self.default_voice.as_deref())
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| {
                lookup_err("voice_id is required when no default_voice is configured")
            })?;
        let resolved_id = self
            .aliases
            .get(lookup)
            .map(String::as_str)
            .unwrap_or(lookup);
        let entry = self
            .entries
            .get(resolved_id)
            .ok_or_else(|| lookup_err(format!("unknown voice_id: {lookup:?}")))?;
        if !verify {
            return Ok(entry.clone());
        }
        entry.verify(base_dir.or(self.base_dir.as_deref()), true)
    }

    pub fn validate_all(&self, base_dir: Option<&Path>) -> RegistryValidationReport {
        let root = base_dir.or(self.base_dir.as_deref());
        let (mut verified, mut errors) = (Vec::new(), Vec::new());
        for vid in self.entries.keys() {
            match self.resolve(Some(vid), true, root) {
                Ok(entry) => verified.push(VerifiedVoiceSummary {
                    voice_id: entry.voice_id.clone(),
                    source_kind: entry.source_kind,
                    primary_sha256: entry.primary_sha256().map(str::to_string),
                }),
                Err(err) => errors.push(ValidationFailure {
                    voice_id: vid.clone(),
                    error: err.to_string(),
                }),
            }
        }
        RegistryValidationReport {
            schema: SCHEMA_VERSION.to_string(),
            valid: errors.is_empty(),
            checked: self.entries.len(),
            verified,
            errors,
        }
    }

    pub fn to_json_value(&self) -> Value {
        let voices: Map<String, Value> = self
            .entries
            .iter()
            .map(|(vid, entry)| (vid.clone(), entry.to_json_value()))
            .collect();
        let mut payload = Map::new();
        payload.insert("schema".to_string(), json!(SCHEMA_VERSION));
        payload.insert("voices".to_string(), Value::Object(voices));
        if !self.aliases.is_empty() {
            payload.insert("aliases".to_string(), json!(self.aliases));
        }
        if let Some(default_voice) = &self.default_voice {
            payload.insert("default_voice".to_string(), json!(default_voice));
        }
        Value::Object(payload)
    }

    pub fn from_json_value(
        data: &Value,
        base_dir: Option<PathBuf>,
    ) -> Result<Self, VoiceIdentityError> {
        let map = data
            .as_object()
            .ok_or_else(|| inv_err("registry payload must be a JSON object"))?;
        let raw_voices = map
            .get("voices")
            .ok_or_else(|| inv_err("registry payload must define 'voices' as an object or list"))?;
        let mut entries = Vec::new();
        match raw_voices {
            Value::Object(obj) => {
                for (vid, row) in obj {
                    let mut row_map = row
                        .as_object()
                        .ok_or_else(|| inv_err(format!("voice row '{vid}' must be a JSON object")))?
                        .clone();
                    row_map
                        .entry("voice_id".to_string())
                        .or_insert_with(|| json!(vid));
                    entries.push(VoiceIdentityEntry::from_json_value(&Value::Object(
                        row_map,
                    ))?);
                }
            }
            Value::Array(arr) => {
                for row in arr {
                    entries.push(VoiceIdentityEntry::from_json_value(row)?);
                }
            }
            _ => {
                return Err(inv_err(
                    "registry payload must define 'voices' as an object or list",
                ))
            }
        }

        let mut registry = Self::new(base_dir, opt_str(map, "default_voice")?);
        for entry in entries {
            registry.register(entry, false, None)?;
        }
        if let Some(raw_aliases) = map.get("aliases").and_then(Value::as_object) {
            for (alias, target) in raw_aliases {
                let target_str = target
                    .as_str()
                    .ok_or_else(|| inv_err(format!("alias '{alias}' target must be a string")))?;
                registry.add_alias(alias, target_str)?;
            }
        }
        Ok(registry)
    }

    pub fn from_json_file(path: &Path) -> Result<Self, VoiceIdentityError> {
        let raw = crate::safe_io::read_regular_string_bounded(path, 16 * 1024 * 1024, true)
            .map_err(|err| art_err(format!("failed to read registry {}: {err}", path.display())))?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|err| {
            inv_err(format!(
                "invalid registry JSON in {}: {err}",
                path.display()
            ))
        })?;
        Self::from_json_value(&parsed, path.parent().map(Path::to_path_buf))
    }

    pub fn from_directory(directory: &Path) -> Result<Self, VoiceIdentityError> {
        if !directory.is_dir() {
            return Err(art_err(format!(
                "voice directory not found: {}",
                directory.display()
            )));
        }
        let mut files: Vec<PathBuf> = fs::read_dir(directory)
            .map_err(|err| art_err(format!("failed to list {}: {err}", directory.display())))?
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_file())
            .collect();
        files.sort();

        let mut by_id: BTreeMap<String, (u8, VoiceIdentityEntry)> = BTreeMap::new();
        for path in files {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            let (kind, vid, txt_name) = if lower.ends_with(SPEAKER_EMBED_SUFFIX) {
                (
                    VoiceSourceKind::Embed,
                    &name[..name.len() - SPEAKER_EMBED_SUFFIX.len()],
                    None,
                )
            } else if LATENT_SUFFIXES.iter().any(|sfx| lower.ends_with(sfx)) {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                (
                    VoiceSourceKind::Latent,
                    stem.strip_suffix(".latent").unwrap_or(stem),
                    None,
                )
            } else if WAV_SUFFIXES.iter().any(|sfx| lower.ends_with(sfx)) {
                let vid = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let candidate = format!("{vid}.txt");
                let found = directory.join(&candidate).is_file().then_some(candidate);
                (VoiceSourceKind::Wav, vid, found)
            } else {
                continue;
            };

            let entry = pin_voice_artifact(PinVoiceRequest {
                voice_id: vid,
                source_kind: Some(kind),
                artifact_path: Some(name),
                ref_txt_path: txt_name.as_deref(),
                base_dir: Some(directory),
                ..PinVoiceRequest::default()
            })?;
            let rank = kind.scan_priority();
            if by_id
                .get(&entry.voice_id)
                .is_none_or(|(prev, _)| rank > *prev)
            {
                by_id.insert(entry.voice_id.clone(), (rank, entry));
            }
        }

        let resolved_dir = fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
        let mut registry = Self::new(Some(resolved_dir), None);
        for (_, (_, entry)) in by_id {
            registry.register(entry, false, None)?;
        }
        Ok(registry)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KVCacheKey {
    pub voice_id: String,
    pub artifact_sha256: String,
    pub model_id: String,
    pub runtime_dtype: String,
    pub cache_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_revision: String,
}

fn canonical_ascii_json_array(parts: &[&str]) -> String {
    let mut out = String::from("[");
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('"');
        for ch in part.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{08}' => out.push_str("\\b"),
                '\u{0c}' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    out.push_str("\\u");
                    push_hex_u16(&mut out, c as u16);
                }
                c if c.is_ascii() => out.push(c),
                c => {
                    let mut buf = [0u16; 2];
                    for unit in c.encode_utf16(&mut buf) {
                        out.push_str("\\u");
                        push_hex_u16(&mut out, *unit);
                    }
                }
            }
        }
        out.push('"');
    }
    out.push(']');
    out
}

impl KVCacheKey {
    pub fn build(
        voice_id: &str,
        artifact_sha256: &str,
        model_id: &str,
        runtime_dtype: &str,
        model_revision: Option<&str>,
    ) -> Result<Self, VoiceIdentityError> {
        let vid = require_non_empty(voice_id, "voice_id")?;
        let sha = normalize_sha256(artifact_sha256, "artifact_sha256")?;
        let mid = require_non_empty(model_id, "model_id")?;
        let dtype = require_non_empty(runtime_dtype, "runtime_dtype")?.to_ascii_lowercase();
        let rev = model_revision.map(str::trim).unwrap_or("").to_string();

        let mut parts: Vec<&str> = vec![&vid, &sha, &mid, &dtype];
        if !rev.is_empty() {
            parts.push(&rev);
        }
        let digest = digest_to_hex(&Sha256::digest(
            canonical_ascii_json_array(&parts).as_bytes(),
        ));
        Ok(Self {
            voice_id: vid,
            artifact_sha256: sha,
            model_id: mid,
            runtime_dtype: dtype,
            cache_key: format!("{KV_CACHE_KEY_PREFIX}:{digest}"),
            model_revision: rev,
        })
    }

    pub fn for_entry(
        entry: &VoiceIdentityEntry,
        model_id: &str,
        runtime_dtype: &str,
        model_revision: Option<&str>,
        base_dir: Option<&Path>,
        verify: bool,
    ) -> Result<Self, VoiceIdentityError> {
        let checked = if verify {
            entry.verify(base_dir, true)?
        } else {
            entry.clone()
        };
        let primary_sha = checked.primary_sha256().ok_or_else(|| {
            art_err(format!(
                "voice '{}' has no pinned artifact SHA-256 for context_kv_cache",
                checked.voice_id
            ))
        })?;
        Self::build(
            &checked.voice_id,
            primary_sha,
            model_id,
            runtime_dtype,
            model_revision,
        )
    }

    pub fn as_tuple(&self) -> (&str, &str, &str, &str) {
        (
            &self.voice_id,
            &self.artifact_sha256,
            &self.model_id,
            &self.runtime_dtype,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvalidationReason {
    CachedKeyMismatch,
    VoiceIdChanged,
    ModelIdChanged,
    RuntimeDtypeChanged,
    ModelRevisionChanged,
    ArtifactMissing,
    ArtifactBytesChanged,
    CacheKeyChanged,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheInvalidationResult {
    pub valid: bool,
    pub reasons: Vec<InvalidationReason>,
    pub cached_key: String,
    pub expected_key: Option<KVCacheKey>,
}

pub fn detect_kv_cache_invalidation(
    cached: &KVCacheKey,
    entry: &VoiceIdentityEntry,
    model_id: &str,
    runtime_dtype: &str,
    model_revision: Option<&str>,
    base_dir: Option<&Path>,
) -> Result<CacheInvalidationResult, VoiceIdentityError> {
    let recomputed = KVCacheKey::build(
        &cached.voice_id,
        &cached.artifact_sha256,
        &cached.model_id,
        &cached.runtime_dtype,
        (!cached.model_revision.is_empty()).then_some(cached.model_revision.as_str()),
    )?;
    if cached.cache_key != recomputed.cache_key {
        return Ok(CacheInvalidationResult {
            valid: false,
            reasons: vec![InvalidationReason::CachedKeyMismatch],
            cached_key: cached.cache_key.clone(),
            expected_key: None,
        });
    }

    let norm_model = require_non_empty(model_id, "model_id")?;
    let norm_dtype = require_non_empty(runtime_dtype, "runtime_dtype")?.to_ascii_lowercase();
    let norm_rev = model_revision.map(str::trim).unwrap_or("");

    let mut reasons = Vec::new();
    if cached.voice_id != entry.voice_id {
        reasons.push(InvalidationReason::VoiceIdChanged);
    }
    if cached.model_id != norm_model {
        reasons.push(InvalidationReason::ModelIdChanged);
    }
    if cached.runtime_dtype != norm_dtype {
        reasons.push(InvalidationReason::RuntimeDtypeChanged);
    }
    if cached.model_revision != norm_rev {
        reasons.push(InvalidationReason::ModelRevisionChanged);
    }

    let live_sha = match entry.primary_artifact_path() {
        None => {
            reasons.push(InvalidationReason::ArtifactMissing);
            None
        }
        Some(art_ref) => match resolve_artifact_path(art_ref, base_dir)
            .and_then(|resolved| compute_file_sha256(&resolved))
        {
            Ok(sha) => {
                if !ct_eq_bytes(sha.as_bytes(), cached.artifact_sha256.as_bytes()) {
                    reasons.push(InvalidationReason::ArtifactBytesChanged);
                }
                Some(sha)
            }
            Err(_) => {
                reasons.push(InvalidationReason::ArtifactMissing);
                None
            }
        },
    };

    let Some(live_sha) = live_sha else {
        return Ok(CacheInvalidationResult {
            valid: false,
            reasons,
            cached_key: cached.cache_key.clone(),
            expected_key: None,
        });
    };

    let expected = KVCacheKey::build(
        &entry.voice_id,
        &live_sha,
        &norm_model,
        &norm_dtype,
        (!norm_rev.is_empty()).then_some(norm_rev),
    )?;
    if expected.cache_key != cached.cache_key && reasons.is_empty() {
        reasons.push(InvalidationReason::CacheKeyChanged);
    }
    Ok(CacheInvalidationResult {
        valid: reasons.is_empty(),
        reasons,
        cached_key: cached.cache_key.clone(),
        expected_key: Some(expected),
    })
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KvCacheStats {
    pub hits: u64,
    pub evictions: u64,
}

#[derive(Debug)]
pub enum KvCacheLookup<'a, V> {
    Hit {
        value: &'a V,
        check: CacheInvalidationResult,
    },
    Miss {
        invalidation: Option<CacheInvalidationResult>,
    },
}

#[derive(Debug, Default)]
pub struct ContextKVCacheIndex<V> {
    slots: BTreeMap<String, (KVCacheKey, V)>,
    stats: BTreeMap<String, KvCacheStats>,
}

impl<V> ContextKVCacheIndex<V> {
    pub fn new() -> Self {
        Self {
            slots: BTreeMap::new(),
            stats: BTreeMap::new(),
        }
    }

    pub fn put(&mut self, key: KVCacheKey, value: V) {
        self.slots.insert(key.voice_id.clone(), (key, value));
    }

    pub fn stats(&self, voice_id: &str) -> KvCacheStats {
        self.stats.get(voice_id).copied().unwrap_or_default()
    }

    pub fn all_stats(&self) -> &BTreeMap<String, KvCacheStats> {
        &self.stats
    }

    pub fn active_keys(&self) -> BTreeMap<String, String> {
        self.slots
            .iter()
            .map(|(vid, (key, _))| (vid.clone(), key.cache_key.clone()))
            .collect()
    }

    pub fn lookup<'a>(
        &'a mut self,
        entry: &VoiceIdentityEntry,
        model_id: &str,
        runtime_dtype: &str,
        model_revision: Option<&str>,
        base_dir: Option<&Path>,
    ) -> Result<KvCacheLookup<'a, V>, VoiceIdentityError> {
        let Some((cached_key, _)) = self.slots.get(&entry.voice_id) else {
            return Ok(KvCacheLookup::Miss { invalidation: None });
        };
        let check = detect_kv_cache_invalidation(
            cached_key,
            entry,
            model_id,
            runtime_dtype,
            model_revision,
            base_dir,
        )?;
        if !check.valid {
            self.slots.remove(&entry.voice_id);
            self.stats
                .entry(entry.voice_id.clone())
                .or_default()
                .evictions += 1;
            return Ok(KvCacheLookup::Miss {
                invalidation: Some(check),
            });
        }
        self.stats.entry(entry.voice_id.clone()).or_default().hits += 1;
        let value = &self
            .slots
            .get(&entry.voice_id)
            .ok_or_else(|| lookup_err("slot vanished during lookup"))?
            .1;
        Ok(KvCacheLookup::Hit { value, check })
    }

    pub fn lookup_by_key<'a>(
        &'a mut self,
        expected: &KVCacheKey,
    ) -> Result<KvCacheLookup<'a, V>, VoiceIdentityError> {
        let Some((cached_key, _)) = self.slots.get(&expected.voice_id) else {
            return Ok(KvCacheLookup::Miss { invalidation: None });
        };
        if cached_key.cache_key != expected.cache_key {
            let mut reasons = Vec::new();
            if cached_key.model_id != expected.model_id {
                reasons.push(InvalidationReason::ModelIdChanged);
            }
            if cached_key.runtime_dtype != expected.runtime_dtype {
                reasons.push(InvalidationReason::RuntimeDtypeChanged);
            }
            if cached_key.model_revision != expected.model_revision {
                reasons.push(InvalidationReason::ModelRevisionChanged);
            }
            if !ct_eq_bytes(
                cached_key.artifact_sha256.as_bytes(),
                expected.artifact_sha256.as_bytes(),
            ) {
                reasons.push(InvalidationReason::ArtifactBytesChanged);
            }
            if reasons.is_empty() {
                reasons.push(InvalidationReason::CacheKeyChanged);
            }
            let check = CacheInvalidationResult {
                valid: false,
                reasons,
                cached_key: cached_key.cache_key.clone(),
                expected_key: Some(expected.clone()),
            };
            self.slots.remove(&expected.voice_id);
            self.stats
                .entry(expected.voice_id.clone())
                .or_default()
                .evictions += 1;
            return Ok(KvCacheLookup::Miss {
                invalidation: Some(check),
            });
        }
        let check = CacheInvalidationResult {
            valid: true,
            reasons: Vec::new(),
            cached_key: cached_key.cache_key.clone(),
            expected_key: Some(expected.clone()),
        };
        self.stats
            .entry(expected.voice_id.clone())
            .or_default()
            .hits += 1;
        let value = &self
            .slots
            .get(&expected.voice_id)
            .ok_or_else(|| lookup_err("slot vanished during lookup"))?
            .1;
        Ok(KvCacheLookup::Hit { value, check })
    }

    pub fn invalidate(&mut self, voice_id: &str) -> bool {
        let removed = self.slots.remove(voice_id).is_some();
        if removed {
            self.stats
                .entry(voice_id.to_string())
                .or_default()
                .evictions += 1;
        }
        removed
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

pub fn upgrade_legacy_persona(
    legacy: &Value,
    base_dir: Option<&Path>,
) -> Result<VoiceIdentityEntry, VoiceIdentityError> {
    let map = legacy
        .as_object()
        .ok_or_else(|| inv_err("legacy persona entry must be a JSON object"))?;
    let voice_id = first_str(map, &["voice_id", "id", "name"])?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| inv_err("legacy persona missing voice_id/id/name"))?;

    let wav_raw = first_str(map, &["wav", "ref_wav", "wav_path", "audio_path"])?;
    let embed_raw = first_str(map, &["embed", "ref_embed", "embed_path"])?;
    let latent_raw = first_str(map, &["latent", "ref_latent", "latent_path"])?;
    let baked_raw = first_str(map, &["baked_weights", "baked_weights_path"])?;
    let txt_raw = first_str(map, &["txt", "ref_txt", "txt_path"])?;
    let mut ref_text = first_str(map, &["ref_text", "transcript", "text"])?;

    let mut txt_path: Option<String> = None;
    if let Some(raw_txt) = txt_raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let is_file = resolve_artifact_path(raw_txt, base_dir).is_ok_and(|p| p.is_file());
        if is_file || raw_txt.ends_with(".txt") {
            txt_path = Some(raw_txt.to_string());
        } else if ref_text.is_none() {
            ref_text = Some(raw_txt.to_string());
        }
    }

    let mut metadata = BTreeMap::new();
    metadata.insert("migrated_from".to_string(), json!("legacy_wav_txt"));
    if let Some(display_name) = opt_str(map, "display_name")? {
        metadata.insert("display_name".to_string(), json!(display_name));
    }
    if let Some(extra) = map.get("metadata").and_then(Value::as_object) {
        for (k, v) in extra {
            metadata.insert(k.clone(), v.clone());
        }
    }

    let (kind, artifact_path, baked_weights_path) = if let Some(p) = embed_raw {
        (VoiceSourceKind::Embed, Some(p), None)
    } else if let Some(p) = latent_raw {
        (VoiceSourceKind::Latent, Some(p), None)
    } else if let Some(p) = baked_raw {
        (VoiceSourceKind::None, None, Some(p))
    } else if let Some(p) = wav_raw {
        (VoiceSourceKind::Wav, Some(p), None)
    } else {
        return Err(inv_err(format!(
            "legacy persona '{voice_id}' missing wav reference"
        )));
    };

    pin_voice_artifact(PinVoiceRequest {
        voice_id: &voice_id,
        source_kind: Some(kind),
        artifact_path: artifact_path.as_deref(),
        baked_weights_path: baked_weights_path.as_deref(),
        ref_txt_path: txt_path.as_deref(),
        ref_text: ref_text.as_deref(),
        base_dir,
        metadata,
        ..PinVoiceRequest::default()
    })
}

pub fn upgrade_legacy_personas(
    payload: &Value,
    base_dir: Option<&Path>,
) -> Result<VoiceIdentityRegistry, VoiceIdentityError> {
    let mut rows: Vec<Value> = Vec::new();
    let mut default_voice: Option<String> = None;

    match payload {
        Value::Object(map) => {
            default_voice = opt_str(map, "default_voice")?;
            match map.get("personas").or_else(|| map.get("voices")) {
                Some(Value::Object(obj)) => {
                    for (vid, row) in obj {
                        let mut row_map = row
                            .as_object()
                            .ok_or_else(|| {
                                inv_err(format!("legacy persona '{vid}' must be an object"))
                            })?
                            .clone();
                        row_map
                            .entry("voice_id".to_string())
                            .or_insert_with(|| json!(vid));
                        rows.push(Value::Object(row_map));
                    }
                }
                Some(Value::Array(arr)) => rows.extend(arr.iter().cloned()),
                None if ["wav", "ref_wav", "wav_path"]
                    .iter()
                    .any(|k| map.contains_key(*k)) =>
                {
                    rows.push(payload.clone());
                }
                _ => {
                    return Err(inv_err(
                        "legacy persona payload must contain personas/voices or wav field",
                    ))
                }
            }
        }
        Value::Array(arr) => rows.extend(arr.iter().cloned()),
        _ => {
            return Err(inv_err(
                "legacy persona payload must be a JSON object or list",
            ))
        }
    }

    let mut registry = VoiceIdentityRegistry::new(base_dir.map(Path::to_path_buf), default_voice);
    for row in &rows {
        registry.register(upgrade_legacy_persona(row, base_dir)?, false, None)?;
    }
    Ok(registry)
}
