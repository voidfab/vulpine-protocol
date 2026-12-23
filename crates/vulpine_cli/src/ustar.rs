//! A strict, deterministic ustar reader and writer for tool packs (tool-pack.v1), gzip-wrapped.
//!
//! Hand-written rather than the `tar` crate (not in the workspace's lock) because a pack reader should accept less
//! than tar allows: regular files only (no directories, links, devices, pax or GNU headers), POSIX ustar headers
//! with a valid checksum, relative paths of printable ASCII with no `.`, `..` or empty component, each path once,
//! modes 0644 or 0755 only, and nothing but zero blocks after the end of the archive. The writer writes exactly that:
//! the entries sorted by path, uid and gid 0, no owner names, mtime 0, and a gzip header with mtime 0, so the same
//! files always give the same bytes.

use std::collections::BTreeSet;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;

const BLOCK: usize = 512;
/// The most entries a pack may hold.
pub const MAX_ENTRIES: usize = 20_000;
/// The largest one file may be (an engine's payload included).
pub const MAX_FILE_BYTES: u64 = 4 << 30;
/// Total decompressed byte cap for [`read_all`].
pub const MAX_READ_ALL_BYTES: usize = 64 << 20;
/// The longest path, ustar's prefix (155) plus `/` plus name (100).
pub const MAX_PATH: usize = 256;

/// Why an archive does not read as a pack archive.
#[derive(Debug)]
pub struct TarError(pub String);

impl std::fmt::Display for TarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn bad(message: impl Into<String>) -> TarError {
    TarError(message.into())
}

impl From<io::Error> for TarError {
    fn from(e: io::Error) -> Self {
        // A corrupt gzip stream (a flipped byte, a bad CRC) surfaces as an io error from the decoder.
        bad(format!("the archive does not read: {e}"))
    }
}

/// One regular file of an archive, held in memory (tests and small packs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub mode: u32,
    pub bytes: Vec<u8>,
}

/// A file's header as the reader hands it to the visitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub path: String,
    pub mode: u32,
    pub size: u64,
}

/// Whether `path` is a path a pack may carry: relative, `/`-separated, printable ASCII without spaces or `\`, no
/// empty, `.` or `..` component, at most [`MAX_PATH`] bytes.
pub fn path_is_safe(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH
        && path.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
        && path
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

fn octal(field: &[u8]) -> Result<u64, TarError> {
    let text: String = field
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| b as char)
        .collect();
    let text = text.trim_matches(' ');
    if text.is_empty() || !text.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return Err(bad("a header field is not octal"));
    }
    u64::from_str_radix(text, 8).map_err(|error| bad(format!("a header field overflows ({error})")))
}

fn cstr(field: &[u8]) -> Result<&str, TarError> {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    if field[end..].iter().any(|&b| b != 0) {
        return Err(bad("a header name has bytes after its end"));
    }
    std::str::from_utf8(&field[..end])
        .map_err(|error| bad(format!("a header name is not text ({error})")))
}

fn checksum(header: &[u8; BLOCK]) -> u64 {
    header
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u64::from(b)
            }
        })
        .sum()
}

fn parse_header(block: &[u8; BLOCK]) -> Result<Header, TarError> {
    if &block[257..263] != b"ustar\0" || &block[263..265] != b"00" {
        return Err(bad("an entry is not a POSIX ustar header"));
    }
    if octal(&block[148..156])? != checksum(block) {
        return Err(bad("a header's checksum does not match"));
    }
    match block[156] {
        b'0' | 0 => {}
        other => {
            return Err(bad(format!(
                "an entry is not a regular file (type {:?})",
                other as char
            )))
        }
    }
    let name = cstr(&block[0..100])?;
    let prefix = cstr(&block[345..500])?;
    let path = if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    };
    if !path_is_safe(&path) {
        return Err(bad(format!("an entry's path is not safe: {path:?}")));
    }
    let mode = u32::try_from(octal(&block[100..108])?)
        .map_err(|error| bad(format!("a mode overflows ({error})")))?;
    if mode != 0o644 && mode != 0o755 {
        return Err(bad(format!(
            "{path} has mode {mode:o}; a pack holds 644 or 755 only"
        )));
    }
    let size = octal(&block[124..136])?;
    if size > MAX_FILE_BYTES {
        return Err(bad(format!("{path} is larger than a pack file may be")));
    }
    Ok(Header { path, mode, size })
}

/// A reader over one entry's body, at most `left` bytes.
struct Body<'a, R: Read> {
    inner: &'a mut R,
    left: u64,
}

impl<R: Read> Read for Body<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let cap = usize::try_from(self.left.min(buf.len() as u64)).unwrap_or(buf.len());
        let n = self.inner.read(&mut buf[..cap])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the archive ends inside a file",
            ));
        }
        self.left -= n as u64;
        Ok(n)
    }
}

fn read_block<R: Read>(r: &mut R, block: &mut [u8; BLOCK]) -> Result<bool, TarError> {
    let mut filled = 0;
    while filled < BLOCK {
        let n = r.read(&mut block[filled..])?;
        if n == 0 {
            return if filled == 0 {
                Ok(false)
            } else {
                Err(bad("the archive ends inside a block"))
            };
        }
        filled += n;
    }
    Ok(true)
}

/// Stream a gzip-wrapped ustar archive: `visit` is called once per file with its header and a reader over its body
/// (what it leaves unread is drained). Refuses everything the module docs list.
pub fn walk<R: Read>(
    archive: R,
    mut visit: impl FnMut(&Header, &mut dyn Read) -> Result<(), TarError>,
) -> Result<(), TarError> {
    let mut r = GzDecoder::new(archive);
    let mut seen = BTreeSet::new();
    let mut block = [0u8; BLOCK];
    loop {
        if !read_block(&mut r, &mut block)? {
            return Err(bad("the archive has no end-of-archive marker"));
        }
        if block.iter().all(|&b| b == 0) {
            break;
        }
        let header = parse_header(&block)?;
        if !seen.insert(header.path.clone()) {
            return Err(bad(format!("{} is in the archive twice", header.path)));
        }
        if seen.len() > MAX_ENTRIES {
            return Err(bad("the archive holds too many files"));
        }
        let mut body = Body {
            inner: &mut r,
            left: header.size,
        };
        visit(&header, &mut body)?;
        io::copy(&mut body, &mut io::sink())?;
        let pad = (BLOCK as u64 - header.size % BLOCK as u64) % BLOCK as u64;
        let mut padding = [0u8; BLOCK];
        let pad_slice = &mut padding[..pad as usize];
        r.read_exact(pad_slice)?;
        if pad_slice.iter().any(|&b| b != 0) {
            return Err(bad("a file's padding is not zero"));
        }
    }
    // The second zero block, then only zeros to the end (the read to EOF also checks the gzip CRC).
    if !read_block(&mut r, &mut block)? || block.iter().any(|&b| b != 0) {
        return Err(bad("the end-of-archive marker is not two zero blocks"));
    }
    let mut rest = Vec::new();
    r.take((1 << 20) + 1).read_to_end(&mut rest)?;
    if rest.len() > (1 << 20) {
        return Err(bad("too much trailing padding after end-of-archive marker"));
    }
    if rest.iter().any(|&b| b != 0) {
        return Err(bad("bytes follow the end-of-archive marker"));
    }
    Ok(())
}

/// Read every file of an archive into memory (tests, small packs).
pub fn read_all(path: &Path) -> Result<Vec<Entry>, TarError> {
    let file = BufReader::new(crate::safe_io::open_regular(path, false)?);
    let mut out = Vec::new();
    let mut total: usize = 0;
    walk(file, |h, body| {
        let rem = MAX_READ_ALL_BYTES.saturating_sub(total);
        if h.size > rem as u64 {
            return Err(bad("the archive exceeds the in-memory size limit"));
        }
        let mut bytes = Vec::new();
        body.take((rem as u64).saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() > rem {
            return Err(bad("the archive exceeds the in-memory size limit"));
        }
        total = total.saturating_add(bytes.len());
        out.push(Entry {
            path: h.path.clone(),
            mode: h.mode,
            bytes,
        });
        Ok(())
    })?;
    Ok(out)
}

fn put_octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let text = format!("{value:0digits$o}");
    field[..digits].copy_from_slice(text.as_bytes());
    field[digits] = 0;
}

fn split_path(path: &str) -> Result<(&str, &str), TarError> {
    if path.len() <= 100 {
        return Ok(("", path));
    }
    // The last `/` that leaves a name of at most 100 bytes and a prefix of at most 155.
    path.match_indices('/')
        .map(|(i, _)| (&path[..i], &path[i + 1..]))
        .find(|(prefix, name)| prefix.len() <= 155 && name.len() <= 100 && !name.is_empty())
        .ok_or_else(|| bad(format!("{path} is too long for a ustar header")))
}

fn header_block(path: &str, mode: u32, size: u64) -> Result<[u8; BLOCK], TarError> {
    if !path_is_safe(path) {
        return Err(bad(format!("{path:?} is not a safe pack path")));
    }
    if mode != 0o644 && mode != 0o755 {
        return Err(bad(format!(
            "{path} has mode {mode:o}; a pack holds 644 or 755 only"
        )));
    }
    if size > MAX_FILE_BYTES {
        return Err(bad(format!("{path} is larger than a pack file may be")));
    }
    let (prefix, name) = split_path(path)?;
    let mut h = [0u8; BLOCK];
    h[..name.len()].copy_from_slice(name.as_bytes());
    put_octal(&mut h[100..108], u64::from(mode));
    put_octal(&mut h[108..116], 0);
    put_octal(&mut h[116..124], 0);
    put_octal(&mut h[124..136], size);
    put_octal(&mut h[136..148], 0);
    h[156] = b'0';
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    put_octal(&mut h[329..337], 0);
    put_octal(&mut h[337..345], 0);
    h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    let sum = checksum(&h);
    h[148..154].copy_from_slice(format!("{sum:06o}").as_bytes());
    h[154] = 0;
    h[155] = b' ';
    Ok(h)
}

/// A file to write: its archive path, mode, size and a reader over exactly `size` bytes.
pub struct Source<'a> {
    pub path: String,
    pub mode: u32,
    pub size: u64,
    pub body: Box<dyn Read + 'a>,
}

/// Write a gzip-wrapped ustar archive of `files`, sorted by path (the caller's order is ignored). A path given twice
/// is refused.
pub fn write<W: Write>(out: W, mut files: Vec<Source<'_>>) -> Result<W, TarError> {
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if files.windows(2).any(|w| w[0].path == w[1].path) {
        return Err(bad("a path is given twice"));
    }
    if files.len() > MAX_ENTRIES {
        return Err(bad("too many files for one pack"));
    }
    let mut gz = GzEncoder::new(out, Compression::best());
    for mut f in files {
        gz.write_all(&header_block(&f.path, f.mode, f.size)?)?;
        let copied = io::copy(&mut (&mut f.body).take(f.size), &mut gz)?;
        if copied != f.size {
            return Err(bad(format!("{} changed size while it was packed", f.path)));
        }
        let pad = (BLOCK as u64 - f.size % BLOCK as u64) % BLOCK as u64;
        let zeros = [0u8; BLOCK];
        gz.write_all(&zeros[..pad as usize])?;
    }
    gz.write_all(&[0u8; BLOCK * 2])?;
    Ok(gz.finish()?)
}

/// Write in-memory entries to a file (tests).
pub fn write_all(path: &Path, entries: &[Entry]) -> Result<(), TarError> {
    let files = entries
        .iter()
        .map(|e| Source {
            path: e.path.clone(),
            mode: e.mode,
            size: e.bytes.len() as u64,
            body: Box::new(e.bytes.as_slice()),
        })
        .collect();
    let file = crate::safe_io::open_write_nofollow(path, false, false, 0o644)?;
    let out = write(BufWriter::new(file), files)?;
    out.into_inner()
        .map_err(|e| bad(format!("the archive cannot be written: {e}")))?
        .sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, bytes: &[u8]) -> Entry {
        Entry {
            path: path.into(),
            mode: 0o644,
            bytes: bytes.to_vec(),
        }
    }

    fn roundtrip(entries: &[Entry]) -> Result<Vec<Entry>, TarError> {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.tar.gz");
        write_all(&p, entries)?;
        read_all(&p)
    }

    #[test]
    fn ustar_roundtrips_sorted_with_long_paths() {
        let long = format!("golden/{}/case.json", "d".repeat(120));
        let got = roundtrip(&[
            entry("tool.toml", b"x"),
            entry(&long, &[7u8; 1500]),
            entry("LICENSE", b""),
        ])
        .unwrap();
        let paths: Vec<&str> = got.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["LICENSE", long.as_str(), "tool.toml"]);
        assert_eq!(got[1].bytes.len(), 1500);
    }

    #[test]
    fn ustar_refuses_unsafe_paths_modes_and_dupes() {
        for p in [
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "./a",
            "a b",
            "a\\b",
            "",
        ] {
            assert!(!path_is_safe(p), "{p}");
        }
        assert!(roundtrip(&[entry("../evil", b"x")]).is_err());
        let mut setuid = entry("bin/x", b"x");
        setuid.mode = 0o4755;
        assert!(roundtrip(&[setuid]).is_err());
        assert!(roundtrip(&[entry("a", b"1"), entry("a", b"2")]).is_err());
    }

    /// A gzip-wrapped archive with one hand-made header, to show the reader's refusals of what the writer never
    /// writes. `resum` recomputes the checksum after the mutation.
    fn raw(mutate: impl FnOnce(&mut [u8; BLOCK]), resum: bool) -> Vec<u8> {
        let mut h = header_block("bin/x", 0o755, 1).unwrap();
        mutate(&mut h);
        if resum {
            let sum = checksum(&h);
            h[148..154].copy_from_slice(format!("{sum:06o}").as_bytes());
        }
        let mut tar = h.to_vec();
        tar.push(b'x');
        tar.resize(BLOCK * 4, 0);
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn ustar_refuses_links_and_foreign_headers() {
        let none = |_: &Header, _: &mut dyn Read| Ok(());
        assert!(walk(raw(|_| {}, true).as_slice(), none).is_ok());
        let symlink = raw(|h| h[156] = b'2', true);
        let err = walk(symlink.as_slice(), none).unwrap_err();
        assert!(err.0.contains("not a regular file"), "{err}");
        let pax = raw(|h| h[156] = b'x', true);
        assert!(walk(pax.as_slice(), none).is_err());
        let gnu = raw(|h| h[257..265].copy_from_slice(b"ustar  \0"), true);
        assert!(walk(gnu.as_slice(), none).is_err());
        let wrong_sum = raw(|h| h[0] = b'c', false);
        let err = walk(wrong_sum.as_slice(), none).unwrap_err();
        assert!(err.0.contains("checksum"), "{err}");
    }

    #[test]
    fn ustar_refuses_symlinks_on_read_and_write() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real.tar.gz");
        write_all(&real, &[entry("a", b"ok")]).unwrap();
        let link = tmp.path().join("link.tar.gz");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(read_all(&link).is_err());
        assert!(write_all(&link, &[entry("a", b"evil")]).is_err());
        assert_eq!(read_all(&real).unwrap()[0].bytes, b"ok");
    }
}
