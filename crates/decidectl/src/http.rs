//! The one HTTP exchange decision.v1 needs: a JSON `POST` over plain HTTP/1.1
//! with `Connection: close`, the reply read to EOF under a size cap. The
//! decision servers vulpine speaks to (kev.serve, jevmlx, openjev; none of them in this crate) sit on the same
//! host or the LAN; there is no TLS, redirect, keep-alive or proxy to handle,
//! so no HTTP stack is pulled in for it.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    host: String,
    port: u16,
    path: String,
}

impl Endpoint {
    /// `http://host[:port][/path]`; anything else is refused at config time.
    pub fn parse(url: &str) -> Result<Endpoint, String> {
        if !url.is_ascii()
            || url
                .bytes()
                .any(|b| b <= 0x20 || b == 0x7f || b == b'\\' || b == b'#')
        {
            return Err("endpoint URL contains control character or invalid byte".into());
        }
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| "only plain http:// endpoints are spoken".to_string())?;
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
            Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
            None => (rest, "/".to_string()),
        };
        if authority.contains('@') {
            return Err("endpoint URL must not contain userinfo".into());
        }
        if authority.is_empty() {
            return Err(format!("{url}: no host"));
        }
        let port_of = |port: &str| {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("{url}: bad port {port:?}"));
            }
            port.parse::<u16>()
                .ok()
                .filter(|&p| p > 0)
                .ok_or_else(|| format!("{url}: bad port {port:?}"))
        };
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (host, after) = v6
                .split_once(']')
                .ok_or_else(|| format!("{url}: unclosed [host]"))?;
            if host.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(format!("{url}: invalid IPv6 host"));
            }
            if after.is_empty() {
                (host, 80)
            } else if let Some(port) = after.strip_prefix(':') {
                (host, port_of(port)?)
            } else {
                return Err(format!("{url}: trailing characters after [host]"));
            }
        } else {
            let (host, port) = match authority.rsplit_once(':') {
                Some((host, port)) => (host, port_of(port)?),
                None => (authority, 80),
            };
            if host.is_empty()
                || host.starts_with('-')
                || !host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Err(format!("{url}: invalid host"));
            }
            (host, port)
        };
        if host.is_empty() {
            return Err(format!("{url}: no host"));
        }
        Ok(Endpoint {
            host: host.to_string(),
            port,
            path,
        })
    }

    fn host_header(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// The same server at another path (`/ready` beside `/v1/systemone`).
    pub fn at(&self, path: &str) -> Endpoint {
        Endpoint {
            host: self.host.clone(),
            port: self.port,
            path: path.to_string(),
        }
    }
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// A single, non-list build identifier. A proxy may fold duplicate
    /// headers into a comma-separated value; that isn't evidence either.
    pub(crate) fn revision(&self) -> Option<&str> {
        let mut revisions = self
            .headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("x-systemone-revision"));
        let revision = revisions.next()?.1.as_str();
        (revisions.next().is_none()
            && (1..=256).contains(&revision.len())
            && revision.bytes().all(|c| c.is_ascii_graphic() && c != b','))
        .then_some(revision)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug)]
pub enum HttpError {
    /// Connect, write or read failed.
    Transport(String),
    /// The reply is not HTTP, or is larger than the cap.
    Malformed(String),
}

fn valid_request_path(path: &str) -> bool {
    path.starts_with('/') && !path.contains('#') && path.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

fn valid_request_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

pub async fn post_json(
    endpoint: &Endpoint,
    body: &[u8],
    request_id: Option<&str>,
    max_bytes: usize,
) -> Result<Response, HttpError> {
    if !valid_request_path(&endpoint.path) {
        return Err(HttpError::Malformed("invalid request path".into()));
    }
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        endpoint.path,
        endpoint.host_header(),
        body.len()
    );
    if let Some(id) = request_id.filter(|id| valid_request_id(id)) {
        head.push_str(&format!("X-Request-Id: {id}\r\n"));
    }
    head.push_str("\r\n");
    exchange(endpoint, head.as_bytes(), body, max_bytes).await
}

/// A bodiless `GET` (the `/ready` gate).
pub async fn get(endpoint: &Endpoint, max_bytes: usize) -> Result<Response, HttpError> {
    if !valid_request_path(&endpoint.path) {
        return Err(HttpError::Malformed("invalid request path".into()));
    }
    let head = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        endpoint.path,
        endpoint.host_header()
    );
    exchange(endpoint, head.as_bytes(), &[], max_bytes).await
}

async fn exchange(
    endpoint: &Endpoint,
    head: &[u8],
    body: &[u8],
    max_bytes: usize,
) -> Result<Response, HttpError> {
    let max_bytes = max_bytes.min(crate::MAX_REPLY_BYTES);
    let mut sock = TcpStream::connect((endpoint.host.as_str(), endpoint.port))
        .await
        .map_err(|e| HttpError::Transport(format!("connect: {e}")))?;
    let _ = sock.set_nodelay(true);
    sock.write_all(head)
        .await
        .map_err(|e| HttpError::Transport(format!("write: {e}")))?;
    if !body.is_empty() {
        sock.write_all(body)
            .await
            .map_err(|e| HttpError::Transport(format!("write: {e}")))?;
    }

    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = sock
            .read(&mut chunk)
            .await
            .map_err(|e| HttpError::Transport(format!("read: {e}")))?;
        if n == 0 {
            break;
        }
        if raw.len().saturating_add(n) > max_bytes {
            return Err(HttpError::Malformed(format!(
                "reply over {max_bytes} bytes"
            )));
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    parse_response(&raw)
}

fn has_bad_header_ctl(s: &str) -> bool {
    s.bytes()
        .any(|b| b == b'\r' || b == b'\n' || b == 0 || (b < 0x20 && b != b'\t') || b == 0x7f)
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b':')
}

pub fn parse_response(raw: &[u8]) -> Result<Response, HttpError> {
    let malformed = |why: &str| HttpError::Malformed(why.to_string());
    if raw.len() > crate::MAX_REPLY_BYTES {
        return Err(malformed(&format!(
            "reply over {} bytes",
            crate::MAX_REPLY_BYTES
        )));
    }
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| {
            if raw.is_empty() {
                HttpError::Transport("connection closed before a reply".to_string())
            } else {
                malformed("no end of headers")
            }
        })?;
    let head = std::str::from_utf8(&raw[..end])
        .map_err(|error| malformed(&format!("headers not utf-8 ({error})")))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    if has_bad_header_ctl(status_line) {
        return Err(malformed("control character in status line"));
    }
    let mut parts = status_line.split(' ').filter(|s| !s.is_empty());
    if !matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
        return Err(malformed("not an HTTP/1 status line"));
    }
    let status = parts
        .next()
        .filter(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|c| (100..=599).contains(c))
        .ok_or_else(|| malformed("no status code"))?;
    let mut headers = Vec::new();
    for line in lines {
        if has_bad_header_ctl(line) {
            return Err(malformed("control character in header"));
        }
        let (k, v) = line
            .split_once(':')
            .ok_or_else(|| malformed("malformed header line"))?;
        if !valid_header_name(k) {
            return Err(malformed("invalid header name"));
        }
        if headers.len() >= 128 {
            return Err(malformed("too many response headers"));
        }
        headers.push((
            k.to_string(),
            v.trim_matches(|c| c == ' ' || c == '\t').to_string(),
        ));
    }
    let cl_count = headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .count();
    let te_count = headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("transfer-encoding"))
        .count();
    if cl_count > 1 || te_count > 1 || (te_count > 0 && cl_count > 0) {
        return Err(malformed("ambiguous framing headers"));
    }
    let mut response = Response {
        status,
        headers,
        body: Vec::new(),
    };
    let rest = &raw[end + 4..];
    response.body = if let Some(te) = response.header("transfer-encoding") {
        if !te.eq_ignore_ascii_case("chunked") {
            return Err(malformed("unsupported Transfer-Encoding"));
        }
        dechunk(rest).ok_or_else(|| malformed("bad chunked body"))?
    } else if let Some(cl) = response.header("content-length") {
        if cl.is_empty() || !cl.bytes().all(|b| b.is_ascii_digit()) {
            return Err(malformed("bad Content-Length"));
        }
        let len = cl
            .parse::<usize>()
            .map_err(|error| malformed(&format!("bad Content-Length ({error})")))?;
        if rest.len() < len {
            return Err(malformed("body shorter than Content-Length"));
        }
        rest[..len].to_vec()
    } else {
        rest.to_vec()
    };
    Ok(response)
}

pub fn dechunk(mut rest: &[u8]) -> Option<Vec<u8>> {
    if rest.len() > crate::MAX_REPLY_BYTES {
        return None;
    }
    let mut body = Vec::new();
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&rest[..line_end]).ok()?;
        if has_bad_header_ctl(size_text) {
            return None;
        }
        let hex = size_text
            .split(';')
            .next()?
            .trim_matches(|c| c == ' ' || c == '\t');
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let size = usize::from_str_radix(hex, 16).ok()?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            if rest.starts_with(b"\r\n") {
                return Some(body);
            }
            let trailer_end = rest.windows(4).position(|w| w == b"\r\n\r\n")?;
            let trailers = std::str::from_utf8(&rest[..trailer_end]).ok()?;
            for (count, line) in trailers.split("\r\n").enumerate() {
                if has_bad_header_ctl(line) {
                    return None;
                }
                let (k, _) = line.split_once(':')?;
                if !valid_header_name(k) || count >= 128 {
                    return None;
                }
            }
            return Some(body);
        }
        let needed = size.checked_add(2)?;
        if rest.len() < needed || &rest[size..needed] != b"\r\n" {
            return None;
        }
        if body
            .len()
            .checked_add(size)
            .is_none_or(|n| n > crate::MAX_REPLY_BYTES)
        {
            return None;
        }
        body.extend_from_slice(&rest[..size]);
        rest = &rest[needed..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn director_reply_requires_one_bounded_revision_on_the_actual_response() {
        let revision = |headers: &str| {
            parse_response(format!("HTTP/1.1 200 OK\r\n{headers}\r\n{{}}").as_bytes())
                .unwrap()
                .revision()
                .map(str::to_owned)
        };
        let one = "X-Systemone-Revision: frozen-123\r\n";
        assert_eq!(revision(one).as_deref(), Some("frozen-123"));
        for bad in ["", "a b", "a,b", &"x".repeat(257)] {
            assert_eq!(revision(&format!("X-Systemone-Revision: {bad}\r\n")), None);
        }
        assert_eq!(revision(""), None);
        assert_eq!(revision(&format!("{one}{}", one.to_lowercase())), None);
    }

    #[test]
    fn endpoints_parse_plain_http_only() {
        let ep = Endpoint::parse("http://127.0.0.1:8799/v1/systemone").unwrap();
        assert_eq!(
            (ep.host.as_str(), ep.port, ep.path.as_str()),
            ("127.0.0.1", 8799, "/v1/systemone")
        );
        let ep = Endpoint::parse("http://box-b.local").unwrap();
        assert_eq!((ep.port, ep.path.as_str()), (80, "/"));
        assert!(Endpoint::parse("https://h/v1").is_err());
        assert!(Endpoint::parse("http://h:notaport/").is_err());
        assert!(Endpoint::parse("http:///x").is_err());
    }

    #[test]
    fn a_reply_parses_by_length_by_chunks_and_to_eof() {
        let r = parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}trailing").unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"{}"[..]));
        let r = parse_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!(r.body, b"abcde");
        let r = parse_response(b"HTTP/1.0 429 Too Many\r\nRetry-After: 2\r\n\r\nbusy").unwrap();
        assert_eq!((r.status, r.header("retry-after")), (429, Some("2")));
        assert_eq!(r.body, b"busy");
        assert!(matches!(parse_response(b""), Err(HttpError::Transport(_))));
        assert!(matches!(
            parse_response(b"SSH-2.0-OpenSSH\r\n\r\n"),
            Err(HttpError::Malformed(_))
        ));
    }
}
