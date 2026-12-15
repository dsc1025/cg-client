use std::io::{Read, Write, ErrorKind};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;
use encoding_rs::{BIG5, Encoding, GBK};
use std::borrow::Cow;

fn decode_text<'a>(bytes: &'a [u8], legacy: &'static Encoding) -> Cow<'a, str> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    let alternate = if legacy.name() == BIG5.name() { GBK } else { BIG5 };
    legacy.decode_without_bom_handling_and_without_replacement(bytes)
        .or_else(|| alternate.decode_without_bom_handling_and_without_replacement(bytes))
        .unwrap_or_else(|| legacy.decode_without_bom_handling(bytes).0)
}

pub struct Connection {
    outgoing: SyncSender<String>,
    pub incoming: Receiver<Result<String, String>>,
}

pub fn number(mut n: i32) -> String {
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut text = String::new();
    let negative = n < 0;
    loop {
        text.insert(0, digits[(n % 62).unsigned_abs() as usize] as char);
        n /= 62;
        if n == 0 { break; }
    }
    if negative { text.insert(0, '-'); }
    text
}

pub fn integer(text: &str) -> Option<i32> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || digits.len() > 6 { return None; }
    let mut n = 0i64;
    for c in digits.bytes() {
        let d = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'z' => c - b'a' + 10,
            b'A'..=b'Z' => c - b'A' + 36,
            _ => return None,
        };
        n = n * 62 + i64::from(d);
    }
    i32::try_from(if text.starts_with('-') { -n } else { n }).ok()
}

fn crypt(frame: &mut [u8], key: &[u8; 16], decode: bool) {
    fn word(b: &[u8]) -> u32 { u32::from_le_bytes(b[..4].try_into().unwrap()) }
    fn mix(v: u32, a: u32, b: u32, sum: u32) -> u32 {
        (v << 4).wrapping_add(a) ^ (v >> 5).wrapping_add(b) ^ sum.wrapping_add(v)
    }
    let delta = 0x9e3779b9u32;
    let mut second = word(&key[4..]);
    for block in frame.chunks_exact_mut(8) {
        let mut l = word(block);
        let mut r = word(&block[4..]);
        let previous = l;
        for round in 1..=32 {
            let sum = delta.wrapping_mul(if decode { 33 - round } else { round });
            if decode {
                r = r.wrapping_sub(mix(l, word(&key[8..]), word(&key[12..]), sum));
                l = l.wrapping_sub(mix(r, word(key), second, sum));
            } else {
                l = l.wrapping_add(mix(r, word(key), second, sum));
                r = r.wrapping_add(mix(l, word(&key[8..]), word(&key[12..]), sum));
            }
        }
        second = if decode { previous } else { l };
        block[..4].copy_from_slice(&l.to_le_bytes());
        block[4..].copy_from_slice(&r.to_le_bytes());
    }
}

fn opcode(data: &mut [u8], account: &[u8], password: &[u8], decode: bool) {
    for (i, c) in data.iter_mut().enumerate() {
        if !c.is_ascii_alphabetic() { break; }
        let a = (account[(56 + i) % account.len()] as i8 as usize & 0xbbcc) + i;
        let b = (password[(84 + i) % password.len()] as i8 as usize & 0xcab) + i;
        let shift = match (a + b) % 4 {
            0 => a & b & i,
            1 => (a ^ b) | i,
            2 => a.wrapping_mul(b).wrapping_add(i),
            _ => (a | b) ^ i,
        };
        let step = (shift & 7).min(6) as u8;
        let base = if c.is_ascii_uppercase() { b'A' } else { b'a' };
        *c = base + (*c - base + if (a & 2 == 0) != decode { step } else { 26 - step }) % 26;
    }
}

struct Wire {
    account: Vec<u8>,
    password: Vec<u8>,
    tx: [u8; 16],
    rx: [u8; 16],
}

impl Wire {
    fn send(&mut self, stream: &mut TcpStream, mut data: Vec<u8>, auth: bool) -> Result<(), String> {
        if auth { opcode(&mut data, b"uCYPWdjs", b"MsItMVhgbWP", false); }
        else { opcode(&mut data, &self.account, &self.password, false); }
        data.extend_from_slice(b" \n");
        data.insert(0, 0);
        let used = data.len();
        let size = (used + 9) & !7;
        if size > 0x4000 || (auth && size >= 256) { return Err("数据过长".into()); }
        data.resize(size, 0);
        data[size-2..].copy_from_slice(&(used as u16).to_le_bytes());
        let key = self.tx;
        let n = used.min(16);
        self.tx[..n].copy_from_slice(&data[..n]);
        crypt(&mut data, &key, false);
        stream.write_all(&(size as u16).to_le_bytes()).and_then(|_| stream.write_all(&data))
            .map_err(|e| e.to_string())
    }

    fn decode(&mut self, data: &mut [u8]) -> Result<String, String> {
        crypt(data, &self.rx, true);
        let size = data.len();
        let used = u16::from_le_bytes(data[size-2..].try_into().unwrap()) as usize;
        if used == 0 || used > size - 2 || size - used > 9 || data[used-1] != b'\n' {
            return Err("服务器数据帧无效".into());
        }
        let n = used.min(16);
        self.rx[..n].copy_from_slice(&data[..n]);
        opcode(&mut data[..used], &self.account, &self.password, true);
        let bytes = &data[..used-1];
        let raw = if bytes.starts_with(b"TeD ") {
            decode_text(bytes, BIG5)
        } else if let Some(records) = bytes.strip_prefix(b"nsY ") {
            let mut text = String::from("nsY ");
            for (i, record) in records.split(|b| *b == b'\t').enumerate() {
                if i != 0 { text.push('\t'); }
                let npc = record.starts_with(b"1|")
                    && record.split(|b| *b == b'|').nth(6) == Some(b"0".as_slice());
                let encoding = if npc { BIG5 } else { GBK };
                text.push_str(&decode_text(record, encoding));
            }
            Cow::Owned(text)
        } else {
            decode_text(bytes, GBK)
        };
        let mut result = String::new();
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            result.push(if c == '\\' {
                match chars.next() { Some('S') => ' ', Some('n') => '\n', Some('r') => '\r', _ => '\\' }
            } else { c });
        }
        Ok(result.strip_suffix(' ').unwrap_or(&result).to_owned())
    }
}

impl Connection {
    pub fn connect(server: String, user: &str, pass: &str) -> Result<Self, String> {
        fn field(value: &str, limit: usize, name: &str) -> Result<Vec<u8>, String> {
            let (bytes, _, invalid) = GBK.encode(value);
            if invalid || bytes.is_empty() || bytes.len() > limit || value.chars().any(char::is_whitespace) {
                return Err(format!("{name}需为 1–{limit} 个 GBK 字节，不能含空白或无法编码的字符"));
            }
            Ok(bytes.into_owned())
        }
        let mut wire = Wire {
            account: field(user, 31, "账号")?, password: field(pass, 15, "密码")?,
            tx: [0xba,0x42,0x5d,0x13,0x98,0xbf,0x47,0x39,0x85,0x04,0x1a,0x0f,0x5e,0x4c,0x9f,0x25],
            rx: [0xa7,0x8b,0x76,0x1b,0xf9,0x7e,0x95,0x25,0xb8,0xbf,0xb1,0x0f,0x46,0xea,0x39,0x30],
        };
        let escape = |s: &str| s.replace('\\', "\\\\");
        let auth = format!("JFVf {} {} {} 1.0-3.7", escape(user), escape(pass), escape(user));
        let (outgoing, commands) = mpsc::sync_channel::<String>(64);
        let (events, incoming) = mpsc::sync_channel(256);
        std::thread::Builder::new().name("cg-network".into()).spawn(move || {
            let run = || -> Result<(), String> {
                let mut stream = server.to_socket_addrs().map_err(|e| e.to_string())?
                    .take(4).find_map(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok())
                    .ok_or("无法连接服务器")?;
                stream.set_read_timeout(Some(Duration::from_millis(15))).map_err(|e| e.to_string())?;
                stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
                let _ = stream.set_nodelay(true);
                let mut buffer = Vec::new();
                let mut chunk = [0; 8192];
                let mut initial = Some(auth);
                loop {
                    match commands.try_recv() {
                        Ok(line) => wire.send(&mut stream, line.into_bytes(), false)?,
                        Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    if let Some(line) = initial.take() {
                        wire.send(&mut stream, GBK.encode(&line).0.into_owned(), true)?;
                    }
                    match stream.read(&mut chunk) {
                        Ok(0) => return Err("服务器已断开连接".into()),
                        Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                        Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => continue,
                        Err(e) => return Err(e.to_string()),
                    }
                    while buffer.len() >= 2 {
                        let n = u16::from_le_bytes([buffer[0], buffer[1]]) as usize;
                        if !(8..=0x4000).contains(&n) || n % 8 != 0 { return Err("服务器帧长度错误".into()); }
                        if buffer.len() < n + 2 { break; }
                        let line = wire.decode(&mut buffer[2..n+2])?;
                        if events.send(Ok(line)).is_err() { return Ok(()); }
                        buffer.drain(..n+2);
                    }
                }
            };
            if let Err(e) = run() { let _ = events.send(Err(e)); }
        }).map_err(|e| e.to_string())?;
        Ok(Self { outgoing, incoming })
    }

    pub fn send(&self, line: String) -> Result<(), String> {
        self.outgoing.try_send(line).map_err(|_| "网络发送队列不可用".into())
    }
}
