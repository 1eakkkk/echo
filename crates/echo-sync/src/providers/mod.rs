//! 存储渠道适配：WebDAV 两模式 + 云盘（阿里 / 夸克 / 天翼 / 移动 / 微云）+ FTP / FTPS / SMB。
//!
//! `RemoteStore` 只负责“按文件名读写一个目录里的快照”，合并语义统一由
//! [`crate::exchange`] 提供；每个渠道内部负责认证、令牌刷新、目录解析与覆盖策略。

pub mod ali;
pub mod ftp;
pub mod mobile139;
pub mod quark;
pub mod smb;
pub mod tianyi;
pub mod weiyun;

use echo_core::config::{Sync as SyncSettings, SyncProvider};

use crate::error::{Result, SyncError};
use crate::store::Credentials;
use crate::webdav::{RemoteStore, WebDavClient};

/// 按渠道创建设置对应的远端存储。
pub fn create_store(settings: &SyncSettings, creds: &Credentials) -> Result<Box<dyn RemoteStore>> {
    match settings.provider {
        SyncProvider::WebDav | SyncProvider::WebDavCompat => Ok(Box::new(WebDavClient::new(
            &settings.endpoint,
            &creds.username,
            &creds.password,
            settings.allow_insecure_tls,
            settings.provider == SyncProvider::WebDavCompat,
        )?)),
        SyncProvider::Ali => Ok(Box::new(ali::AliStore::new(settings, creds)?)),
        SyncProvider::Quark => Ok(Box::new(quark::QuarkStore::new(settings, creds)?)),
        SyncProvider::Tianyi => Ok(Box::new(tianyi::TianyiStore::new(settings, creds)?)),
        SyncProvider::Mobile139 => Ok(Box::new(mobile139::MobileStore::new(settings, creds)?)),
        SyncProvider::Weiyun => Ok(Box::new(weiyun::WeiyunStore::new(settings, creds)?)),
        SyncProvider::Ftp | SyncProvider::Ftps => {
            Ok(Box::new(ftp::FtpStore::new(settings, creds)?))
        }
        SyncProvider::Smb => Ok(Box::new(smb::SmbStore::new(settings, creds)?)),
    }
}

/// 云盘同步目录名：空时使用默认目录名。
pub(crate) fn sync_folder(settings: &SyncSettings) -> String {
    let name = settings.directory.trim();
    if name.is_empty() {
        "Echo-云同步".to_owned()
    } else {
        name.trim_matches('/').to_owned()
    }
}

pub(crate) fn require_slot_name(name: &str) -> Result<()> {
    if crate::document::is_remote_slot_name(name) {
        Ok(())
    } else {
        Err(SyncError::new("同步文件名无效"))
    }
}

pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>> {
    use base64::prelude::*;
    BASE64_STANDARD
        .decode(input)
        .map_err(|_| SyncError::new("Base64 数据无效"))
}

pub(crate) fn base64_encode(input: &[u8]) -> String {
    use base64::prelude::*;
    BASE64_STANDARD.encode(input)
}

pub(crate) fn bytes(text: &str) -> Vec<u8> {
    text.bytes().collect()
}

pub(crate) fn sha256_text(text: &str) -> String {
    crate::json::sha256_hex(&bytes(text))
}

pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub(crate) fn md5_bytes(input: &[u8]) -> Vec<u8> {
    use md5::Digest as _;
    md5::Md5::digest(input).to_vec()
}

pub(crate) fn md5_hex(input: &[u8]) -> String {
    hex_lower(&md5_bytes(input))
}

pub(crate) fn sha1_hex(input: &[u8]) -> String {
    use sha1::Digest as _;
    let digest = sha1::Sha1::digest(input);
    hex_lower(&digest)
}

pub(crate) fn hmac_sha1(key: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::Mac as _;
    let mut mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(key).expect("HMAC any key size");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// AES-128-ECB + PKCS#5 padding（只用于天翼上传参数加密）。
pub(crate) fn aes128_ecb_encrypt(key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    use aes::cipher::{BlockEncrypt, KeyInit};
    let cipher = aes::Aes128::new(key.into());
    let mut data = plain.to_vec();
    let pad = 16 - (data.len() % 16);
    data.extend(std::iter::repeat_n(pad as u8, pad));
    for chunk in data.chunks_exact_mut(16) {
        let block = aes::Block::from_mut_slice(chunk);
        cipher.encrypt_block(block);
    }
    data
}

/// 用 X.509 SubjectPublicKeyInfo（PEM 或 Base64 DER）做 RSA PKCS#1 v1.5 公钥加密。
pub(crate) fn rsa_pkcs1_encrypt(public_key: &str, data: &[u8]) -> Result<Vec<u8>> {
    use rsa::pkcs8::DecodePublicKey;
    use rsa::{Pkcs1v15Encrypt, RsaPublicKey};
    let cleaned: String = public_key
        .replace("-----BEGIN PUBLIC KEY-----", "")
        .replace("-----END PUBLIC KEY-----", "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let der = base64_decode(&cleaned)?;
    let key = RsaPublicKey::from_public_key_der(&der)
        .map_err(|_| SyncError::new("云盘返回的公钥无效"))?;
    key.encrypt(&mut rand_core::OsRng, Pkcs1v15Encrypt, data)
        .map_err(|_| SyncError::new("云盘上传加密失败"))
}

/// 刷新后的凭据：保持 username 不变，替换 password。
pub(crate) fn rotated_credentials(base: &Credentials, password: String) -> Credentials {
    Credentials {
        username: base.username.clone(),
        password,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_primitives_match_known_vectors() {
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        // RFC 2202 HMAC-SHA1 test case 2
        assert_eq!(
            hex_lower(&hmac_sha1(b"Jefe", b"what do ya want for nothing?")),
            "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"
        );
        // AES-128 ECB 已知向量（NIST）：第一块输出应与标准文档一致
        let key: [u8; 16] = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let plain: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let encrypted = aes128_ecb_encrypt(&key, &plain);
        assert_eq!(encrypted.len(), 32);
        assert_eq!(
            hex_lower(&encrypted[..16]),
            "69c4e0d86a7b0430d8cdb78070b4c55a"
        );
        let encoded = base64_encode(b"user:pass");
        assert_eq!(base64_decode(&encoded).unwrap(), b"user:pass");
        assert!(base64_decode("not base64 !!!").is_err());
    }
}
