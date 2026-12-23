//! Frozen voice identity artifact descriptors, SHA-256 verification, speaker-inversion metadata,
//! registry, and deterministic `context_kv_cache` keying.

#[path = "voice_identity_kv.rs"]
mod kv;

pub use kv::{
    detect_kv_cache_invalidation, upgrade_legacy_persona, upgrade_legacy_personas,
    CacheInvalidationResult, ContextKVCacheIndex, InvalidationReason, KVCacheKey, KvCacheLookup,
    KvCacheStats, RegistryValidationReport, ValidationFailure, VerifiedVoiceSummary,
    VoiceIdentityRegistry,
};

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub const SCHEMA_VERSION: &str = "emobank-voice-identity-registry/1";
pub const KV_CACHE_KEY_PREFIX: &str = "kv1";
pub const EMPTY_ARTIFACT_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
pub const SPEAKER_EMBED_SUFFIX: &str = ".speaker.safetensors";
pub const LATENT_SUFFIXES: &[&str] = &[".latent.safetensors", ".latent", ".npy", ".pt"];
pub const WAV_SUFFIXES: &[&str] = &[".wav", ".flac"];
pub const BAKED_WEIGHT_SUFFIXES: &[&str] = &[".safetensors", ".gguf", ".mlx", ".npz", ".bin"];
pub const NO_REF_TOKENS: &[&str] = &["none", "no_ref", "no-ref", "null", "text-only"];
const HASH_READ_CHUNK_BYTES: usize = 64 * 1024;
const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceIdentityError {
    SamplerSeedOnly { voice_id: String, sampler_seed: i64 },
    ArtifactVerification(String),
    Lookup(String),
    Invalid(String),
}

impl fmt::Display for VoiceIdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SamplerSeedOnly {
                voice_id,
                sampler_seed,
            } => write!(
                f,
                "voice '{voice_id}' cannot rely on sampler_seed={sampler_seed} without a frozen identity artifact (embedding, latent, ref_wav, or baked weights)"
            ),
            Self::ArtifactVerification(msg) => write!(f, "artifact verification failed: {msg}"),
            Self::Lookup(msg) => write!(f, "voice registry lookup failed: {msg}"),
            Self::Invalid(msg) => write!(f, "invalid voice identity: {msg}"),
        }
    }
}

impl std::error::Error for VoiceIdentityError {}

pub(super) fn art_err(msg: impl Into<String>) -> VoiceIdentityError {
    VoiceIdentityError::ArtifactVerification(msg.into())
}

pub(super) fn inv_err(msg: impl Into<String>) -> VoiceIdentityError {
    VoiceIdentityError::Invalid(msg.into())
}

pub(super) fn lookup_err(msg: impl Into<String>) -> VoiceIdentityError {
    VoiceIdentityError::Lookup(msg.into())
}

pub(super) fn ct_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceSourceKind {
    Wav,
    Latent,
    Embed,
    None,
}

impl VoiceSourceKind {
    pub fn parse(raw: &str) -> Result<Self, VoiceIdentityError> {
        let token = raw.trim().to_ascii_lowercase();
        if NO_REF_TOKENS.contains(&token.as_str()) {
            return Ok(Self::None);
        }
        match token.as_str() {
            "wav" | "ref_wav" => Ok(Self::Wav),
            "latent" | "ref_latent" => Ok(Self::Latent),
            "embed" | "ref_embed" => Ok(Self::Embed),
            _ => Err(inv_err(format!("unsupported source_kind: {raw:?}"))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Latent => "latent",
            Self::Embed => "embed",
            Self::None => "none",
        }
    }

    pub const fn scan_priority(self) -> u8 {
        match self {
            Self::Embed => 3,
            Self::Latent => 2,
            Self::Wav => 1,
            Self::None => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeakerInversionMetadata {
    pub num_tokens: u32,
    pub speaker_dim: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dtype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_samples_count: Option<u32>,
}

impl SpeakerInversionMetadata {
    pub fn validate(&self, voice_id: &str) -> Result<(), VoiceIdentityError> {
        if self.num_tokens == 0 || self.speaker_dim == 0 {
            return Err(inv_err(format!(
                "voice '{voice_id}' speaker_inversion num_tokens and speaker_dim must be > 0"
            )));
        }
        if self.dtype.as_deref().is_some_and(|d| d.trim().is_empty()) {
            return Err(inv_err(format!(
                "voice '{voice_id}' speaker_inversion.dtype must be non-empty"
            )));
        }
        if self
            .base_model_id
            .as_deref()
            .is_some_and(|m| m.trim().is_empty())
        {
            return Err(inv_err(format!(
                "voice '{voice_id}' speaker_inversion.base_model_id must be non-empty"
            )));
        }
        Ok(())
    }
}

pub fn is_speaker_inversion_path(path: &str) -> bool {
    path.trim().ends_with(SPEAKER_EMBED_SUFFIX)
}

pub fn normalize_sha256(digest: &str, field_name: &str) -> Result<String, VoiceIdentityError> {
    let cleaned = digest.trim().to_ascii_lowercase();
    if cleaned.len() != 64 || !cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(art_err(format!(
            "{field_name} must be 64 hex characters, got {digest:?}"
        )));
    }
    Ok(cleaned)
}

pub(super) fn push_hex_byte(out: &mut String, byte: u8) {
    out.push(HEX_LOWER[(byte >> 4) as usize] as char);
    out.push(HEX_LOWER[(byte & 0x0f) as usize] as char);
}

pub(super) fn push_hex_u16(out: &mut String, unit: u16) {
    push_hex_byte(out, (unit >> 8) as u8);
    push_hex_byte(out, (unit & 0xff) as u8);
}

pub(super) fn digest_to_hex(digest: &[u8]) -> String {
    let mut out = String::with_capacity(digest.len() * 2);
    for &byte in digest {
        push_hex_byte(&mut out, byte);
    }
    out
}

pub fn compute_file_sha256(path: &Path) -> Result<String, VoiceIdentityError> {
    let meta = fs::metadata(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            art_err(format!("artifact file not found: {}", path.display()))
        } else {
            art_err(format!("failed to stat artifact {}: {err}", path.display()))
        }
    })?;
    if !meta.is_file() {
        return Err(art_err(format!(
            "artifact file not found: {}",
            path.display()
        )));
    }
    let mut file = File::open(path)
        .map_err(|err| art_err(format!("failed to read artifact {}: {err}", path.display())))?;
    // Rewind inherited /dev/fd descriptors so repeated verification hashes the whole artifact.
    if path.starts_with("/dev/fd") {
        file.seek(SeekFrom::Start(0))
            .map_err(|err| art_err(format!("failed to seek artifact {}: {err}", path.display())))?;
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; HASH_READ_CHUNK_BYTES];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(|err| art_err(format!("failed to read artifact {}: {err}", path.display())))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(digest_to_hex(&hasher.finalize()))
}

pub(super) fn require_non_empty(
    value: &str,
    field_name: &str,
) -> Result<String, VoiceIdentityError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(inv_err(format!("{field_name} must be a non-empty string")));
    }
    Ok(trimmed.to_string())
}

pub(super) fn resolve_artifact_path(
    raw: &str,
    base_dir: Option<&Path>,
) -> Result<PathBuf, VoiceIdentityError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(art_err(format!("invalid artifact path: {raw:?}")));
    }
    let path = Path::new(trimmed);
    if let Some(base) = base_dir {
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(art_err(format!(
                "artifact path escapes base directory: {raw:?}"
            )));
        }
        let joined = base.join(path);
        let canon_base = fs::canonicalize(base);
        let (inside, found) = match (&canon_base, fs::canonicalize(&joined)) {
            (Ok(canon_base), Ok(real)) => (real.starts_with(canon_base), real),
            // One of the two is not there, so no link can be read: the words of the path decide.
            (canon_base, _) => {
                let under_real = canon_base.as_ref().is_ok_and(|b| joined.starts_with(b));
                (under_real || joined.starts_with(base), joined)
            }
        };
        if !inside {
            return Err(art_err(format!(
                "artifact path escapes base directory: {raw:?} (--base-dir <dir> names another one)"
            )));
        }
        return Ok(found);
    }
    Ok(path.to_path_buf())
}

fn verify_file_pin(
    path: &Path,
    expected_sha256: Option<&str>,
    label: &str,
) -> Result<String, VoiceIdentityError> {
    let actual = compute_file_sha256(path)?;
    if let Some(expected) = expected_sha256 {
        let pinned = normalize_sha256(expected, &format!("{label}_sha256"))?;
        if !ct_eq_bytes(actual.as_bytes(), pinned.as_bytes()) {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("<artifact>");
            return Err(art_err(format!(
                "{label} SHA-256 mismatch for {name}: expected {pinned}, got {actual}"
            )));
        }
    }
    Ok(actual)
}

fn verify_named_pin(
    voice_id: &str,
    raw_path: &str,
    expected_sha256: Option<&str>,
    label: &str,
    base_dir: Option<&Path>,
    require_pin: bool,
) -> Result<String, VoiceIdentityError> {
    let resolved = resolve_artifact_path(raw_path, base_dir)?;
    if require_pin && expected_sha256.is_none() {
        return Err(art_err(format!(
            "voice '{voice_id}' missing {label}_sha256 pin for {}",
            resolved.display()
        )));
    }
    verify_file_pin(&resolved, expected_sha256, label)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceIdentityEntry {
    pub voice_id: String,
    pub source_kind: VoiceSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baked_weights_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baked_weights_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_txt_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_txt_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampler_seed: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_unpinned_none: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_inversion: Option<SpeakerInversionMetadata>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, Value>,
}

impl VoiceIdentityEntry {
    pub fn new(voice_id: impl Into<String>, source_kind: VoiceSourceKind) -> Self {
        Self {
            voice_id: voice_id.into(),
            source_kind,
            artifact_path: None,
            artifact_sha256: None,
            baked_weights_path: None,
            baked_weights_sha256: None,
            ref_txt_path: None,
            ref_txt_sha256: None,
            ref_text: None,
            sampler_seed: None,
            allow_unpinned_none: false,
            speaker_inversion: None,
            metadata: BTreeMap::new(),
        }
    }

    pub fn has_frozen_artifact_ref(&self) -> bool {
        let raw = match self.source_kind {
            VoiceSourceKind::Embed | VoiceSourceKind::Latent | VoiceSourceKind::Wav => {
                self.artifact_path.as_deref()
            }
            VoiceSourceKind::None => self.baked_weights_path.as_deref(),
        };
        raw.is_some_and(|p| !p.trim().is_empty())
    }

    pub fn validate_shape(&self) -> Result<(), VoiceIdentityError> {
        let vid = require_non_empty(&self.voice_id, "voice_id")?;
        for (val, name) in [
            (&self.artifact_sha256, "artifact_sha256"),
            (&self.baked_weights_sha256, "baked_weights_sha256"),
            (&self.ref_txt_sha256, "ref_txt_sha256"),
        ] {
            if let Some(sha) = val {
                normalize_sha256(sha, name)?;
            }
        }
        if !self.has_frozen_artifact_ref() {
            if let Some(seed) = self.sampler_seed {
                return Err(VoiceIdentityError::SamplerSeedOnly {
                    voice_id: vid,
                    sampler_seed: seed,
                });
            }
            if self.source_kind == VoiceSourceKind::None && !self.allow_unpinned_none {
                return Err(art_err(format!(
                    "voice '{vid}' with source_kind='none' requires a baked_weights_path"
                )));
            }
            if self.source_kind != VoiceSourceKind::None {
                return Err(art_err(format!(
                    "voice '{vid}' with source_kind='{}' requires artifact_path",
                    self.source_kind.as_str()
                )));
            }
        }
        if self.source_kind == VoiceSourceKind::Embed
            && self
                .artifact_path
                .as_deref()
                .is_some_and(|p| !is_speaker_inversion_path(p))
        {
            return Err(art_err(format!(
                "voice '{vid}' embed artifact must end with '{SPEAKER_EMBED_SUFFIX}': {:?}",
                self.artifact_path
            )));
        }
        if let Some(inversion) = &self.speaker_inversion {
            if self.source_kind != VoiceSourceKind::Embed {
                return Err(inv_err(format!(
                    "voice '{vid}' speaker_inversion metadata requires source_kind='embed'"
                )));
            }
            inversion.validate(&vid)?;
        }
        Ok(())
    }

    pub(super) fn normalized(mut self) -> Result<Self, VoiceIdentityError> {
        self.voice_id = require_non_empty(&self.voice_id, "voice_id")?;
        if let Some(sha) = self.artifact_sha256.take() {
            self.artifact_sha256 = Some(normalize_sha256(&sha, "artifact_sha256")?);
        }
        if let Some(sha) = self.baked_weights_sha256.take() {
            self.baked_weights_sha256 = Some(normalize_sha256(&sha, "baked_weights_sha256")?);
        }
        if let Some(sha) = self.ref_txt_sha256.take() {
            self.ref_txt_sha256 = Some(normalize_sha256(&sha, "ref_txt_sha256")?);
        }
        self.validate_shape()?;
        Ok(self)
    }

    pub fn primary_sha256(&self) -> Option<&str> {
        if self.source_kind == VoiceSourceKind::None {
            self.baked_weights_sha256
                .as_deref()
                .or(self.artifact_sha256.as_deref())
        } else {
            self.artifact_sha256.as_deref()
        }
    }

    pub fn primary_artifact_path(&self) -> Option<&str> {
        if self.source_kind == VoiceSourceKind::None {
            self.baked_weights_path.as_deref()
        } else {
            self.artifact_path.as_deref()
        }
    }

    pub fn verify(
        &self,
        base_dir: Option<&Path>,
        require_pin: bool,
    ) -> Result<Self, VoiceIdentityError> {
        self.validate_shape()?;
        let mut out = self.clone();
        out.voice_id = require_non_empty(&self.voice_id, "voice_id")?;

        if self.source_kind == VoiceSourceKind::None {
            if let Some(baked) = self.baked_weights_path.as_deref() {
                out.baked_weights_sha256 = Some(verify_named_pin(
                    &out.voice_id,
                    baked,
                    self.baked_weights_sha256.as_deref(),
                    "baked_weights",
                    base_dir,
                    require_pin,
                )?);
            }
            return Ok(out);
        }

        let art_ref = self
            .artifact_path
            .as_deref()
            .ok_or_else(|| art_err(format!("voice '{}' missing artifact_path", out.voice_id)))?;
        out.artifact_sha256 = Some(verify_named_pin(
            &out.voice_id,
            art_ref,
            self.artifact_sha256.as_deref(),
            "artifact",
            base_dir,
            require_pin,
        )?);
        if let Some(txt) = self.ref_txt_path.as_deref() {
            out.ref_txt_sha256 = Some(verify_named_pin(
                &out.voice_id,
                txt,
                self.ref_txt_sha256.as_deref(),
                "ref_txt",
                base_dir,
                require_pin,
            )?);
        }
        if let Some(baked) = self.baked_weights_path.as_deref() {
            out.baked_weights_sha256 = Some(verify_named_pin(
                &out.voice_id,
                baked,
                self.baked_weights_sha256.as_deref(),
                "baked_weights",
                base_dir,
                require_pin,
            )?);
        }
        Ok(out)
    }

    pub fn from_json_value(raw: &Value) -> Result<Self, VoiceIdentityError> {
        let map = raw
            .as_object()
            .ok_or_else(|| inv_err("voice entry must be a JSON object"))?;
        let voice_id = first_str(map, &["voice_id", "id", "name"])?
            .ok_or_else(|| inv_err("voice entry missing string voice_id"))?;
        let mut artifact_path = opt_str(map, "artifact_path")?;
        let baked_weights_path = first_str(map, &["baked_weights_path", "baked_weights"])?;
        let sampler_seed = match map.get("sampler_seed").or_else(|| map.get("seed")) {
            None | Some(Value::Null) => None,
            Some(val) => Some(
                val.as_i64()
                    .ok_or_else(|| inv_err("sampler_seed must be an integer or null"))?,
            ),
        };

        let source_kind = if let Some(raw_kind) = opt_str(map, "source_kind")? {
            VoiceSourceKind::parse(&raw_kind)?
        } else if let Some(p) = opt_str(map, "ref_embed")? {
            artifact_path.get_or_insert(p);
            VoiceSourceKind::Embed
        } else if let Some(p) = opt_str(map, "ref_latent")? {
            artifact_path.get_or_insert(p);
            VoiceSourceKind::Latent
        } else if let Some(p) = opt_str(map, "ref_wav")? {
            artifact_path.get_or_insert(p);
            VoiceSourceKind::Wav
        } else if baked_weights_path.is_some()
            || map.get("no_ref").and_then(Value::as_bool).unwrap_or(false)
            || sampler_seed.is_some()
        {
            VoiceSourceKind::None
        } else {
            return Err(inv_err(format!("voice '{voice_id}' missing source_kind")));
        };

        let speaker_inversion = match map.get("speaker_inversion") {
            None | Some(Value::Null) => None,
            Some(val) => Some(serde_json::from_value(val.clone()).map_err(|err| {
                inv_err(format!(
                    "voice '{voice_id}' invalid speaker_inversion: {err}"
                ))
            })?),
        };
        let metadata = match map.get("metadata") {
            None | Some(Value::Null) => BTreeMap::new(),
            Some(Value::Object(obj)) => obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            Some(_) => {
                return Err(inv_err(format!(
                    "voice '{voice_id}' metadata must be an object"
                )))
            }
        };

        Self {
            voice_id,
            source_kind,
            artifact_path,
            artifact_sha256: opt_str(map, "artifact_sha256")?,
            baked_weights_path,
            baked_weights_sha256: opt_str(map, "baked_weights_sha256")?,
            ref_txt_path: opt_str(map, "ref_txt_path")?,
            ref_txt_sha256: opt_str(map, "ref_txt_sha256")?,
            ref_text: opt_str(map, "ref_text")?,
            sampler_seed,
            allow_unpinned_none: map
                .get("allow_unpinned_none")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            speaker_inversion,
            metadata,
        }
        .normalized()
    }

    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

pub(super) fn opt_str(
    map: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, VoiceIdentityError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(inv_err(format!("field '{key}' must be a string or null"))),
    }
}

pub(super) fn first_str(
    map: &Map<String, Value>,
    keys: &[&str],
) -> Result<Option<String>, VoiceIdentityError> {
    for &key in keys {
        if let Some(val) = opt_str(map, key)? {
            return Ok(Some(val));
        }
    }
    Ok(None)
}

#[derive(Debug, Default, Clone)]
pub struct PinVoiceRequest<'a> {
    pub voice_id: &'a str,
    pub source_kind: Option<VoiceSourceKind>,
    pub artifact_path: Option<&'a str>,
    pub baked_weights_path: Option<&'a str>,
    pub ref_txt_path: Option<&'a str>,
    pub ref_text: Option<&'a str>,
    pub sampler_seed: Option<i64>,
    pub base_dir: Option<&'a Path>,
    pub speaker_inversion: Option<SpeakerInversionMetadata>,
    pub metadata: BTreeMap<String, Value>,
}

pub fn infer_source_kind(
    artifact_path: Option<&str>,
    baked_weights_path: Option<&str>,
    sampler_seed: Option<i64>,
    voice_id: &str,
) -> Result<VoiceSourceKind, VoiceIdentityError> {
    if let Some(raw) = artifact_path {
        let lower = Path::new(raw)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(raw)
            .to_ascii_lowercase();
        if lower.ends_with(SPEAKER_EMBED_SUFFIX) {
            return Ok(VoiceSourceKind::Embed);
        }
        if LATENT_SUFFIXES.iter().any(|sfx| lower.ends_with(sfx)) {
            return Ok(VoiceSourceKind::Latent);
        }
        if WAV_SUFFIXES.iter().any(|sfx| lower.ends_with(sfx)) {
            return Ok(VoiceSourceKind::Wav);
        }
        return Err(art_err(format!(
            "cannot infer VoiceSourceKind from {raw:?}"
        )));
    }
    if baked_weights_path.is_some() || sampler_seed.is_some() {
        return Ok(VoiceSourceKind::None);
    }
    Err(inv_err(format!(
        "cannot infer voice source for '{voice_id}' without artifact or source_kind"
    )))
}

pub fn pin_voice_artifact(
    req: PinVoiceRequest<'_>,
) -> Result<VoiceIdentityEntry, VoiceIdentityError> {
    let source_kind = match req.source_kind {
        Some(kind) => kind,
        None => infer_source_kind(
            req.artifact_path,
            req.baked_weights_path,
            req.sampler_seed,
            req.voice_id,
        )?,
    };
    let artifact_sha256 = req
        .artifact_path
        .map(|raw| compute_file_sha256(&resolve_artifact_path(raw, req.base_dir)?))
        .transpose()?;
    let baked_weights_sha256 = req
        .baked_weights_path
        .map(|raw| compute_file_sha256(&resolve_artifact_path(raw, req.base_dir)?))
        .transpose()?;
    let mut ref_text = req.ref_text.map(str::to_string);
    let ref_txt_sha256 = match req.ref_txt_path {
        Some(raw) => {
            let resolved = resolve_artifact_path(raw, req.base_dir)?;
            let digest = compute_file_sha256(&resolved)?;
            if ref_text.is_none() {
                let text =
                    crate::safe_io::read_regular_string_bounded(&resolved, 1024 * 1024, true)
                        .map_err(|err| {
                            art_err(format!(
                                "failed to read ref_txt {}: {err}",
                                resolved.display()
                            ))
                        })?;
                ref_text = Some(text.trim().to_string());
            }
            Some(digest)
        }
        None => None,
    };

    VoiceIdentityEntry {
        voice_id: req.voice_id.to_string(),
        source_kind,
        artifact_path: req.artifact_path.map(str::to_string),
        artifact_sha256,
        baked_weights_path: req.baked_weights_path.map(str::to_string),
        baked_weights_sha256,
        ref_txt_path: req.ref_txt_path.map(str::to_string),
        ref_txt_sha256,
        ref_text,
        sampler_seed: req.sampler_seed,
        allow_unpinned_none: false,
        speaker_inversion: req.speaker_inversion,
        metadata: req.metadata,
    }
    .normalized()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A base folder that is not there used to switch the check off.
    #[test]
    fn an_artifact_stays_in_its_base_when_either_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside.bin");
        fs::write(&outside, b"x").unwrap();
        let outside = outside.to_str().unwrap();
        let (missing, base) = (tmp.path().join("missing"), tmp.path().join("base"));
        fs::create_dir(&base).unwrap();
        for base in [&missing, &base] {
            for raw in [outside, "/nonexistent/artifact.bin"] {
                let why = resolve_artifact_path(raw, Some(base)).unwrap_err();
                assert!(why.to_string().contains("escapes base"), "{why}");
            }
            // Not there yet, and inside by its words: the caller says the file is missing.
            let inside = resolve_artifact_path("a.bin", Some(base)).unwrap();
            assert_eq!(inside, base.join("a.bin"));
        }
    }
}
