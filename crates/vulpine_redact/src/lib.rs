//! Secret redaction for text a program writes to logs, traces and replies.
//!
//! A [`Redactor`] runs a fixed list of rules (a PEM private key, credentials in a URL, GitHub, GitLab, Slack, AWS,
//! Hugging Face, Telegram and model-provider keys, an `Authorization` header) and replaces each secret it finds with
//! `[REDACTED:<rule>]`. A value that reads as a placeholder (`$VAR`, `{{x}}`, `<token>`, or one holding a word such as
//! `example` or `dummy`) is left as it is, and text already redacted is not redacted again.
//!
//! - [`standard`] and [`redact_standard`] are for text that is mostly not secret: a token rule fires only when the
//!   candidate's Shannon entropy ([`shannon_entropy`]) clears a floor, so an ordinary word with a key's prefix stays.
//! - [`strict`] and [`redact_strict`] drop the entropy floor and add the JWT, Google API key, basic-auth and generic
//!   `key = value` rules (`password`, `secret`, `token`, `api_key`, ...), for text where a false alarm costs less than
//!   a leak.

use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

struct RuleDef {
    name: &'static str,
    prefilters: &'static [&'static str],
    case_insensitive: bool,
    pattern: &'static str,
    secret_group: usize,
    payload_group: usize,
    min_entropy: Option<f64>,
    check_placeholder: bool,
    strict_only: bool,
}

struct CompiledRule {
    def: &'static RuleDef,
    regex: Regex,
}

pub struct Redactor {
    rules: Vec<CompiledRule>,
    enforce_entropy: bool,
}

const STANDARD_ENTROPY_MIN: f64 = 2.2;

const RULES: &[RuleDef] = &[
    RuleDef {
        name: "pem_private_key",
        prefilters: &["PRIVATE KEY-----"],
        case_insensitive: false,
        pattern: r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----|(?:[\r\n]+(?:[A-Za-z0-9+/=]{16,}|(?:Proc-Type|DEK-Info):[^\r\n]*))*)",
        secret_group: 0,
        payload_group: 0,
        min_entropy: None,
        check_placeholder: false,
        strict_only: false,
    },
    RuleDef {
        name: "url_userinfo",
        prefilters: &["://"],
        case_insensitive: false,
        pattern: r"[A-Za-z][A-Za-z0-9+.-]*://([^/\s:@?#\[\]]+:[^/\s@?#\[\]]+)@",
        secret_group: 1,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "github_pat",
        prefilters: &["github_pat_"],
        case_insensitive: false,
        pattern: r"(?-u:\b)github_pat_([A-Za-z0-9_]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "github_token",
        prefilters: &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        case_insensitive: false,
        pattern: r"(?-u:\b)gh[pousr]_([A-Za-z0-9_]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "anthropic_key",
        prefilters: &["sk-ant-"],
        case_insensitive: false,
        pattern: r"(?-u:\b)sk-ant-(?:api\d{2}-)?([A-Za-z0-9_-]{16,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "openai_key",
        prefilters: &["sk-"],
        case_insensitive: false,
        pattern: r"(?-u:\b)sk-(?:proj-|svcacct-)?([A-Za-z0-9_-]{12,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "xai_key",
        prefilters: &["xai-"],
        case_insensitive: false,
        pattern: r"(?-u:\b)xai-([A-Za-z0-9_-]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "groq_key",
        prefilters: &["gsk_"],
        case_insensitive: false,
        pattern: r"(?-u:\b)gsk_([A-Za-z0-9]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "gitlab_pat",
        prefilters: &["glpat-"],
        case_insensitive: false,
        pattern: r"(?-u:\b)glpat-([A-Za-z0-9_-]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "slack_token",
        prefilters: &["xoxb-", "xoxp-", "xoxa-", "xoxr-"],
        case_insensitive: false,
        pattern: r"(?-u:\b)xox[bpar]-([A-Za-z0-9-]{10,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "aws_access_key",
        prefilters: &["AKIA"],
        case_insensitive: false,
        pattern: r"(?-u:\b)AKIA([0-9A-Z]{16})(?-u:\b)",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "huggingface_token",
        prefilters: &["hf_"],
        case_insensitive: false,
        pattern: r"(?-u:\b)hf_([A-Za-z0-9]{20,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "telegram_bot_token",
        prefilters: &[":AA"],
        case_insensitive: false,
        pattern: r"(?-u:\b)[0-9]{8,10}:AA([A-Za-z0-9_-]{33,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: Some(STANDARD_ENTROPY_MIN),
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "auth_header",
        prefilters: &["authorization", "bearer"],
        case_insensitive: true,
        pattern: r#"(?i)(?-u:\b)(?:authorization["']?\s*[:=]\s*["']?(?:(?:bearer|basic|token)\s+)?|bearer\s+)([A-Za-z0-9._~+/=-]{4,})"#,
        secret_group: 1,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: false,
    },
    RuleDef {
        name: "jwt",
        prefilters: &["eyJ"],
        case_insensitive: false,
        pattern: r"(?-u:\b)eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.([A-Za-z0-9_-]{10,})",
        secret_group: 0,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: true,
    },
    RuleDef {
        name: "google_api_key",
        prefilters: &["AIza"],
        case_insensitive: false,
        pattern: r"(?-u:\b)AIza([0-9A-Za-z_-]{35})(?-u:\b)",
        secret_group: 0,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: true,
    },
    RuleDef {
        name: "basic_auth",
        prefilters: &["basic"],
        case_insensitive: true,
        pattern: r"(?i)(?-u:\b)basic\s+([A-Za-z0-9._~+/=-]{8,})",
        secret_group: 1,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: true,
    },
    RuleDef {
        name: "kv_secret",
        prefilters: &[
            "api_key",
            "apikey",
            "api-key",
            "access_token",
            "client_secret",
            "private_key",
            "password",
            "passwd",
            "secret",
            "token",
        ],
        case_insensitive: true,
        pattern: r#"(?i)(?-u:\b)(?:api[_-]?key|access_token|client_secret|private_key|password|passwd|secret|token)["']?\s*[:=]\s*["']?([^\s"'&,;\]})]{4,})"#,
        secret_group: 1,
        payload_group: 1,
        min_entropy: None,
        check_placeholder: true,
        strict_only: true,
    },
];

static STANDARD: OnceLock<Redactor> = OnceLock::new();
static STRICT: OnceLock<Redactor> = OnceLock::new();

impl Redactor {
    fn compile(strict: bool) -> Self {
        let rules = RULES
            .iter()
            .filter(|def| strict || !def.strict_only)
            .map(|def| CompiledRule {
                def,
                regex: Regex::new(def.pattern).expect("canonical redaction regex must compile"),
            })
            .collect();
        Self {
            rules,
            enforce_entropy: !strict,
        }
    }

    #[must_use]
    pub fn standard() -> &'static Self {
        STANDARD.get_or_init(|| Self::compile(false))
    }

    #[must_use]
    pub fn strict() -> &'static Self {
        STRICT.get_or_init(|| Self::compile(true))
    }

    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        let mut current = Cow::Borrowed(text);
        for rule in &self.rules {
            if let Cow::Owned(next) = apply_rule(current.as_ref(), rule, self.enforce_entropy) {
                current = Cow::Owned(next);
            }
        }
        current.into_owned()
    }
}

#[must_use]
pub fn standard() -> &'static Redactor {
    Redactor::standard()
}

#[must_use]
pub fn strict() -> &'static Redactor {
    Redactor::strict()
}

#[must_use]
pub fn redact_standard(text: &str) -> String {
    Redactor::standard().redact(text)
}

#[must_use]
pub fn redact_strict(text: &str) -> String {
    Redactor::strict().redact(text)
}

#[must_use]
pub fn shannon_entropy(s: &str) -> f64 {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    for &b in bytes {
        counts[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    let mut entropy = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = c as f64 / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if h.len() < n.len() {
        return false;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

fn matches_prefilter(text: &str, prefilters: &[&str], case_insensitive: bool) -> bool {
    if case_insensitive {
        prefilters
            .iter()
            .any(|kw| contains_ascii_ignore_case(text, kw))
    } else {
        prefilters.iter().any(|kw| text.contains(kw))
    }
}

fn is_placeholder(value: &str) -> bool {
    if value.starts_with("[REDACTED:")
        || value.starts_with('$')
        || value.starts_with("{{")
        || (value.starts_with('<') && value.ends_with('>'))
    {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "example",
        "placeholder",
        "dummy",
        "fake",
        "sample",
        "redacted",
        "your_key",
        "your-key",
        "your_token",
        "your-token",
        "changeme",
        "replace_me",
        "replace-me",
        "insert_here",
        "insert-here",
        "not_a_secret",
        "not-a-secret",
        "xxxxxx",
        "******",
        "000000000000",
        "...",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

fn is_auth_prose_word(value: &str) -> bool {
    const WORDS: &[&str] = &[
        "token",
        "tokens",
        "auth",
        "authentication",
        "header",
        "headers",
        "credential",
        "credentials",
        "missing",
        "invalid",
        "expired",
        "required",
        "none",
        "null",
        "must",
        "should",
    ];
    WORDS.iter().any(|w| value.eq_ignore_ascii_case(w))
}

fn apply_rule<'a>(text: &'a str, rule: &CompiledRule, enforce_entropy: bool) -> Cow<'a, str> {
    if !matches_prefilter(text, rule.def.prefilters, rule.def.case_insensitive) {
        return Cow::Borrowed(text);
    }
    let mut out: Option<String> = None;
    let mut last = 0usize;
    for caps in rule.regex.captures_iter(text) {
        let Some(secret_m) = caps.get(rule.def.secret_group) else {
            continue;
        };
        let Some(payload_m) = caps.get(rule.def.payload_group) else {
            continue;
        };
        let secret = secret_m.as_str();
        let payload = payload_m.as_str();
        if secret.starts_with("[REDACTED:") || payload.starts_with("[REDACTED:") {
            continue;
        }
        if rule.def.check_placeholder && is_placeholder(payload) {
            continue;
        }
        if matches!(rule.def.name, "auth_header" | "basic_auth") && is_auth_prose_word(payload) {
            continue;
        }
        if enforce_entropy {
            if let Some(min_h) = rule.def.min_entropy {
                if shannon_entropy(payload) < min_h {
                    continue;
                }
            }
        }
        let buf = out.get_or_insert_with(|| String::with_capacity(text.len()));
        buf.push_str(&text[last..secret_m.start()]);
        buf.push_str("[REDACTED:");
        buf.push_str(rule.def.name);
        buf.push(']');
        last = secret_m.end();
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&text[last..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(prefix: &str, body: &str) -> String {
        format!("{prefix}{body}")
    }

    #[test]
    fn redacts_all_standard_token_families() {
        let cases = [
            (
                synthetic("ghp_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:github_token]",
            ),
            (
                synthetic("gho_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:github_token]",
            ),
            (
                synthetic("ghu_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:github_token]",
            ),
            (
                synthetic("ghs_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:github_token]",
            ),
            (
                synthetic("ghr_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:github_token]",
            ),
            (
                synthetic(
                    "github_pat_",
                    "11A2B3C4D5E6F7G8H9I0J1_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789abc",
                ),
                "[REDACTED:github_pat]",
            ),
            (
                synthetic("sk-ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV"),
                "[REDACTED:anthropic_key]",
            ),
            (
                synthetic("sk-ant-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV"),
                "[REDACTED:anthropic_key]",
            ),
            (
                synthetic("sk-proj-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV"),
                "[REDACTED:openai_key]",
            ),
            (
                synthetic("sk-", "9a8b7c6d5e4f3g2h1i0jKLMN"),
                "[REDACTED:openai_key]",
            ),
            (
                synthetic("xai-", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUV"),
                "[REDACTED:xai_key]",
            ),
            (
                synthetic("gsk_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUVWXYZ"),
                "[REDACTED:groq_key]",
            ),
            (
                synthetic("glpat-", "9a8b7c6d5e4f3g2h1i0jKLMN"),
                "[REDACTED:gitlab_pat]",
            ),
            (
                synthetic("xoxb-", "1234567890-9a8b7c6d5e4f-KLMNOPQRST"),
                "[REDACTED:slack_token]",
            ),
            (
                synthetic("xoxp-", "1234567890-9a8b7c6d5e4f-KLMNOPQRST"),
                "[REDACTED:slack_token]",
            ),
            (
                synthetic("xoxa-", "1234567890-9a8b7c6d5e4f-KLMNOPQRST"),
                "[REDACTED:slack_token]",
            ),
            (
                synthetic("xoxr-", "1234567890-9a8b7c6d5e4f-KLMNOPQRST"),
                "[REDACTED:slack_token]",
            ),
            (
                synthetic("AKIA", "9Q8W7E6R5T4Y3U2I"),
                "[REDACTED:aws_access_key]",
            ),
            (
                synthetic("hf_", "9a8b7c6d5e4f3g2h1i0jKLMNOPQRST"),
                "[REDACTED:huggingface_token]",
            ),
            (
                synthetic("123456789:", "AAH9a8b7c6d5e4f3g2h1i0jKLMNOPQRSTUV"),
                "[REDACTED:telegram_bot_token]",
            ),
        ];

        for (token, expected_tag) in cases {
            let line = format!("before {token} after");
            let redacted = redact_standard(&line);
            assert_eq!(redacted, format!("before {expected_tag} after"));
            assert!(!redacted.contains(&token));
        }
    }

    #[test]
    fn redacts_pem_url_userinfo_and_auth_headers() {
        let pem = format!(
            "{}\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\n{}",
            concat!("-----BEGIN ", "RSA ", "PRIVATE ", "KEY-----"),
            concat!("-----END ", "RSA ", "PRIVATE ", "KEY-----"),
        );
        let pem_out = redact_standard(&format!("key:\n{pem}\ndone"));
        assert_eq!(pem_out, "key:\n[REDACTED:pem_private_key]\ndone");

        let url = "connect https://alice:s3cr3tPass!@api.internal:8443/v1?x=1";
        assert_eq!(
            redact_standard(url),
            "connect https://[REDACTED:url_userinfo]@api.internal:8443/v1?x=1"
        );

        let hdr = format!(
            "{}: {} {}",
            "Authorization", "Bearer", "eyOpaqueToken9a8b7c6d5e"
        );
        assert_eq!(
            redact_standard(&hdr),
            "Authorization: Bearer [REDACTED:auth_header]"
        );

        let prose = "the bearer token is expired";
        assert_eq!(redact_standard(prose), prose);
    }

    #[test]
    fn placeholder_allow_list_skips_synthetic_placeholders() {
        let aws_doc = synthetic("AKIA", "IOSFODNN7EXAMPLE");
        assert_eq!(redact_standard(&aws_doc), aws_doc);

        let ant_placeholder = synthetic("sk-ant-api03-", "placeholder-9a8b7c6d5e4f3g2h");
        assert_eq!(redact_standard(&ant_placeholder), ant_placeholder);

        let gh_dummy = synthetic("ghp_", "dummy9a8b7c6d5e4f3g2h1i0jKLMNOPQRS");
        assert_eq!(redact_standard(&gh_dummy), gh_dummy);

        let auth_placeholder = format!("{}: {} your-token-here", "Authorization", "Bearer");
        assert_eq!(redact_standard(&auth_placeholder), auth_placeholder);
    }

    #[test]
    fn entropy_gate_filters_low_entropy_in_standard_and_redacts_in_strict() {
        let low_entropy = synthetic("sk-", "abababababababababababab");
        assert!(shannon_entropy("abababababababababababab") < STANDARD_ENTROPY_MIN);
        assert_eq!(redact_standard(&low_entropy), low_entropy);
        assert_eq!(redact_strict(&low_entropy), "[REDACTED:openai_key]");

        let kv = format!("{}={}", "api_key", "s3cr3tVal99");
        assert_eq!(redact_standard(&kv), kv);
        assert_eq!(redact_strict(&kv), "api_key=[REDACTED:kv_secret]");
    }

    #[test]
    fn utf8_boundaries_and_idempotency() {
        let pat = synthetic(
            "github_pat_",
            "11A2B3C4D5E6F7G8H9I0J1_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789abc",
        );
        let ant = synthetic("sk-ant-api03-", "9a8b7c6d5e4f3g2h1i0jKLMN_opqrSTUV");
        let input = format!("🔑{pat}日本語—é{ant}🦀 https://alice:s3cr3t@host/é");
        let once = redact_standard(&input);
        assert_eq!(
            once,
            "🔑[REDACTED:github_pat]日本語—é[REDACTED:anthropic_key]🦀 https://[REDACTED:url_userinfo]@host/é"
        );
        assert_eq!(redact_standard(&once), once);
        assert_eq!(redact_strict(&once), once);
    }

    #[test]
    fn closes_json_quoted_keys_tab_basic_auth_and_truncated_pem_bypasses() {
        let json_auth = r#"{"authorization": "Basic dXNlcjpwYXNz", "token": "s3cr3tVal99"}"#;
        assert_eq!(
            redact_standard(json_auth),
            r#"{"authorization": "Basic [REDACTED:auth_header]", "token": "s3cr3tVal99"}"#
        );
        assert_eq!(
            redact_strict(json_auth),
            r#"{"authorization": "Basic [REDACTED:auth_header]", "token": "[REDACTED:kv_secret]"}"#
        );
        let tab_basic = "Basic\tdXNlcjpwYXNz";
        assert_eq!(redact_strict(tab_basic), "Basic\t[REDACTED:basic_auth]");
        let trunc_pem = format!(
            "{}\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7\nafter",
            concat!("-----BEGIN ", "RSA ", "PRIVATE ", "KEY-----"),
        );
        assert_eq!(
            redact_standard(&trunc_pem),
            "[REDACTED:pem_private_key]\nafter"
        );
    }
}
