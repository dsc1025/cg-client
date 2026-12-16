use std::{collections::BTreeMap, fs, io, path::PathBuf};

type Records = BTreeMap<String, Vec<String>>;

fn path() -> io::Result<PathBuf> {
    let root = std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" })
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(root).join("cg-client").join("accounts.toml"))
}

fn read() -> io::Result<Records> {
    match fs::read_to_string(path()?) {
        Ok(data) => toml::from_str(&data).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Records::new()),
        Err(e) => Err(e),
    }
}

pub(super) fn last(server: &str) -> io::Result<Option<String>> {
    Ok(read()?.remove(server).and_then(|names| names.into_iter().next()))
}

pub(super) fn save(server: &str, name: &str) -> io::Result<()> {
    let mut records = read()?;
    records.insert(server.to_owned(),vec![name.to_owned()]);
    let path = path()?;
    if let Some(dir) = path.parent() { fs::create_dir_all(dir)?; }
    fs::write(path,toml::to_string(&records).map_err(io::Error::other)?)
}

#[cfg(not(windows))]
pub(super) mod password {
    use std::io;
    pub fn get(_: &str, _: &str) -> io::Result<Option<String>> { Ok(None) }
    pub fn set(_: &str, _: &str, value: Option<&str>) -> io::Result<()> {
        if value.is_some() { Err(io::ErrorKind::Unsupported.into()) } else { Ok(()) }
    }
}

#[cfg(windows)]
pub(super) mod password {
    use std::{ffi::c_void, io, ptr};

    const GENERIC: u32 = 1;
    const LOCAL_MACHINE: u32 = 2;
    const NOT_FOUND: i32 = 1168;

    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target: *mut u16,
        comment: *mut u16,
        written: [u32;2],
        size: u32,
        blob: *mut u8,
        persist: u32,
        count: u32,
        attributes: *mut c_void,
        alias: *mut u16,
        user: *mut u16,
    }

    #[link(name = "Advapi32")]
    unsafe extern "system" {
        fn CredReadW(target: *const u16, kind: u32, flags: u32, result: *mut *mut Credential) -> i32;
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn target(server: &str, name: &str) -> Vec<u16> {
        let mut key = String::from("cg-client/");
        for field in [server,name] {
            for byte in field.bytes() { key.push_str(&format!("{byte:02x}")); }
            key.push('/');
        }
        key.encode_utf16().chain([0]).collect()
    }

    pub fn get(server: &str, name: &str) -> io::Result<Option<String>> {
        let key = target(server,name);
        let mut raw = ptr::null_mut();
        if unsafe { CredReadW(key.as_ptr(),GENERIC,0,&mut raw) } == 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(NOT_FOUND) { Ok(None) } else { Err(e) };
        }
        // CredReadW owns the blob until CredFree. Copy only a valid UTF-8 password.
        unsafe {
            let c = &*raw;
            let value = if c.blob.is_null() || c.size == 0 {
                None
            } else {
                std::str::from_utf8(std::slice::from_raw_parts(c.blob,c.size as usize))
                    .ok().map(str::to_owned)
            };
            CredFree(raw.cast());
            value.map(Some).ok_or_else(|| io::ErrorKind::InvalidData.into())
        }
    }

    pub fn set(server: &str, name: &str, value: Option<&str>) -> io::Result<()> {
        let mut key = target(server,name);
        let Some(pass) = value else {
            if unsafe { CredDeleteW(key.as_ptr(),GENERIC,0) } == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(NOT_FOUND) { return Err(e); }
            }
            return Ok(());
        };
        let mut user: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let c = Credential {
            flags: 0, kind: GENERIC, target: key.as_mut_ptr(), comment: ptr::null_mut(),
            written: [0;2], size: pass.len() as u32, blob: pass.as_ptr().cast_mut(),
            persist: LOCAL_MACHINE, count: 0, attributes: ptr::null_mut(),
            alias: ptr::null_mut(), user: user.as_mut_ptr(),
        };
        if unsafe { CredWriteW(&c,0) } == 0 { return Err(io::Error::last_os_error()); }
        Ok(())
    }
}
