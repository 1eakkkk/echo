//! 本机同步状态、DPAPI 凭据、状态文件与跨进程互斥锁。

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::time::Duration;

use crate::encryption::SyncKey;
use echo_core::{dpapi, paths};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use zeroize::Zeroizing;

use crate::SYNC_DIR;
use crate::document::{SyncDocument, is_actor};
use crate::error::{Result, SyncError};
use crate::json::new_id;
use crate::snapshot::Snapshot;

const CREDENTIALS_FILE: &str = "credentials.bin";
const STATE_FILE: &str = "state.json";
const STATUS_FILE: &str = "status.json";
const ENTROPY: &[u8] = b"Echo.Sync.Credentials.V1";
const MAX_CREDENTIALS_BYTES: usize = 128 * 1024;
const STATE_VERSION: u64 = 1;

// ---------------------------------------------------------------- 路径

pub fn sync_dir() -> Result<PathBuf> {
    let dir = paths::data_dir().map_err(|e| SyncError::new(format!("无法定位数据目录：{e}")))?;
    Ok(dir.join(SYNC_DIR))
}

pub fn credentials_path() -> Result<PathBuf> {
    Ok(sync_dir()?.join(CREDENTIALS_FILE))
}

pub fn state_path() -> Result<PathBuf> {
    Ok(sync_dir()?.join(STATE_FILE))
}

pub fn status_path() -> Result<PathBuf> {
    Ok(sync_dir()?.join(STATUS_FILE))
}

pub fn snapshots_dir() -> Result<PathBuf> {
    Ok(sync_dir()?.join("snapshots"))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| SyncError::new(format!("创建同步目录失败：{e}")))?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)
        .map_err(|e| SyncError::new(format!("创建同步文件失败：{e}")))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| SyncError::new(format!("写入同步文件失败：{e}")))?;
    drop(file);
    std::fs::rename(&tmp, path).map_err(|e| SyncError::new(format!("写入同步文件失败：{e}")))?;
    Ok(())
}

// 日志和回滚快照也含有统计，避免在 SQLCipher 旁边放一份可直接读取的副本。
const LOCAL_HEADER: &[u8] = b"Echo.Local.Sync\x01";

pub(crate) fn read_local(path: &Path) -> io::Result<(Zeroizing<Vec<u8>>, bool)> {
    let raw = std::fs::read(path)?;
    match raw.strip_prefix(LOCAL_HEADER) {
        Some(sealed) => Ok((dpapi::unprotect(sealed, LOCAL_HEADER)?, true)),
        None => Ok((Zeroizing::new(raw), false)),
    }
}

pub(crate) fn write_local(path: &Path, bytes: &[u8], protected: bool) -> Result<()> {
    if !protected {
        return write_atomic(path, bytes);
    }
    let payload = dpapi::protect(bytes, LOCAL_HEADER)
        .map_err(|_| SyncError::new("Windows 无法保护本机同步副本"))?;
    write_atomic(path, &[LOCAL_HEADER, &payload].concat())
}

/// 换库前在同一把同步锁下保护已有副本。逐文件原子写入，中断后可继续。
pub fn protect_local_copies() -> Result<()> {
    let state = state_path()?;
    if state
        .try_exists()
        .map_err(|_| SyncError::new("无法访问本机同步日志"))?
    {
        protect_existing(&state)?;
    }
    let dir = snapshots_dir()?;
    for meta in crate::snapshots::list(&dir)? {
        protect_existing(&dir.join(format!("{}.json", meta.id)))?;
    }
    Ok(())
}

fn protect_existing(path: &Path) -> Result<()> {
    let (raw, protected) = read_local(path).map_err(|_| SyncError::new("无法读取本机同步副本"))?;
    if !protected {
        write_local(path, &raw, true)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- DPAPI 凭据

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn protect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi::protect(data, ENTROPY)
        .map_err(|_| SyncError::new("系统安全存储不可用，无法加密同步凭据"))
}

fn unprotect(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    dpapi::unprotect(data, ENTROPY)
        .map_err(|_| SyncError::new("同步凭据无法解密，请重新填写登录信息和恢复密钥"))
}

/// 服务凭据与用户密钥共用一次原子写入。传给网盘、FTP 等适配器的始终只有 Credentials。
pub type Secrets = (Credentials, Option<SyncKey>);

fn encode_credentials(
    settings: &echo_core::config::Sync,
    creds: &Credentials,
    key: Option<&SyncKey>,
) -> Result<Vec<u8>> {
    if settings.end_to_end != key.is_some() {
        return Err(SyncError::new("端到端加密设置与密钥不匹配"));
    }
    let payload = (&settings.profile, settings.target_key(), creds);
    let text = Zeroizing::new(
        if let Some(k) = key {
            // 与旧版三元组区分，旧客户端不能在降级后把加密配置当作明文同步继续使用。
            serde_json::to_vec(&(payload, k.recovery_code().as_str()))
        } else {
            serde_json::to_vec(&payload)
        }
        .map_err(|_| SyncError::new("保存同步凭据失败"))?,
    );
    let encrypted = protect(&text)?;
    if encrypted.len() > MAX_CREDENTIALS_BYTES {
        return Err(SyncError::new("登录凭据过长"));
    }
    Ok(encrypted)
}

fn decode_credentials(settings: &echo_core::config::Sync, bytes: &[u8]) -> Result<Secrets> {
    if bytes.len() > MAX_CREDENTIALS_BYTES {
        return Err(SyncError::new("同步凭据文件损坏"));
    }
    let raw = unprotect(bytes)?;
    let invalid = |_| SyncError::new("登录信息或加密设置已变化，请重新配置同步");
    let ((profile, target, creds), key): ((String, String, Credentials), _) = if settings.end_to_end
    {
        let (payload, text): (_, &str) = serde_json::from_slice(&raw).map_err(invalid)?;
        (payload, Some(SyncKey::parse(text)?))
    } else {
        (serde_json::from_slice(&raw).map_err(invalid)?, None)
    };
    if profile != settings.profile || target != settings.target_key() {
        return Err(SyncError::new("同步目标已变更，请重新输入登录信息"));
    }
    Ok((creds, key))
}

pub fn save_credentials(
    settings: &echo_core::config::Sync,
    creds: &Credentials,
    key: Option<&SyncKey>,
) -> Result<()> {
    write_atomic(
        &credentials_path()?,
        &encode_credentials(settings, creds, key)?,
    )
}

pub(crate) fn credential_backup() -> Result<Option<Vec<u8>>> {
    match std::fs::read(credentials_path()?) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(SyncError::new(format!("读取同步凭据失败：{e}"))),
    }
}

pub(crate) fn restore_credentials(backup: Option<Vec<u8>>) -> Result<()> {
    match backup {
        Some(bytes) => write_atomic(&credentials_path()?, &bytes),
        None => clear_credentials(),
    }
}

pub fn load_credentials(settings: &echo_core::config::Sync) -> Result<Option<Secrets>> {
    if !settings.is_configured() {
        return Ok(None);
    }
    credential_backup()?
        .map(|bytes| decode_credentials(settings, &bytes))
        .transpose()
}

pub fn clear_credentials() -> Result<()> {
    match std::fs::remove_file(credentials_path()?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(SyncError::new(format!("删除同步凭据失败：{e}"))),
    }
}

// ---------------------------------------------------------------- 同步日志状态

#[derive(Debug, Clone, PartialEq)]
pub struct ProfileState {
    pub actor: String,
    pub sequence: u64,
    pub published: String,
    pub document: SyncDocument,
    pub baseline: Snapshot,
    pub last_success: Option<i64>,
    pub upstream_established: bool,
    pub encrypted: bool,
}

impl ProfileState {
    pub fn new(actor: &str) -> Self {
        ProfileState {
            actor: actor.to_owned(),
            sequence: 0,
            published: String::new(),
            document: SyncDocument::new(),
            baseline: Snapshot::default(),
            last_success: None,
            upstream_established: false,
            encrypted: false,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "actor": self.actor,
            "sequence": self.sequence,
            "published": self.published,
            "document": self.document.to_json(),
            "baseline": self.baseline.to_json(),
            "last_success": self.last_success,
            "upstream_established": self.upstream_established,
            "encrypted": self.encrypted,
        })
    }

    fn from_json(raw: &Value) -> Result<Self> {
        let obj = raw
            .as_object()
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))?;
        let actor = obj
            .get("actor")
            .and_then(Value::as_str)
            .filter(|a| is_actor(a))
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))?
            .to_owned();
        let sequence = obj
            .get("sequence")
            .and_then(Value::as_u64)
            .filter(|s| *s <= crate::document::MAX_COUNTER)
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))?;
        let published = obj
            .get("published")
            .and_then(Value::as_str)
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))?
            .to_owned();
        let document = obj
            .get("document")
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))
            .and_then(SyncDocument::from_json)?;
        let baseline = Snapshot::from_json(
            obj.get("baseline")
                .ok_or_else(|| SyncError::new("同步记录状态损坏"))?,
        )?;
        let last_success = match obj.get("last_success") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_i64()
                    .filter(|t| (0..=crate::document::MAX_WALL).contains(t))
                    .ok_or_else(|| SyncError::new("同步记录时间无效"))?,
            ),
        };
        let upstream_established = obj
            .get("upstream_established")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(ProfileState {
            actor,
            sequence,
            published,
            document,
            baseline,
            last_success,
            upstream_established,
            encrypted: obj
                .get("encrypted")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

#[derive(Debug, Clone)]
pub struct StateFile {
    pub device_id: String,
    pub current: String,
    pub profiles: BTreeMap<String, ProfileState>,
}

impl Default for StateFile {
    fn default() -> Self {
        StateFile {
            device_id: new_id(),
            current: String::new(),
            profiles: BTreeMap::new(),
        }
    }
}

impl StateFile {
    pub fn load(path: &Path) -> Result<Self> {
        let text = match read_local(path) {
            Ok((text, _)) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(StateFile::default()),
            Err(e) => return Err(SyncError::new(format!("读取同步状态失败：{e}"))),
        };
        if text.len() > 64 * 1024 * 1024 {
            return Err(SyncError::new("同步记录状态过大"));
        }
        let value: Value =
            serde_json::from_slice(&text).map_err(|_| SyncError::new("同步记录状态损坏"))?;
        let obj = value
            .as_object()
            .ok_or_else(|| SyncError::new("同步记录状态损坏"))?;
        if obj.get("version").and_then(Value::as_u64) != Some(STATE_VERSION) {
            return Err(SyncError::new("同步记录状态版本不兼容"));
        }
        let device_id = obj
            .get("device_id")
            .and_then(Value::as_str)
            .filter(|s| is_actor(s))
            .ok_or_else(|| SyncError::new("同步设备身份无效"))?
            .to_owned();
        let current = obj
            .get("current")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let mut profiles = BTreeMap::new();
        if let Some(map) = obj.get("profiles").and_then(Value::as_object) {
            for (id, raw) in map {
                profiles.insert(id.clone(), ProfileState::from_json(raw)?);
            }
        }
        Ok(StateFile {
            device_id,
            current,
            profiles,
        })
    }

    pub fn save(&self, path: &Path, protected: bool) -> Result<()> {
        let profiles: Map<String, Value> = self
            .profiles
            .iter()
            .map(|(id, state)| (id.clone(), state.to_json()))
            .collect();
        let value = json!({
            "version": STATE_VERSION,
            "device_id": self.device_id,
            "current": self.current,
            "profiles": Value::Object(profiles),
        });
        let text = serde_json::to_string(&value)
            .map_err(|e| SyncError::new(format!("保存同步状态失败：{e}")))?;
        write_local(path, text.as_bytes(), protected)
    }

    /// 取或创建某个 profile（新 profile 的 actor 使用本机稳定设备身份）。
    pub fn profile_mut(&mut self, profile_id: &str) -> &mut ProfileState {
        self.current = profile_id.to_owned();
        self.profiles
            .entry(self.current.clone())
            .or_insert_with(|| ProfileState::new(&self.device_id))
    }
}

// ---------------------------------------------------------------- 状态文件

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncStatus {
    /// `disabled` / `idle` / `syncing` / `ok` / `error`
    pub phase: String,
    pub message: String,
    pub last_success: Option<i64>,
    pub updated_at: i64,
}

impl Default for SyncStatus {
    fn default() -> Self {
        SyncStatus {
            phase: "disabled".into(),
            message: "未启用多端同步".into(),
            last_success: None,
            updated_at: 0,
        }
    }
}

impl SyncStatus {
    pub fn ok(message: impl Into<String>, last_success: i64, now: i64) -> Self {
        SyncStatus {
            phase: "ok".into(),
            message: message.into(),
            last_success: Some(last_success),
            updated_at: now,
        }
    }

    pub fn error(message: impl Into<String>, last_success: Option<i64>, now: i64) -> Self {
        SyncStatus {
            phase: "error".into(),
            message: message.into(),
            last_success,
            updated_at: now,
        }
    }
}

pub fn load_status(path: &Path) -> SyncStatus {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_status(status: &SyncStatus) -> Result<()> {
    write_status_at(&status_path()?, status)
}

/// 写入指定路径的状态文件（测试用独立目录，daemon 用默认路径）。
pub fn write_status_at(path: &Path, status: &SyncStatus) -> Result<()> {
    let text = serde_json::to_string(status)
        .map_err(|e| SyncError::new(format!("保存同步状态失败：{e}")))?;
    write_atomic(path, text.as_bytes())
}

// ---------------------------------------------------------------- 跨进程锁

pub struct SyncLock {
    handle: HANDLE,
}

impl Drop for SyncLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

/// 同一数据目录的同步 / 预览互斥（界面进程和 daemon 后台线程共用）。
pub fn acquire_lock(timeout: Duration) -> Result<SyncLock> {
    let name = wide(&paths::instance_name(r"Local\Echo.Sync"));
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(SyncError::new("无法创建同步互斥锁"));
    }
    let wait = timeout.as_millis().min(u32::MAX as u128) as u32;
    let result = unsafe { WaitForSingleObject(handle, wait) };
    if result == WAIT_OBJECT_0 || result == WAIT_ABANDONED {
        Ok(SyncLock { handle })
    } else if result == WAIT_TIMEOUT {
        unsafe { CloseHandle(handle) };
        Err(SyncError::new("另一个同步任务正在进行，请稍后再试"))
    } else {
        unsafe { CloseHandle(handle) };
        Err(SyncError::new("等待同步任务失败"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SyncDocument;

    #[test]
    fn credentials_roundtrip_with_dpapi() {
        let creds = Credentials {
            username: "alice".into(),
            password: "s3cret-密码".into(),
        };
        let encrypted = protect(serde_json::to_vec(&creds).unwrap().as_slice()).unwrap();
        // DPAPI 输出不是明文
        assert!(!encrypted.windows(5).any(|w| w == b"alice"));
        let plain = unprotect(&encrypted).unwrap();
        let back: Credentials = serde_json::from_slice(&plain).unwrap();
        assert_eq!(back, creds);
        // 篡改后无法解密
        let mut bad = encrypted.clone();
        let last = bad.len() - 1;
        bad[last] ^= 0xff;
        assert!(unprotect(&bad).is_err());
    }

    #[test]
    fn credentials_are_scoped_to_the_saved_target() {
        let mut settings = echo_core::config::Sync {
            endpoint: "https://example.test/a".into(),
            profile: new_id(),
            ..Default::default()
        };
        let creds = Credentials {
            username: "alice".into(),
            password: "a".repeat(2048),
        };
        let encrypted = encode_credentials(&settings, &creds, None).unwrap();
        assert_eq!(decode_credentials(&settings, &encrypted).unwrap().0, creds);
        settings.end_to_end = true;
        assert!(decode_credentials(&settings, &encrypted).is_err());
        assert!(encode_credentials(&settings, &creds, None).is_err());
        let key = SyncKey::generate().unwrap();
        let encrypted = encode_credentials(&settings, &creds, Some(&key)).unwrap();
        let code = key.recovery_code();
        assert!(!encrypted.windows(code.len()).any(|w| w == code.as_bytes()));
        let (login, loaded) = decode_credentials(&settings, &encrypted).unwrap();
        assert_eq!(login, creds);
        assert!(loaded.as_ref() == Some(&key));
        settings.end_to_end = false;
        assert!(decode_credentials(&settings, &encrypted).is_err());
        settings.end_to_end = true;
        settings.endpoint = "https://other.test/a".into();
        assert!(decode_credentials(&settings, &encrypted).is_err());
    }

    #[test]
    fn state_roundtrip_and_profile_defaults() {
        let dir = std::env::temp_dir().join(format!("echo-sync-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.json");
        let mut state = StateFile::load(&path).unwrap();
        let device = state.device_id.clone();
        assert_eq!(device.len(), 32);
        let profile = state.profile_mut("p1");
        assert_eq!(profile.actor, device);
        profile.sequence = 3;
        profile.published = "abc".into();
        profile
            .document
            .change(
                "cfg|appearance.theme",
                Some(json!({"v": "dark"})),
                &device,
                10,
            )
            .unwrap();
        profile
            .baseline
            .values
            .insert("cfg|appearance.theme".into(), json!({"v": "dark"}));
        profile.last_success = Some(123);
        profile.upstream_established = true;
        state.save(&path, false).unwrap();
        assert_eq!(StateFile::load(&path).unwrap().device_id, device);
        protect_existing(&path).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(LOCAL_HEADER));

        let loaded = StateFile::load(&path).unwrap();
        assert_eq!(loaded.device_id, device);
        assert_eq!(loaded.current, "p1");
        let p = loaded.profiles.get("p1").unwrap();
        assert_eq!(p.sequence, 3);
        assert_eq!(p.document.vector[&device], 1);
        assert_eq!(
            p.baseline.values["cfg|appearance.theme"],
            json!({"v": "dark"})
        );
        assert!(p.upstream_established);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_missing_returns_default() {
        let dir = std::env::temp_dir().join(format!("echo-sync-status-{}", std::process::id()));
        let path = dir.join("status.json");
        assert_eq!(load_status(&path), SyncStatus::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn document_helper_is_usable() {
        let mut doc = SyncDocument::new();
        doc.change("k", Some(json!({"v": 1})), &"a".repeat(32), 1)
            .unwrap();
        assert_eq!(doc.vector.values().next(), Some(&1));
    }
}
