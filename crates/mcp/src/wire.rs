//! JSON-RPC wire level: ids, errors, parsing, line framing, outbound queues (mcp-spec.md 3.1 to 3.7).

use parking_lot::{Condvar, Mutex};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{self, Read};
use std::time::{Duration, Instant};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
/// Legacy era only; the modern era uses `INVALID_PARAMS`.
pub const RESOURCE_NOT_FOUND: i64 = -32002;
pub const HEADER_MISMATCH: i64 = -32020;
pub const MISSING_CAPABILITY: i64 = -32021;
pub const UNSUPPORTED_VERSION: i64 = -32022;

/// A request id, echoed with the type and value it came with.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(untagged)]
pub enum Id {
    Int(i64),
    Uint(u64),
    Str(String),
}
impl Id {
    pub fn parse(v: &Value) -> Option<Id> {
        match v {
            Value::String(s) => Some(Id::Str(s.clone())),
            Value::Number(n) => n.as_i64().map(Id::Int).or_else(|| n.as_u64().map(Id::Uint)),
            _ => None,
        }
    }
}
impl From<i64> for Id {
    fn from(n: i64) -> Id {
        Id::Int(n)
    }
}
impl From<&str> for Id {
    fn from(s: &str) -> Id {
        Id::Str(s.into())
    }
}

/// A JSON-RPC error. Returned from a handler it becomes a protocol error; every other error becomes an `isError` result.
#[derive(Clone, Debug, PartialEq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
    pub(crate) http: u16,
}
impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> RpcError {
        RpcError { code, message: message.into(), data: None, http: 0 }
    }
    pub fn params(message: impl Into<String>) -> RpcError {
        RpcError::new(INVALID_PARAMS, message)
    }
    pub fn invalid(message: impl Into<String>) -> RpcError {
        RpcError::new(INVALID_REQUEST, message)
    }
    pub fn internal(message: impl Into<String>) -> RpcError {
        RpcError::new(INTERNAL_ERROR, message)
    }
    /// The client did not declare a capability the request cannot do without; `caps` is a ClientCapabilities object.
    pub fn missing_capability(caps: Value) -> RpcError {
        RpcError::new(MISSING_CAPABILITY, "Missing required client capability").with(json!({ "requiredCapabilities": caps }))
    }
    pub fn with(mut self, data: Value) -> RpcError {
        self.data = Some(data);
        self
    }
    pub(crate) fn no_method(m: &str) -> RpcError {
        RpcError::new(METHOD_NOT_FOUND, format!("Method not found: {m}"))
    }
    pub(crate) fn http(mut self, status: u16) -> RpcError {
        self.http = status;
        self
    }
    pub(crate) fn status(&self, modern: bool) -> u16 {
        match self.code {
            _ if self.http != 0 => self.http,
            PARSE_ERROR | INVALID_REQUEST | HEADER_MISMATCH | MISSING_CAPABILITY | UNSUPPORTED_VERSION => 400,
            METHOD_NOT_FOUND if modern => 404,
            _ => 200,
        }
    }
    pub(crate) fn body(&self) -> Value {
        let mut e = json!({"code": self.code, "message": self.message});
        if let Some(d) = &self.data {
            e["data"] = d.clone();
        }
        e
    }
}
impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}
impl std::error::Error for RpcError {}

// ------------------------------------------------------------------ messages
#[derive(Serialize, Default)]
struct Msg<'a> {
    jsonrpc: V2,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<&'a Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}
#[derive(Default)]
struct V2;
impl Serialize for V2 {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str("2.0")
    }
}
fn line(m: Msg) -> Vec<u8> {
    serde_json::to_vec(&m).expect("JSON values always serialize")
}
pub fn response(id: &Id, result: &Value) -> Vec<u8> {
    line(Msg { id: Some(id), result: Some(result), ..Default::default() })
}
pub fn error(id: Option<&Id>, e: &RpcError) -> Vec<u8> {
    line(Msg { id, error: Some(e.body()), ..Default::default() })
}
pub fn notification(method: &str, params: Option<&Value>) -> Vec<u8> {
    line(Msg { method: Some(method), params, ..Default::default() })
}
pub fn request(id: &Id, method: &str, params: Option<&Value>) -> Vec<u8> {
    line(Msg { id: Some(id), method: Some(method), params, ..Default::default() })
}

/// Parses one message. A string with a lone UTF-16 surrogate escape (JavaScript clients emit them) is repaired instead of failing the call.
pub fn parse(raw: &[u8]) -> Result<Value, RpcError> {
    serde_json::from_slice(raw).or_else(|e| {
        let fixed = repair_surrogates(raw).and_then(|f| serde_json::from_slice(&f).ok());
        fixed.ok_or_else(|| RpcError::new(PARSE_ERROR, format!("Parse error: {e}")))
    })
}
fn repair_surrogates(raw: &[u8]) -> Option<Vec<u8>> {
    let unit = |i: usize| {
        let d = raw.get(i..i + 6)?;
        if &d[..2] != b"\\u" || !d[2..].iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        u16::from_str_radix(std::str::from_utf8(&d[2..]).ok()?, 16).ok()
    };
    let (mut out, mut i, mut hit) = (Vec::with_capacity(raw.len()), 0, false);
    while i < raw.len() {
        let n = match (raw[i], unit(i)) {
            (b'\\', Some(0xd800..=0xdbff)) if matches!(unit(i + 6), Some(0xdc00..=0xdfff)) => 12,
            (b'\\', Some(0xd800..=0xdfff)) => {
                out.extend(b"\\ufffd");
                (i, hit) = (i + 6, true);
                continue;
            }
            (b'\\', _) => 2,
            _ => 1,
        };
        out.extend(&raw[i..(i + n).min(raw.len())]);
        i += n;
    }
    hit.then_some(out)
}

// ------------------------------------------------------------------ line framing
#[derive(Debug, PartialEq)]
pub enum Line<'a> {
    Msg(&'a [u8]),
    /// Longer than the limit. The rest of the line is discarded as it arrives.
    TooLong,
    Eof,
}
/// Splits a byte stream at 0x0A with bounded memory. Skips blank lines, one trailing `\r` and a leading BOM; a last line without newline counts.
pub struct LineReader<R> {
    r: R,
    buf: Vec<u8>,
    pos: usize,
    scan: usize,
    max: usize,
    skip: bool,
    first: bool,
    eof: bool,
}
impl<R: Read> LineReader<R> {
    pub fn new(r: R, max: usize) -> Self {
        LineReader { r, buf: Vec::new(), pos: 0, scan: 0, max, skip: false, first: true, eof: false }
    }
    pub fn next(&mut self) -> io::Result<Line<'_>> {
        let (a, b) = loop {
            let end = match self.buf[self.scan..].iter().position(|b| *b == b'\n') {
                Some(i) => self.scan + i,
                None if self.eof && self.pos < self.buf.len() => self.buf.len(),
                None => {
                    if self.eof {
                        return Ok(Line::Eof);
                    }
                    self.scan = self.buf.len();
                    if self.skip || self.buf.len() - self.pos > self.max {
                        self.clear();
                        if !std::mem::replace(&mut self.skip, true) {
                            return Ok(Line::TooLong);
                        }
                    }
                    self.fill()?;
                    continue;
                }
            };
            let (mut a, mut b) = (self.pos, end);
            self.pos = (end + 1).min(self.buf.len());
            self.scan = self.pos;
            if std::mem::take(&mut self.skip) {
                continue;
            }
            if b - a > self.max {
                return Ok(Line::TooLong);
            }
            if std::mem::take(&mut self.first) && self.buf[a..b].starts_with(b"\xef\xbb\xbf") {
                a += 3;
            }
            if self.buf[a..b].ends_with(b"\r") {
                b -= 1;
            }
            if !self.buf[a..b].trim_ascii().is_empty() {
                break (a, b);
            }
        };
        Ok(Line::Msg(&self.buf[a..b]))
    }
    fn clear(&mut self) {
        self.buf = Vec::new();
        (self.pos, self.scan) = (0, 0);
    }
    fn fill(&mut self) -> io::Result<()> {
        if self.pos == self.buf.len() && self.buf.capacity() > 1 << 20 {
            self.clear();
        }
        self.buf.drain(..self.pos);
        self.scan -= self.pos;
        self.pos = 0;
        let n = self.buf.len();
        self.buf.resize(n + n.clamp(16 << 10, 1 << 20), 0);
        let got = loop {
            match self.r.read(&mut self.buf[n..]) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                r => break r,
            }
        };
        self.buf.truncate(n + *got.as_ref().unwrap_or(&0));
        self.eof = matches!(got, Ok(0));
        got.map(|_| ())
    }
}

// ------------------------------------------------------------------ outbound queue
/// `last` marks a final response and carries its HTTP status.
pub(crate) struct Item {
    pub bytes: Vec<u8>,
    pub last: Option<u16>,
}
pub(crate) enum Take {
    Items(Vec<Item>),
    Timeout,
    Closed,
}
/// Messages waiting for one client. Producers never block, so a slow client cannot hold up workers; its own reader stops instead.
#[derive(Default)]
pub(crate) struct Outbox {
    st: Mutex<OutSt>,
    cv: Condvar,
}
#[derive(Default)]
struct OutSt {
    q: VecDeque<Item>,
    backlog: usize,
    closed: bool,
}
impl Outbox {
    pub fn push(&self, bytes: Vec<u8>, last: Option<u16>) -> bool {
        self.put(bytes, last, usize::MAX)
    }
    /// Queues unless the client is more than `cap` bytes behind.
    pub fn offer(&self, bytes: Vec<u8>, cap: usize) -> bool {
        self.put(bytes, None, cap)
    }
    fn put(&self, bytes: Vec<u8>, last: Option<u16>, cap: usize) -> bool {
        let mut st = self.st.lock();
        if st.closed || st.backlog > cap {
            return false;
        }
        st.backlog += bytes.len();
        st.q.push_back(Item { bytes, last });
        self.cv.notify_all();
        true
    }
    /// All queued messages. The caller reports with `wrote` when they are out.
    pub fn take(&self, timeout: Option<Duration>) -> Take {
        let end = timeout.map(|t| Instant::now() + t);
        let mut st = self.st.lock();
        loop {
            if !st.q.is_empty() {
                return Take::Items(st.q.drain(..).collect());
            }
            if st.closed {
                return Take::Closed;
            }
            match end {
                None => self.cv.wait(&mut st),
                Some(t) => {
                    if self.cv.wait_until(&mut st, t).timed_out() && st.q.is_empty() {
                        return if st.closed { Take::Closed } else { Take::Timeout };
                    }
                }
            }
        }
    }
    pub fn wrote(&self, n: usize) {
        self.st.lock().backlog -= n;
        self.cv.notify_all();
    }
    pub fn backlog(&self) -> usize {
        self.st.lock().backlog
    }
    pub fn is_closed(&self) -> bool {
        self.st.lock().closed
    }
    /// No more messages are accepted; what is queued still goes out.
    pub fn close(&self) {
        self.st.lock().closed = true;
        self.cv.notify_all();
    }
    /// The client is gone: forget what is queued.
    pub fn abandon(&self) {
        let mut st = self.st.lock();
        st.closed = true;
        st.backlog = 0;
        st.q.clear();
        drop(st);
        self.cv.notify_all();
    }
    /// Waits until everything queued has been written.
    pub fn flush(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut st = self.st.lock();
        while st.backlog > 0 {
            if self.cv.wait_until(&mut st, end).timed_out() {
                return st.backlog == 0;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_edge_cases() {
        assert_eq!(parse(br#"{"a":"\ud83d"}"#).unwrap()["a"], "\u{fffd}");
        assert_eq!(parse(br#"{"a":"x\udc00y\ud83d\ude00\\ud83d"}"#).unwrap()["a"], "x\u{fffd}y\u{1f600}\\ud83d");
        assert_eq!(parse(br#"{"\ud800k":"\ud83dz"}"#).unwrap()["\u{fffd}k"], "\u{fffd}z");
        assert_eq!(
            parse("{\"a\":\"\u{2028}\u{2029}\u{feff}e\u{301}\u{5d0}\u{1f600}\"}".as_bytes()).unwrap()["a"],
            "\u{2028}\u{2029}\u{feff}e\u{301}\u{5d0}\u{1f600}"
        );
        assert_eq!(parse(br#"{"a":1,"a":2}"#).unwrap()["a"], 2);
        let bad: [&[u8]; 9] = [
            b"\xff",
            b"{\"a\":\"\xc0\xaf\"}",
            b"{\"a\":\"\x01\"}",
            b"{\"a\":",
            b"garbage",
            b"{} {}",
            b"{\"a\":\"\\ud83",
            b"{\"a\":1e999}",
            b"\"\\u12\"",
        ];
        for b in bad {
            assert_eq!(parse(b).unwrap_err().code, PARSE_ERROR, "{b:?}");
        }
        let nest = |n: usize| [vec![b'['; n], vec![b']'; n]].concat();
        assert!(parse(&nest(127)).is_ok());
        assert_eq!(parse(&nest(129)).unwrap_err().code, PARSE_ERROR);
        assert_eq!(parse(&nest(1_000_000)).unwrap_err().code, PARSE_ERROR);
    }
    #[test]
    fn ids() {
        for s in ["\"abc\"", "0", "-5", "9007199254740993", "\"\"", "18446744073709551615", "-9223372036854775808"] {
            let v: Value = serde_json::from_str(s).unwrap();
            assert_eq!(serde_json::to_string(&Id::parse(&v).unwrap()).unwrap(), s);
        }
        for s in ["null", "1.5", "1.0", "true", "{}", "[]", "1e300"] {
            assert!(Id::parse(&serde_json::from_str(s).unwrap()).is_none(), "{s}");
        }
    }
    /// Feeds a stream in pieces of varying size and returns what the reader makes of it.
    fn lines(data: &[u8], chunk: usize, max: usize) -> Vec<Option<Vec<u8>>> {
        struct Chunks<'a>(&'a [u8], usize);
        impl Read for Chunks<'_> {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                let n = self.1.min(self.0.len()).min(b.len());
                b[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let (mut r, mut out) = (LineReader::new(Chunks(data, chunk), max), vec![]);
        loop {
            match r.next().unwrap() {
                Line::Msg(m) => out.push(Some(m.to_vec())),
                Line::TooLong => out.push(None),
                Line::Eof => return out,
            }
        }
    }
    #[test]
    fn framing() {
        let data = b"\xef\xbb\xbf{\"a\":1}\r\n\n  \r\n  {\"b\":2}\nlast";
        let want: Vec<_> = [&b"{\"a\":1}"[..], b"  {\"b\":2}", b"last"].iter().map(|l| Some(l.to_vec())).collect();
        for chunk in [1, 2, 3, 7, 4096] {
            assert_eq!(lines(data, chunk, 100), want);
        }
        let long = [&vec![b'x'; 5000][..], b"\nok\n", &vec![b'y'; 1000], b"\n", &vec![b'z'; 1001]].concat();
        for chunk in [1, 999, 1000, 1001, 100_000] {
            assert_eq!(lines(&long, chunk, 1000), vec![None, Some(b"ok".to_vec()), Some(vec![b'y'; 1000]), None], "chunk {chunk}");
        }
        assert_eq!(lines(b"", 1, 10), vec![]);
        let mut r = LineReader::new(io::repeat(b'x').take(64 << 20), 1 << 20);
        assert_eq!(r.next().unwrap(), Line::TooLong);
        assert_eq!(r.next().unwrap(), Line::Eof);
        assert!(r.buf.capacity() < 4 << 20, "{}", r.buf.capacity());
    }
    #[test]
    fn outbox() {
        let o = Outbox::default();
        assert!(o.push(vec![1; 10], None) && o.offer(vec![2; 10], 10) && !o.offer(vec![3], 10));
        assert!(matches!(o.take(None), Take::Items(v) if v.len() == 2));
        assert!(!o.flush(Duration::from_millis(5)));
        o.wrote(20);
        assert!(o.flush(Duration::from_millis(5)));
        assert!(matches!(o.take(Some(Duration::from_millis(5))), Take::Timeout));
        o.push(vec![1], Some(200));
        o.close();
        assert!(!o.push(vec![1], None));
        assert!(matches!(o.take(None), Take::Items(v) if v[0].last == Some(200)));
        assert!(matches!(o.take(None), Take::Closed));
    }
}
