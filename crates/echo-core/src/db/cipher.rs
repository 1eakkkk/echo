//! SQLCipher 4。本机密钥独立于同步恢复密钥，交由当前用户的 DPAPI 保管。
//! 在同一文件夹生成和验证新库，最后一次原子替换。库头决定打开方式，
//! 中断时多出来的 .key 不会让旧的明文库打不开，缺失的密钥也不会触发重建。
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rand_core::{OsRng, RngCore};
use rusqlite::{Connection, OpenFlags, ffi, params};
use zeroize::Zeroizing;

use super::{BUSY_TIMEOUT, Db, DbError, Result, SCHEMA_VERSION};
use crate::dpapi;

const CONTEXT: &[u8] = b"Echo.Database.Key.v1";
const HEADER: &[u8; 16] = b"SQLite format 3\0";
const BUSY: DbError = DbError::Protection("数据库正在使用，请关闭其他 Echo 窗口再重试");
const LOCKED: DbError =
    DbError::Protection("无法解锁数据库。请使用原 Windows 账户，确认数据库与配套的 .key 文件完整");
const INVALID: DbError = DbError::Protection("数据库完整性检查失败，未替换原文件");

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn guard_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sidecar(path, ".lock"))?)
}

/// 所有正常打开持共享锁，换库时等先前的查询线程释放。旧库和只读备份无需创建新文件。
pub(super) fn lease(path: &Path, readonly: bool) -> Result<Option<File>> {
    let file = if readonly {
        match File::open(sidecar(path, ".lock")) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    } else {
        guard_file(path)?
    };
    // 解除加密时进程崩溃，可能留下未完成的明文副本。仅在没有任何活动连接时清除。
    if !readonly && sidecar(path, ".converting").is_file() {
        file.try_lock().map_err(|_| BUSY)?;
        clear_stage(&sidecar(path, ".converting"))?;
        file.unlock()?;
    }
    file.try_lock_shared().map_err(|_| BUSY)?;
    if !path.try_exists()? && sidecar(path, ".key").try_exists()? {
        return Err(LOCKED);
    }
    Ok(Some(file))
}

fn exclusive(path: &Path) -> Result<File> {
    let f = guard_file(path)?;
    let start = Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(f),
            Err(std::fs::TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(3) => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(std::fs::TryLockError::WouldBlock) => return Err(BUSY),
            Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

fn needs_key(path: &Path) -> Result<bool> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() == 0 {
        if sidecar(path, ".key").try_exists()? {
            return Err(LOCKED);
        }
        return Ok(false);
    }
    let mut header = [0u8; 16];
    file.read_exact(&mut header)?;
    Ok(&header != HEADER)
}

fn key_text(key: &[u8]) -> Result<Zeroizing<String>> {
    use std::fmt::Write as _;
    if key.len() != 32 {
        return Err(LOCKED);
    }
    // SQLCipher 原始 256 位密钥语法，不把密钥拼进 SQL、日志或命令行。
    let mut text = Zeroizing::new(String::with_capacity(67));
    text.push_str("x'");
    for byte in key {
        let _ = write!(text, "{byte:02x}");
    }
    text.push('\'');
    Ok(text)
}

fn load_key(path: &Path) -> Result<Zeroizing<String>> {
    let file = File::open(sidecar(path, ".key")).map_err(|_| LOCKED)?;
    let mut bytes = Vec::new();
    file.take(16 * 1024).read_to_end(&mut bytes)?;
    let key = dpapi::unprotect(&bytes, CONTEXT).map_err(|_| LOCKED)?;
    key_text(&key)
}

fn new_key(path: &Path) -> Result<Zeroizing<String>> {
    let mut raw = Zeroizing::new([0u8; 32]);
    OsRng
        .try_fill_bytes(raw.as_mut())
        .map_err(|_| DbError::Protection("无法生成数据库密钥"))?;
    let sealed = dpapi::protect(raw.as_ref(), CONTEXT)?;
    let tmp = sidecar(path, ".key.tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(&sealed)?;
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, sidecar(path, ".key"))?;
    // 验证当前账户确实能从磁盘解封密钥，验证通过才导出。
    load_key(path)
}

fn apply_key(conn: &Connection, key: &str) -> Result<()> {
    // SAFETY: 独占本线程上的新连接，未执行任何 SQL。sqlite3_key 在调用期间复制密钥。
    let rc = unsafe { ffi::sqlite3_key(conn.handle(), key.as_ptr().cast(), key.len() as i32) };
    if rc != ffi::SQLITE_OK {
        return Err(LOCKED);
    }
    conn.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
        .map_err(|_| LOCKED)?;
    if !encrypted(conn)? {
        return Err(LOCKED);
    }
    Ok(())
}

pub(super) fn unlock(conn: &Connection, path: &Path) -> Result<()> {
    if needs_key(path)? {
        apply_key(conn, &load_key(path)?)?;
    }
    Ok(())
}

pub(crate) fn encrypted(conn: &Connection) -> Result<bool> {
    let status: String = conn.query_row("PRAGMA cipher_status", [], |r| r.get(0))?;
    Ok(status == "1")
}

fn verify(conn: &Connection) -> Result<()> {
    let check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(INVALID);
    }
    Ok(())
}

/// SQLCipher 的 export 会保留表、触发器和索引。先分离，再用目标密钥独立重开校验。
fn export(conn: &Connection, target: &Path, key: Option<&str>) -> Result<()> {
    let name = target
        .to_str()
        .ok_or(DbError::Protection("数据库目录无效"))?;
    conn.execute(
        "ATTACH DATABASE ?1 AS converted KEY ?2",
        params![name, key.unwrap_or("")],
    )?;
    let copied = conn.query_row("SELECT sqlcipher_export('converted')", [], |_| Ok(()));
    let detached = conn.execute_batch("DETACH DATABASE converted");
    copied?;
    detached?;
    let check = Connection::open_with_flags(target, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if let Some(k) = key {
        apply_key(&check, k)?;
    }
    if needs_key(target)? != key.is_some() || encrypted(&check)? != key.is_some() {
        return Err(INVALID);
    }
    verify(&check)?;
    let mut tables = conn.prepare(
        "SELECT name FROM main.sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'",
    )?;
    for row in tables.query_map([], |r| r.get::<_, String>(0))? {
        let sql = format!("SELECT count(*) FROM \"{}\"", row?.replace('"', "\"\""));
        let count = |c: &Connection| c.query_row(&sql, [], |r| r.get::<_, i64>(0));
        if count(conn)? != count(&check)? {
            return Err(INVALID);
        }
    }
    drop(check);
    OpenOptions::new().write(true).open(target)?.sync_all()?;
    Ok(())
}

/// 导入前的备份用独立密钥，主库以后解除加密也能读回备份。
pub(crate) fn encrypted_backup(conn: &Connection, path: &Path) -> Result<()> {
    let key = new_key(path)?;
    export(conn, path, Some(&key))
}

impl Db {
    /// 从已解锁的实际连接查询状态。不能仅根据配置或密钥文件显示“已加密”。
    pub fn is_encrypted(&self) -> Result<bool> {
        encrypted(&self.conn)
    }

    /// 调用方先暂停后台采集、同步和统计查询。仅处理现有 Echo 库，不创建空库替代丢失的文件。
    pub fn set_encrypted(path: &Path, enable: bool) -> Result<()> {
        let _exclusive = exclusive(path)?;
        let stage = sidecar(path, ".converting");
        clear_stage(&stage)?;
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        unlock(&conn, path)?;
        let db = Db { conn, lease: None };
        if db.schema_version()? != SCHEMA_VERSION {
            return Err(DbError::Protection(
                "请先使用当前版本的 Echo 打开并升级数据库",
            ));
        }
        if db.is_encrypted()? == enable {
            return Ok(());
        }
        let journal: String = db
            .conn
            .query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
        if !journal.eq_ignore_ascii_case("delete") {
            return Err(BUSY);
        }
        verify(&db.conn)?;
        let key = if enable { Some(new_key(path)?) } else { None };
        let result = (|| {
            drop(File::create_new(&stage)?);
            export(&db.conn, &stage, key.as_ref().map(|k| k.as_str()))?;
            drop(db);
            // 只替换一个文件。同卷 rename 失败时原库仍在原位置。
            fs::rename(&stage, path)?;
            Ok(())
        })();
        if result.is_err() {
            clear_stage(&stage)?;
        }
        // 明文库不需保留密钥。解除失败时原库仍靠原密钥打开。
        if (enable && result.is_err()) || (!enable && result.is_ok()) {
            let _ = fs::remove_file(sidecar(path, ".key"));
        }
        result
    }
}

fn clear_stage(path: &Path) -> Result<()> {
    for suffix in ["", "-journal", "-wal", "-shm"] {
        match fs::remove_file(sidecar(path, suffix)) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        let path = std::env::temp_dir()
            .join(format!(
                "echo-cipher-{}-{}",
                std::process::id(),
                OsRng.next_u64()
            ))
            .join("记录.db");
        let db = Db::open(&path).unwrap();
        db.meta_set("sample", "private-content-12345").unwrap();
        db.conn()
            .execute(
                "INSERT INTO shortcut_day VALUES ('2026-12-31','Ctrl+D',16)",
                [],
            )
            .unwrap();
        assert!(!db.is_encrypted().unwrap());
        path
    }

    fn assert_protected(path: &Path) {
        assert!(needs_key(path).unwrap());
        let raw = fs::read(path).unwrap();
        assert!(!raw.windows(15).any(|w| w == b"private-content"));
        let plain = Connection::open(path).unwrap();
        assert!(
            plain
                .query_row("SELECT * FROM meta", [], |_| Ok(()))
                .is_err()
        );
        drop(plain);
        let db = Db::open_readonly(path).unwrap();
        assert!(db.is_encrypted().unwrap());
        assert_eq!(
            db.meta_get("sample").unwrap().as_deref(),
            Some("private-content-12345")
        );
        assert_eq!(db.local_shortcuts("2026-12-31").unwrap(), ["Ctrl+D"]);
    }

    #[test]
    fn sqlcipher_roundtrip_with_reader_wal_and_independent_backup() {
        let path = fixture();
        let dir = path.parent().unwrap();
        Db::set_encrypted(&path, true).unwrap();
        assert_protected(&path);
        let db = Db::open(&path).unwrap();
        db.meta_set("later", "written-under-encryption").unwrap();
        let reader = Db::open_readonly(&path).unwrap();
        assert_eq!(
            reader.meta_get("later").unwrap().as_deref(),
            Some("written-under-encryption")
        );
        assert!(
            !fs::read(sidecar(&path, "-wal"))
                .unwrap()
                .windows(24)
                .any(|w| w == b"written-under-encryption")
        );
        drop(reader);
        let (tx, backup) =
            crate::import::backup_transaction(db.conn(), &dir.join("backups")).unwrap();
        tx.commit().unwrap();
        drop(db);
        assert_protected(&backup);
        Db::set_encrypted(&path, false).unwrap();
        assert!(!sidecar(&path, ".key").exists());
        let db = Db::open_readonly(&path).unwrap();
        assert!(!db.is_encrypted().unwrap());
        assert_eq!(
            db.meta_get("later").unwrap().as_deref(),
            Some("written-under-encryption")
        );
        drop(db);
        assert_protected(&backup);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_missing_wrong_and_damaged_keys_without_overwriting_any_data() {
        let path = fixture();
        let key = sidecar(&path, ".key");
        // 模拟断电时只写完 .key、没替换原库。
        new_key(&path).unwrap();
        assert!(!Db::open_readonly(&path).unwrap().is_encrypted().unwrap());
        Db::set_encrypted(&path, true).unwrap();
        let key_bytes = fs::read(&key).unwrap();
        let stage = sidecar(&path, ".converting");
        fs::write(&stage, b"interrupted decryption").unwrap();
        assert!(Db::open(&path).unwrap().is_encrypted().unwrap());
        assert!(!stage.exists());
        let db_bytes = fs::read(&path).unwrap();
        fs::remove_file(&key).unwrap();
        assert!(Db::open(&path).is_err());
        assert!(Db::open_readonly(&path).is_err());
        fs::write(&key, b"bad key").unwrap();
        assert!(Db::set_encrypted(&path, false).is_err());
        new_key(&path).unwrap();
        assert!(Db::open(&path).is_err());
        assert_eq!(db_bytes, fs::read(&path).unwrap());
        fs::write(&key, &key_bytes).unwrap();
        assert_protected(&path);
        fs::remove_file(&path).unwrap();
        assert!(Db::open(&path).is_err());
        assert!(!path.exists());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn file_leases_exclude_migration_and_windows_can_reopen_after_failure() {
        let path = fixture();
        let guard = exclusive(&path).unwrap();
        assert!(Db::open_readonly(&path).is_err());
        assert!(Db::open(&path).is_err());
        drop(guard);
        let reader = Db::open_readonly(&path).unwrap();
        assert!(guard_file(&path).unwrap().try_lock().is_err());
        drop(reader);
        fs::create_dir(sidecar(&path, ".converting")).unwrap();
        assert!(Db::set_encrypted(&path, true).is_err());
        assert_eq!(
            Db::open(&path)
                .unwrap()
                .meta_get("sample")
                .unwrap()
                .as_deref(),
            Some("private-content-12345")
        );
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
