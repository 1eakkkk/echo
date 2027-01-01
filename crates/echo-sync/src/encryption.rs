//! 端到端加密位于合并协议与存储渠道之间。存储服务只收到密文和原有的文件元数据。
//! 加密文件另加 .enc，绝不把同名的历史明文当成可信输入，也不删除用户的旧文件。
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::document::is_slot_name;
use crate::store::Credentials;
use crate::webdav::{RemoteFile, RemoteStore, WriteCondition};
use crate::{Result, SyncError};

const MAGIC: &[u8] = b"EchoSync\x01";
const NONCE: usize = 24;
const TAG: usize = 16;
const OVERHEAD: usize = MAGIC.len() + NONCE + TAG;
const PREFIX: &str = "echo1-";
const NEED_KEY: &str = "此目录已有加密同步文件。请开启端到端加密并粘贴原恢复密钥，或另选空目录";
const BAD_KEY: &str = "恢复密钥无效，请粘贴另一台设备生成的完整密钥";
const AUTH_ERROR: &str = "无法验证加密文件。请核对恢复密钥和同步目录，或检查远端文件是否损坏";

/// 由系统随机生成，禁止调试打印或作为设置序列化。展示形式包含 4 字节校验码以发现复制错误。
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey(Zeroizing<[u8; 32]>);

fn random(bytes: &mut [u8]) -> Result<()> {
    OsRng
        .try_fill_bytes(bytes)
        .map_err(|_| SyncError::new("无法获取系统安全随机数"))
}

impl SyncKey {
    pub fn generate() -> Result<Self> {
        let mut key = Zeroizing::new([0u8; 32]);
        random(key.as_mut())?;
        Ok(Self(key))
    }

    pub fn recovery_code(&self) -> Zeroizing<String> {
        let mut bytes = Zeroizing::new([0u8; 36]);
        bytes[..32].copy_from_slice(self.0.as_ref());
        bytes[32..].copy_from_slice(&Sha256::digest(self.0.as_ref())[..4]);
        let mut text = Zeroizing::new(String::with_capacity(PREFIX.len() + 48));
        text.push_str(PREFIX);
        URL_SAFE_NO_PAD.encode_string(bytes.as_ref(), &mut text);
        text
    }

    pub fn parse(code: &str) -> Result<Self> {
        let s = code
            .trim()
            .strip_prefix(PREFIX)
            .filter(|s| s.len() == 48)
            .ok_or_else(|| SyncError::new(BAD_KEY))?;
        let mut bytes = Zeroizing::new([0u8; 36]);
        if URL_SAFE_NO_PAD.decode_slice(s, bytes.as_mut()) != Ok(36)
            || Sha256::digest(&bytes[..32])[..4] != bytes[32..]
        {
            return Err(SyncError::new(BAD_KEY));
        }
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&bytes[..32]);
        Ok(Self(key))
    }

    fn cipher(&self) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.0).into())
    }

    // 文件名绑定用途（快照 / 条件日志 / 具体设备的槽），版本同时参与认证。
    fn aad(name: &str) -> Vec<u8> {
        [MAGIC, name.as_bytes()].concat()
    }

    fn seal(&self, name: &str, plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; NONCE];
        random(&mut nonce)?;
        let mut bytes = Vec::with_capacity(plain.len() + OVERHEAD);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&nonce);
        bytes.extend_from_slice(plain);
        let tag = self
            .cipher()
            .encrypt_in_place_detached(
                XNonce::from_slice(&nonce),
                &Self::aad(name),
                &mut bytes[MAGIC.len() + NONCE..],
            )
            .map_err(|_| SyncError::new("无法加密同步记录"))?;
        bytes.extend_from_slice(&tag);
        Ok(bytes)
    }

    fn open(&self, name: &str, mut bytes: Vec<u8>) -> Result<Vec<u8>> {
        if bytes.len() < OVERHEAD || !bytes.starts_with(MAGIC) {
            return Err(SyncError::new(
                "同步文件版本不兼容或缺少加密标记，已停止同步",
            ));
        }
        let (header, data) = bytes.split_at_mut(MAGIC.len() + NONCE);
        let (body, tag) = data.split_at_mut(data.len() - TAG);
        self.cipher()
            .decrypt_in_place_detached(
                XNonce::from_slice(&header[MAGIC.len()..]),
                &Self::aad(name),
                body,
                chacha20poly1305::Tag::from_slice(tag),
            )
            .map_err(|_| SyncError::new(AUTH_ERROR))?;
        bytes.truncate(bytes.len() - TAG);
        bytes.drain(..MAGIC.len() + NONCE);
        Ok(bytes)
    }
}

/// ETag 与条件写入仍由服务端处理。读回后才对明文做协议级校验。
pub(crate) struct ProtectedStore<'a, R: RemoteStore + ?Sized> {
    inner: &'a R,
    key: Option<&'a SyncKey>,
}

impl<'a, R: RemoteStore + ?Sized> ProtectedStore<'a, R> {
    pub fn new(inner: &'a R, enabled: bool, key: Option<&'a SyncKey>) -> Result<Self> {
        if enabled != key.is_some() {
            return Err(SyncError::new(
                "端到端加密设置与本机密钥不匹配，请重新配置同步",
            ));
        }
        Ok(Self { inner, key })
    }
}

fn wire_limit(limit: usize) -> Result<usize> {
    limit
        .checked_add(OVERHEAD)
        .ok_or_else(|| SyncError::new("同步文件过大"))
}

impl<R: RemoteStore + ?Sized> RemoteStore for ProtectedStore<'_, R> {
    fn prepare(&self) -> Result<()> {
        self.inner.prepare()
    }

    fn list(&self) -> Result<Vec<String>> {
        let names = self.inner.list()?;
        if self.key.is_none()
            && names
                .iter()
                .any(|n| n.strip_suffix(".enc").is_some_and(is_slot_name))
        {
            return Err(SyncError::new(NEED_KEY));
        }
        Ok(names
            .into_iter()
            .filter_map(|name| {
                let logical = if self.key.is_some() {
                    name.strip_suffix(".enc")?
                } else {
                    name.as_str()
                };
                is_slot_name(logical).then(|| logical.to_owned())
            })
            .collect())
    }

    fn read(&self, name: &str, limit: usize) -> Result<RemoteFile> {
        let Some(key) = self.key else {
            if matches!(
                name,
                crate::exchange::JOURNAL_FILE | crate::exchange::PUBLIC_FILE
            ) && self
                .inner
                .exists(&format!("{name}.enc"), wire_limit(limit)?)?
            {
                return Err(SyncError::new(NEED_KEY));
            }
            return self.inner.read(name, limit);
        };
        let max = wire_limit(limit)?;
        let mut file = self.inner.read(&format!("{name}.enc"), max)?;
        if let Some(bytes) = file.bytes.take() {
            if bytes.len() > max {
                return Err(SyncError::new("同步文件过大"));
            }
            file.bytes = Some(key.open(name, bytes)?);
        }
        Ok(file)
    }

    fn write(
        &self,
        name: &str,
        bytes: &[u8],
        condition: WriteCondition<'_>,
        limit: usize,
    ) -> Result<bool> {
        let Some(key) = self.key else {
            return self.inner.write(name, bytes, condition, limit);
        };
        if bytes.len() > limit {
            return Err(SyncError::new("同步文件过大"));
        }
        self.inner.write(
            &format!("{name}.enc"),
            &key.seal(name, bytes)?,
            condition,
            wire_limit(limit)?,
        )
    }

    fn updated_credentials(&self) -> Option<Credentials> {
        self.inner.updated_credentials()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_code_roundtrips_and_detects_typos() {
        let key = SyncKey::generate().unwrap();
        let mut code = key.recovery_code();
        assert!(SyncKey::parse(&format!(" {}\r\n", code.as_str())).unwrap() == key);
        assert!(SyncKey::parse(&code[..code.len() - 1]).is_err());
        let change = if &code[6..7] == "A" { "B" } else { "A" };
        code.replace_range(6..7, change);
        assert!(SyncKey::parse(&code).is_err());
        assert!(SyncKey::parse("my password").is_err());
    }

    #[test]
    fn authenticated_envelope_uses_fresh_nonces_and_checks_name_version_size_and_tag() {
        let key = SyncKey::generate().unwrap();
        let name = "echo-sync.json";
        let plain = br#"{"app":"sensitive.exe"}"#;
        let bytes = key.seal(name, plain).unwrap();
        assert_eq!(bytes.len(), plain.len() + OVERHEAD);
        assert_ne!(bytes, key.seal(name, plain).unwrap());
        assert_eq!(key.open(name, bytes.clone()).unwrap(), plain);
        assert!(
            SyncKey::generate()
                .unwrap()
                .open(name, bytes.clone())
                .is_err()
        );
        assert!(key.open("echo-webdav-state.json", bytes.clone()).is_err());
        for i in [
            0,
            MAGIC.len() - 1,
            MAGIC.len(),
            MAGIC.len() + NONCE,
            bytes.len() - 1,
        ] {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert!(key.open(name, bad).is_err());
        }
        for n in 0..bytes.len() {
            assert!(key.open(name, bytes[..n].to_vec()).is_err());
        }
        assert!(key.open(name, plain.to_vec()).is_err());
    }
}
