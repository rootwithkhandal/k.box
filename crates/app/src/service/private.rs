//! The mail store's folder and files are the owner's only: the folder 0700, the SQLite files
//! 0600, whatever the umask. A store from an older k.box, made with the default umask, is
//! made private at the next start.
//!
//! The files are made (or changed) before SQLite opens them, and not with a narrow umask around
//! the open: the umask is the whole process's, and other threads make files at the same time
//! (the store opens on a worker while the window starts). SQLite gives a database's `-wal`,
//! `-shm` and `-journal` files the mode of the database file, so a 0600 database makes them
//! 0600 too; the ones an older run left are changed here as well.

use std::io;
use std::path::Path;

/// The files SQLite keeps beside a database.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// Makes `dir` (and the folders above it) when it is not there, and makes `dir` private.
pub(crate) fn private_folder(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    restrict(dir, 0o700)
}

/// Makes the database `path` an empty private file when it is not there, and makes it and the
/// files SQLite keeps beside it private.
pub(super) fn private_database(path: &Path) -> io::Result<()> {
    create_private(path)?;
    restrict(path, 0o600)?;
    for suffix in COMPANIONS {
        let mut companion = path.as_os_str().to_owned();
        companion.push(suffix);
        match restrict(Path::new(&companion), 0o600) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            other => other?,
        }
    }
    Ok(())
}

#[cfg(windows)]
fn create_private(path: &Path) -> io::Result<()> {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        other => {
            other.map(drop)?;
            restrict(path, 0o600)
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn create_private(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Takes the group's and others' access away; a link is never followed. A file system that
/// refuses the change (exFAT, some network mounts, a folder of another user) only gets a
/// warning: the store still opens there, as it did before.
#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || meta.permissions().mode() & 0o777 == mode {
        return Ok(());
    }
    if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)) {
        log::warn!("the mail store is not made private: {e}");
    }
    Ok(())
}

#[cfg(windows)]
fn restrict(path: &Path, _mode: u32) -> io::Result<()> {
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        SE_FILE_OBJECT, SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: current process pseudo-handle and output token handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        log::warn!("the mail store is not made private: token open failed");
        return Ok(());
    }
    let mut needed = 0u32;
    // SAFETY: size query on valid token handle.
    unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed) };
    let mut buf = vec![0u8; needed as usize];
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    };
    unsafe { windows_sys::Win32::Foundation::CloseHandle(token) };
    if ok == 0 {
        log::warn!("the mail store is not made private: token user query failed");
        return Ok(());
    }
    // SAFETY: `buf` contains initialized `TOKEN_USER` filled by `GetTokenInformation`.
    let sid = unsafe { (*(buf.as_ptr().cast::<TOKEN_USER>())).User.Sid };
    let mut sid_wide: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` points into `buf` and remains valid for this call.
    if unsafe { ConvertSidToStringSidW(sid, &mut sid_wide) } == 0 || sid_wide.is_null() {
        log::warn!("the mail store is not made private: sid string conversion failed");
        return Ok(());
    }
    let sid_str = unsafe {
        let mut len = 0usize;
        while *sid_wide.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_wide, len));
        LocalFree(sid_wide.cast());
        s
    };
    let sddl: Vec<u16> = format!("D:P(A;OICI;FA;;;{sid_str})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: NUL-terminated SDDL string.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    } == 0
    {
        log::warn!("the mail store is not made private: SDDL parse failed");
        return Ok(());
    }
    let mut present = 0i32;
    let mut defaulted = 0i32;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: `sd` is valid from ConvertStringSecurityDescriptorToSecurityDescriptorW.
    if unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) } != 0
        && present != 0
    {
        let mut target: Vec<u16> = path
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();
        let status = unsafe {
            SetNamedSecurityInfoW(
                target.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            )
        };
        if status != ERROR_SUCCESS {
            log::warn!("the mail store is not made private: error {status}");
        }
    }
    // SAFETY: `sd` allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
    unsafe { LocalFree(sd.cast()) };
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn restrict(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kbox-private-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_new_store_is_private() {
        let root = scratch("new");
        let data = root.join("data");
        private_folder(&data).unwrap();
        let db = data.join("mail.sqlite");
        private_database(&db).unwrap();
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&db), 0o600);
        assert_eq!(std::fs::metadata(&db).unwrap().len(), 0);
        // SQLite opens the empty file as a new database, and its companions follow its mode.
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.pragma_update(None, "journal_mode", "wal").unwrap();
        conn.execute_batch("create table t (x); insert into t values (1);")
            .unwrap();
        for suffix in ["-wal", "-shm"] {
            let companion = data.join(format!("mail.sqlite{suffix}"));
            assert_eq!(mode(&companion), 0o600, "{suffix}");
        }
        drop(conn);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_open_store_from_an_older_run_is_made_private() {
        let root = scratch("old");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        let db = root.join("queue.sqlite");
        for name in ["queue.sqlite", "queue.sqlite-wal", "queue.sqlite-shm"] {
            let file = root.join(name);
            std::fs::write(&file, b"kept").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        private_folder(&root).unwrap();
        private_database(&db).unwrap();
        assert_eq!(mode(&root), 0o700);
        for name in ["queue.sqlite", "queue.sqlite-wal", "queue.sqlite-shm"] {
            assert_eq!(mode(&root.join(name)), 0o600, "{name}");
        }
        // Nothing in an existing database changes.
        assert_eq!(std::fs::read(&db).unwrap(), b"kept");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_link_is_not_followed() {
        let root = scratch("link");
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("elsewhere");
        std::fs::write(&target, b"").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&target, root.join("mail.sqlite-wal")).unwrap();
        private_database(&root.join("mail.sqlite")).unwrap();
        assert_eq!(mode(&target), 0o644);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
