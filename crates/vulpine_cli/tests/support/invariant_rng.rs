//! The seeded generator the CLI's formal invariants share, and the parser invariant's inputs: both halves draw the
//! same cases from the same seed.

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(n).unwrap_or(1)).unwrap_or(0)
    }
    pub fn bit(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
    pub fn adv_str(&mut self, max_len: usize) -> String {
        const POOL: &[char] = &[
            'a', 'Z', '0', '-', '_', '.', '/', '\\', ' ', '\t', '\n', '\r', '\0', '\x01', '\x07',
            '\x1b', '\x7f', '<', '>', '&', '"', '\'', '=', '[', ']', '#', '%', ':', ';', ',', '!',
            '?', '|', 'é', '🦊', '\u{FFFE}',
        ];
        match self.below(10) {
            0 => String::new(),
            1 => "../etc/passwd".to_owned(),
            2 => "ok\"\n[injected]\nkey = \"boom".to_owned(),
            3 => "a\0b\nc<script>&\"'".to_owned(),
            4 => "x".repeat(300),
            5 => "file:///var/audio/take <1> \"&'\x00\n.wav".to_owned(),
            _ => (0..self.below(max_len + 1))
                .map(|_| *self.pick(POOL))
                .collect(),
        }
    }
}

/// One parser case: an argv, a junk document, the draw that names a hardpoint slot and raw archive bytes.
pub fn parser_case(rng: &mut Rng, tokens: &[&str]) -> (Vec<String>, String, u64, Vec<u8>) {
    let argv: Vec<String> = (0..rng.below(10))
        .map(|_| {
            if rng.bit() {
                (*rng.pick(tokens)).to_owned()
            } else {
                rng.adv_str(32)
            }
        })
        .collect();
    let junk = rng.adv_str(64);
    let slot = rng.next_u64();
    let raw = (0..rng.below(128))
        .map(|_| u8::try_from(rng.next_u64() & 0xFF).unwrap_or(0))
        .collect();
    (argv, junk, slot, raw)
}

pub fn parser_tokens() -> Vec<&'static str> {
    let mut tokens: Vec<&str> = "list models plan apply rollback status undo stt tts brain \
        decision wake vision --config --catalog --state --model --provider --digest --pin --slot \
        --dry-run --json --yes --no-first-turn --branch run_here connect_elsewhere --models \
        default --brain local llama.cpp=http://127.0.0.1:8080 --brain-model --login-item on off \
        --wait 999999999 -1 --trace --dir --unknown ../bad foo-app doctor help"
        .split_whitespace()
        .collect();
    tokens.push("");
    tokens
}
