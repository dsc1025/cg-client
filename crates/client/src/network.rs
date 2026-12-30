use std::io::{Read, Write, ErrorKind};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

pub struct Connection {
    outgoing: SyncSender<Vec<u8>>,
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

const INITIAL_ACCOUNT: &[u8] = b"uCYPWdjs";
const INITIAL_PASSWORD: &[u8] = b"MsItMVhgbWP";

struct Wire {
    account: Vec<u8>,
    password: Vec<u8>,
    tx: [u8; 16],
    rx: [u8; 16],
}

impl Wire {
    fn send(&mut self, stream: &mut TcpStream, mut data: Vec<u8>, auth: bool) -> Result<(), String> {
        if auth { opcode(&mut data, INITIAL_ACCOUNT, INITIAL_PASSWORD, false); }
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
        let raw = std::str::from_utf8(bytes.strip_suffix(b" ").unwrap_or(bytes))
            .map_err(|e| format!("服务器数据不是有效的 UTF-8，字节偏移 {}", e.valid_up_to()))?;
        let mut result = String::new();
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            result.push(if c == '\\' {
                match chars.next() { Some('S') => ' ', Some('n') => '\n', Some('r') => '\r', _ => '\\' }
            } else { c });
        }
        Ok(result)
    }
}

impl Connection {
    pub const LOGIN_LIMITS: [usize; 2] = [31, 15];

    pub fn connect(server: String, user: &str, pass: &str) -> Result<Self, String> {
        fn field(value: &str, limit: usize, name: &str) -> Result<Vec<u8>, String> {
            if value.is_empty() || value.len() > limit || value.chars().any(char::is_whitespace) {
                return Err(format!("{name}需为 1–{limit} 个 UTF-8 字节，不能含空白字符"));
            }
            Ok(value.as_bytes().to_vec())
        }
        let account = field(user, Self::LOGIN_LIMITS[0], "账号")?;
        let password = field(pass, Self::LOGIN_LIMITS[1], "密码")?;
        let escape = |s: &str| s.replace('\\', "\\\\");
        let auth = format!("JFVf {} {} {} 1.0-3.7", escape(user), escape(pass), escape(user));
        Self::start(server, account, password, auth)
    }

    pub fn registration(server: &str, credentials: Option<(&str,&str)>) -> Result<Self,String> {
        let request = match credentials {
            None => "RegisterInfo".to_owned(),
            Some((account,password)) => format!("RegisterAccount {account} {}",password.replace('\\',"\\\\")),
        };
        Self::start(server.to_owned(),INITIAL_ACCOUNT.to_vec(),INITIAL_PASSWORD.to_vec(),request)
    }

    fn start(server: String, account: Vec<u8>, password: Vec<u8>, auth: String) -> Result<Self,String> {
        let mut wire = Wire {
            account, password,
            tx: [0xba,0x42,0x5d,0x13,0x98,0xbf,0x47,0x39,0x85,0x04,0x1a,0x0f,0x5e,0x4c,0x9f,0x25],
            rx: [0xa7,0x8b,0x76,0x1b,0xf9,0x7e,0x95,0x25,0xb8,0xbf,0xb1,0x0f,0x46,0xea,0x39,0x30],
        };
        let (outgoing, commands) = mpsc::sync_channel::<Vec<u8>>(64);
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
                        Ok(line) => wire.send(&mut stream, line, false)?,
                        Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    if let Some(line) = initial.take() {
                        wire.send(&mut stream, line.into_bytes(), true)?;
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
        #[cfg(all(windows, feature = "automation"))]
        if let Some((op,_)) = line.split_once(' ') { crate::automation::packet("send_request", op); }
        self.queue(line.into_bytes())
    }

    pub fn chat(&self, x: i32, y: i32, text: &str) -> Result<(), String> {
        let payload = format!("P|{}", text.replace('\\', "\\y").replace('|', "\\z").replace(',', "\\c"));
        if text.chars().any(char::is_control) {
            return Err("消息不能含控制字符".into());
        }
        if payload.len() > 256 { return Err("消息过长，请分条发送".into()); }
        let field = payload.replace('\\', "\\\\").replace(' ', "\\S");
        let line = format!("uSr {} {} {field} 0 3 0", number(x), number(y));
        self.send(line)
    }

    fn queue(&self, line: Vec<u8>) -> Result<(), String> {
        self.outgoing.try_send(line).map_err(|_| "网络发送队列不可用".into())
    }
}
