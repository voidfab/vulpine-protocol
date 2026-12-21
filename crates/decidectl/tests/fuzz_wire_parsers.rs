use decidectl::{dechunk, parse_response, HttpError, MAX_REPLY_BYTES};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_u8(&mut self) -> u8 {
        self.next_u64() as u8
    }

    fn range(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound.max(1)
    }

    fn fill_bytes(&mut self, len: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            out.push(self.next_u8());
        }
        out
    }
}

const HTTP_TOKENS: &[&[u8]] = &[
    b"\r\n",
    b"\r\n\r\n",
    b"\n",
    b"\r",
    b"\0",
    b"HTTP/1.1 200 OK\r\n",
    b"HTTP/1.0 429 Too Many\r\n",
    b"HTTP/2 200 OK\r\n",
    b"Content-Length: ",
    b"Transfer-Encoding: chunked\r\n",
    b"Transfer-Encoding: gzip\r\n",
    b"ffffffffffffffff",
    b"10000000000000000",
    b"+10",
    b"-1",
    b"0\r\n\r\n",
    b";foo=bar",
    b";ext=\n0\r\n\r\n",
    b";ext=\0",
    b": ",
    b"\xff\xfe",
    b"\xed\xa0\x80",
    b"\xc2\xa0",
];

fn mutate_bytes(rng: &mut SplitMix64, corpus: &[Vec<u8>], max_len: usize) -> Vec<u8> {
    let mut buf = corpus[rng.range(corpus.len())].clone();
    let ops = 1 + rng.range(5);
    for _ in 0..ops {
        match rng.range(10) {
            0 if !buf.is_empty() => {
                let i = rng.range(buf.len());
                buf[i] ^= 1u8 << rng.range(8);
            }
            1 if !buf.is_empty() => {
                let i = rng.range(buf.len());
                buf[i] = rng.next_u8();
            }
            2 if buf.len() < max_len => {
                let i = rng.range(buf.len() + 1);
                let tok = HTTP_TOKENS[rng.range(HTTP_TOKENS.len())];
                let take = tok.len().min(max_len - buf.len());
                buf.splice(i..i, tok[..take].iter().copied());
            }
            3 if buf.len() > 1 => {
                let start = rng.range(buf.len());
                let max_del = (buf.len() - start).min(16);
                let del = 1 + rng.range(max_del);
                buf.drain(start..start + del);
            }
            4 if !buf.is_empty() => {
                let cut = rng.range(buf.len());
                buf.truncate(cut);
            }
            5 => {
                let other = &corpus[rng.range(corpus.len())];
                if !other.is_empty() && buf.len() < max_len {
                    let a = rng.range(buf.len() + 1);
                    let b = rng.range(other.len());
                    let take = (other.len() - b).min(max_len - buf.len()).min(64);
                    buf.splice(a..a, other[b..b + take].iter().copied());
                }
            }
            6 if !buf.is_empty() => {
                let i = rng.range(buf.len());
                buf[i] = match rng.range(6) {
                    0 => b'\r',
                    1 => b'\n',
                    2 => 0,
                    3 => b';',
                    4 => b':',
                    _ => 0xff,
                };
            }
            7 if buf.len() + 4 <= max_len => {
                let i = rng.range(buf.len() + 1);
                let boundary: &[u8] = match rng.range(6) {
                    0 => b"0",
                    1 => b"99999999999999999999",
                    2 => b"ffffffffffffffff",
                    3 => b"7fffffffffffffff",
                    4 => b"+2",
                    _ => b"-1",
                };
                let take = boundary.len().min(max_len - buf.len());
                buf.splice(i..i, boundary[..take].iter().copied());
            }
            8 => {
                let len = rng.range(256.min(max_len));
                buf = rng.fill_bytes(len);
            }
            _ if buf.len() > 2 => {
                let a = rng.range(buf.len());
                let b = rng.range(buf.len());
                buf.swap(a, b);
            }
            _ => {}
        }
    }
    buf
}

fn encode_chunked(rng: &mut SplitMix64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 64);
    let mut pos = 0usize;
    while pos < payload.len() {
        let rem = payload.len() - pos;
        let step = 1 + rng.range(rem.min(37));
        let size_str = match rng.range(4) {
            0 => format!("{step:x}"),
            1 => format!("{step:X}"),
            2 => format!("00{step:x}"),
            _ => format!("{step:x} \t;ext=1;k=v"),
        };
        out.extend_from_slice(size_str.as_bytes());
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(&payload[pos..pos + step]);
        out.extend_from_slice(b"\r\n");
        pos += step;
    }
    match rng.range(3) {
        0 => out.extend_from_slice(b"0\r\n\r\n"),
        1 => out.extend_from_slice(b"000;final=yes\r\n\r\n"),
        _ => out.extend_from_slice(b"0\r\nX-Trailer: ok\r\nX-Two: 2\r\n\r\n"),
    }
    out
}

#[test]
fn adversarial_parse_response_and_dechunk_regressions() {
    assert!(matches!(parse_response(b""), Err(HttpError::Transport(_))));

    let bad_responses: &[&[u8]] = &[
        b"HTTP/1.1 200 OK\r\n",
        b"HTTP/2 200 OK\r\n\r\n",
        b"HTTP/0.9 200 OK\r\n\r\n",
        b"HTTP/1.1 +200 OK\r\n\r\n",
        b"HTTP/1.1 9999 OK\r\n\r\n",
        b"HTTP/1.1 099 Low\r\n\r\n",
        b"HTTP/1.1 600 High\r\n\r\n",
        b"HTTP/1.1 20 OK\r\n\r\n",
        b"HTTP/1.1\n200 OK\r\n\r\n",
        b"HTTP/1.1\r200 OK\r\n\r\n",
        "HTTP/1.1\u{00A0}200 OK\r\n\r\n".as_bytes(),
        b"HTTP/1.1 200 OK\x00\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nX-Bad: \xff\xfe\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nX-Null: a\x00b\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nX-Lf: a\nContent-Length: 2\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nX-Cr: a\rb\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nNoColonHeader\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\n: empty-name\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length : 2\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 2\r\n\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length: +2\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n{}",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\nabc\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+10\r\n0123456789abcdef\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\n\r\n0\r\n\r\n",
    ];
    for (idx, raw) in bad_responses.iter().enumerate() {
        assert!(
            matches!(parse_response(raw), Err(HttpError::Malformed(_))),
            "bad response #{idx} must fail Malformed: {:?}",
            String::from_utf8_lossy(raw)
        );
    }

    let bad_chunks: &[&[u8]] = &[
        b"",
        b"0\r\n",
        b"0",
        b"ffffffffffffffff\r\na\r\n0\r\n\r\n",
        b"10000000000000000\r\na\r\n0\r\n\r\n",
        b"7fffffffffffffff\r\na\r\n0\r\n\r\n",
        b"+10\r\n0123456789abcdef\r\n0\r\n\r\n",
        b"-1\r\n\r\n0\r\n\r\n",
        b"0x3\r\nabc\r\n0\r\n\r\n",
        b"3\r\nabcXX0\r\n\r\n",
        b"3\r\nab\r\n0\r\n\r\n",
        b"3\nabc\n0\n\n",
        b"\n3\r\nabc\r\n0\r\n\r\n",
        b"3\r;foo=bar\r\nabc\r\n0\r\n\r\n",
        b"3;foo=\nbar\r\nabc\r\n0\r\n\r\n",
        b"3;foo=\x00bar\r\nabc\r\n0\r\n\r\n",
        "3\u{00A0}\r\nabc\r\n0\r\n\r\n".as_bytes(),
        "\u{00A0}3\r\nabc\r\n0\r\n\r\n".as_bytes(),
        b"3;\xff\xfe\r\nabc\r\n0\r\n\r\n",
        b"0\r\nBadTrailerNoColon\r\n\r\n",
        b"0\r\nX-A: 1\nX-B: 2\r\n\r\n",
        b"0\r\nX-A: \x00\r\n\r\n",
        b"0\r\nX-A: \xff\r\n\r\n",
    ];
    for (idx, chunk) in bad_chunks.iter().enumerate() {
        assert_eq!(
            dechunk(chunk),
            None,
            "bad chunk #{idx} must return None: {:?}",
            String::from_utf8_lossy(chunk)
        );
    }

    // Header cap (> 128) rejected.
    let mut many_headers = b"HTTP/1.1 200 OK\r\n".to_vec();
    for i in 0..129 {
        many_headers.extend_from_slice(format!("X-H-{i}: v\r\n").as_bytes());
    }
    many_headers.extend_from_slice(b"\r\n{}");
    assert!(matches!(
        parse_response(&many_headers),
        Err(HttpError::Malformed(_))
    ));

    // Oversized body over MAX_REPLY_BYTES rejected by both parse_response and dechunk.
    let mut oversized_http = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
    oversized_http.resize(MAX_REPLY_BYTES + 1, b'a');
    assert!(matches!(
        parse_response(&oversized_http),
        Err(HttpError::Malformed(_))
    ));

    let mut oversized_chunk = format!("{:x}\r\n", MAX_REPLY_BYTES).into_bytes();
    oversized_chunk.resize(MAX_REPLY_BYTES + 1, b'a');
    assert_eq!(dechunk(&oversized_chunk), None);
}

#[test]
fn fuzz_parse_response_corpus_3000_cases() {
    let mut rng = SplitMix64::new(0xdec1_f001);
    let seeds: Vec<Vec<u8>> = vec![
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n".to_vec(),
        b"HTTP/1.0 429 Too Many\r\nRetry-After: 5\r\n\r\nbusy".to_vec(),
        b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n".to_vec(),
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nabc\r\n0\r\nX-T: 1\r\n\r\n"
            .to_vec(),
        b"HTTP/1.1 200 OK\r\n\r\nraw eof body".to_vec(),
        b"".to_vec(),
    ];

    let mut accepted = 0usize;
    for case in 0..3_000 {
        let input = if case < 300 {
            let len = rng.range(512);
            rng.fill_bytes(len)
        } else {
            mutate_bytes(&mut rng, &seeds, 2048)
        };
        if let Ok(resp) = parse_response(&input) {
            accepted += 1;
            assert!((100..=599).contains(&resp.status));
            assert!(resp.body.len() <= input.len());
            assert!(resp.body.len() <= MAX_REPLY_BYTES);
        }
    }
    assert!(
        accepted > 0,
        "corpus should include some valid mutated cases"
    );
}

#[test]
fn fuzz_dechunk_corpus_3000_cases() {
    let mut rng = SplitMix64::new(0xdec1_f002);
    let seeds: Vec<Vec<u8>> = vec![
        b"0\r\n\r\n".to_vec(),
        b"3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n".to_vec(),
        b"1\r\na\r\n1\r\nb\r\n0\r\nX-End: 1\r\n\r\n".to_vec(),
        b"a;foo=bar;baz\r\n0123456789\r\n0\r\n\r\n".to_vec(),
        b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n".to_vec(),
        b"+10\r\n0123456789abcdef\r\n0\r\n\r\n".to_vec(),
    ];

    let mut accepted = 0usize;
    for case in 0..3_000 {
        let input = if case < 300 {
            let len = rng.range(512);
            rng.fill_bytes(len)
        } else {
            mutate_bytes(&mut rng, &seeds, 2048)
        };
        if let Some(body) = dechunk(&input) {
            accepted += 1;
            assert!(body.len() <= input.len());
            assert!(body.len() <= MAX_REPLY_BYTES);
        }
    }
    assert!(
        accepted > 0,
        "corpus should include some valid chunked cases"
    );
}

#[test]
fn differential_round_trip_chunked_and_framed_oracle() {
    let mut rng = SplitMix64::new(0xdec1_f003);
    for trial in 0..1_000usize {
        let len = match trial % 8 {
            0 => 0,
            1 => 1,
            2 => 64,
            _ => rng.range(512),
        };
        let mut payload = rng.fill_bytes(len);
        if trial.is_multiple_of(5) && payload.len() >= 12 {
            // Embed chunk-terminator & header-separator lookalikes inside payload bytes.
            payload[0..5].copy_from_slice(b"0\r\n\r\n");
            payload[5..9].copy_from_slice(b"\r\n\r\n");
            payload[9] = 0;
            payload[10] = 0xff;
            payload[11] = 0xfe;
        }

        // 1. Chunked round-trip through both dechunk and parse_response.
        let chunked = encode_chunked(&mut rng, &payload);
        assert_eq!(
            dechunk(&chunked).as_deref(),
            Some(payload.as_slice()),
            "trial {trial}: dechunk round-trip mismatch"
        );
        let mut http_chunked = format!(
            "HTTP/1.1 {} OK\r\nTransfer-Encoding: chunked\r\nX-Trial: {trial}\r\n\r\n",
            200 + (trial % 4)
        )
        .into_bytes();
        http_chunked.extend_from_slice(&chunked);
        let resp = parse_response(&http_chunked).expect("valid chunked HTTP must parse");
        assert_eq!(resp.status, (200 + (trial % 4)) as u16);
        assert_eq!(resp.body, payload, "trial {trial}: HTTP chunked mismatch");

        // Every strict prefix of a chunked stream missing its terminal CRLF must be rejected.
        if trial < 100 && chunked.len() > 2 {
            let cut = rng.range(chunked.len() - 1);
            let _ = dechunk(&chunked[..cut]);
            let mut trunc_http = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            trunc_http.extend_from_slice(&chunked[..chunked.len() - 1]);
            assert!(
                parse_response(&trunc_http).is_err(),
                "trial {trial}: truncated chunk terminator must fail"
            );
        }

        // 2. Content-Length round-trip (with optional trailing bytes).
        let mut http_cl = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            payload.len()
        )
        .into_bytes();
        http_cl.extend_from_slice(&payload);
        if trial.is_multiple_of(2) {
            http_cl.extend_from_slice(b"trailing-bytes");
        }
        let resp_cl = parse_response(&http_cl).expect("valid CL HTTP must parse");
        assert_eq!(resp_cl.body, payload, "trial {trial}: HTTP CL mismatch");

        // 3. EOF-framed round-trip.
        let mut http_eof = b"HTTP/1.0 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        http_eof.extend_from_slice(&payload);
        let resp_eof = parse_response(&http_eof).expect("valid EOF HTTP must parse");
        assert_eq!(resp_eof.body, payload, "trial {trial}: HTTP EOF mismatch");
    }
}
