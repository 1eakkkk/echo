//! 被动模式下的 FTP 与 FTPS。加密模式在发送账号前完成 TLS 握手，数据连接也使用 TLS。

use std::io::Read;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use echo_core::config::{Sync as SyncSettings, SyncProvider};
use suppaftp::{
    FtpError, NativeTlsConnector, NativeTlsFtpStream, Status, native_tls::TlsConnector,
    types::FileType,
};

use super::require_slot_name;
use crate::error::{Result, SyncError};
use crate::store::Credentials;
use crate::webdav::{RemoteFile, RemoteStore, WriteCondition};

pub struct FtpStore {
    host: String,
    port: u16,
    path: String,
    credentials: Credentials,
    secure: bool,
    implicit: bool,
}

fn socket(addr: SocketAddr) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10))?;
    let timeout = Some(Duration::from_secs(30));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    Ok(stream)
}

fn unavailable(err: &FtpError) -> bool {
    matches!(err, FtpError::UnexpectedResponse(r) if r.status == Status::FileUnavailable)
}

fn parse_endpoint(endpoint: &str, secure: bool, implicit: bool) -> Result<(String, u16, String)> {
    let trimmed = endpoint.trim();
    let scheme = if secure { "ftps://" } else { "ftp://" };
    let rest = trimmed.strip_prefix(scheme).ok_or_else(|| {
        SyncError::new(format!("地址与存储服务不匹配，请使用 {scheme}host/Echo/"))
    })?;
    if rest.contains('?') || rest.contains('#') {
        return Err(SyncError::new("FTP 地址不要包含查询参数或片段"));
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(SyncError::new("FTP 地址不要包含账号信息，账号请分别填写"));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h.to_owned(),
            p.parse::<u16>()
                .map_err(|_| SyncError::new("FTP 端口无效"))?,
        ),
        None => (
            authority.to_owned(),
            if secure && implicit { 990 } else { 21 },
        ),
    };
    if host.is_empty() || port == 0 || host.chars().any(char::is_whitespace) {
        return Err(SyncError::new("FTP 地址无效"));
    }
    if path.contains("..") || path.contains(['\r', '\n']) {
        return Err(SyncError::new("FTP 目录路径无效"));
    }
    if path == "/" || path.trim_matches('/').is_empty() {
        return Err(SyncError::new(
            "请在 FTP 地址中指定同步目录，例如 ftp://host/Echo/",
        ));
    }
    Ok((host, port, path.to_owned()))
}

impl FtpStore {
    pub fn new(settings: &SyncSettings, creds: &Credentials) -> Result<Self> {
        let secure = settings.provider == SyncProvider::Ftps;
        let implicit = secure && settings.implicit_ftps;
        let (host, port, path) = parse_endpoint(&settings.endpoint, secure, implicit)?;
        if creds.username.trim().is_empty() {
            return Err(SyncError::new("请输入 FTP 用户名"));
        }
        Ok(Self {
            host,
            port,
            path,
            credentials: creds.clone(),
            secure,
            implicit,
        })
    }

    fn connect(&self) -> Result<NativeTlsFtpStream> {
        let stream = (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|_| SyncError::new("无法解析 FTP 服务器地址"))?
            .find_map(|addr| socket(addr).ok())
            .ok_or_else(|| SyncError::new("无法连接 FTP 服务器，请检查地址和端口"))?;
        let mut ftp = if self.secure {
            let tls = NativeTlsConnector::from(
                TlsConnector::new().map_err(|_| SyncError::new("无法初始化 TLS"))?,
            );
            if self.implicit {
                NativeTlsFtpStream::connect_secure_implicit_with_stream(stream, tls, &self.host)
            } else {
                NativeTlsFtpStream::connect_with_stream(stream)
                    .and_then(|ftp| ftp.into_secure(tls, &self.host))
            }
            .map_err(|_| SyncError::new("FTPS 加密连接失败，请检查证书和连接模式"))?
        } else {
            NativeTlsFtpStream::connect_with_stream(stream)
                .map_err(|_| SyncError::new("FTP 服务器响应异常"))?
        };
        ftp.login(&self.credentials.username, &self.credentials.password)
            .map_err(|_| SyncError::new("FTP 登录失败，请检查账号和密码"))?;
        if self.implicit {
            // 显式模式由 into_secure 完成这一步。
            for command in ["PBSZ 0", "PROT P"] {
                ftp.custom_command(command, &[Status::CommandOk])
                    .map_err(|_| SyncError::new("FTPS 服务器未启用加密数据连接"))?;
            }
        }
        ftp.transfer_type(FileType::Binary)
            .map_err(|_| SyncError::new("无法切换 FTP 二进制传输模式"))?;
        ftp.set_passive_nat_workaround(true);
        Ok(ftp.passive_stream_builder(|addr| socket(addr).map_err(FtpError::ConnectionError)))
    }

    fn in_directory(&self) -> Result<NativeTlsFtpStream> {
        let mut ftp = self.connect()?;
        ftp.cwd(&self.path)
            .map_err(|_| SyncError::new("FTP 同步目录不存在或无权访问"))?;
        Ok(ftp)
    }
}

impl RemoteStore for FtpStore {
    fn prepare(&self) -> Result<()> {
        let mut ftp = self.connect()?;
        match ftp.cwd(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if unavailable(&e) => ftp
                .mkdir(&self.path)
                .and_then(|_| ftp.cwd(&self.path))
                .map_err(|_| SyncError::new("无法创建或访问 FTP 同步目录")),
            Err(_) => Err(SyncError::new("无法访问 FTP 同步目录")),
        }
    }

    fn list(&self) -> Result<Vec<String>> {
        let mut ftp = self.connect()?;
        if let Err(e) = ftp.cwd(&self.path) {
            // 只读预览不能自动创建目录。
            return if unavailable(&e) {
                Ok(Vec::new())
            } else {
                Err(SyncError::new("无法访问 FTP 同步目录"))
            };
        }
        let files = ftp
            .nlst(None)
            .map_err(|_| SyncError::new("无法列出 FTP 同步文件"))?;
        Ok(files
            .into_iter()
            .filter(|n| crate::document::is_remote_slot_name(n))
            .collect())
    }

    fn read(&self, name: &str, limit: usize) -> Result<RemoteFile> {
        require_slot_name(name)?;
        let mut ftp = self.in_directory()?;
        let mut bytes = Vec::new();
        match ftp.retr(name, |reader| {
            reader
                .take(limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(FtpError::ConnectionError)
        }) {
            Ok(n) if n > limit => Err(SyncError::new("同步快照超过大小限制")),
            Ok(_) => Ok(RemoteFile {
                bytes: Some(bytes),
                etag: None,
            }),
            Err(e) if unavailable(&e) => Ok(RemoteFile::default()),
            Err(_) => Err(SyncError::new("FTP 读取失败")),
        }
    }

    fn write(
        &self,
        name: &str,
        mut bytes: &[u8],
        _: WriteCondition<'_>,
        limit: usize,
    ) -> Result<bool> {
        require_slot_name(name)?;
        if bytes.len() > limit {
            return Err(SyncError::new("同步快照超过大小限制"));
        }
        self.in_directory()?
            .put_file(name, &mut bytes)
            .map_err(|_| SyncError::new("FTP 写入失败，请检查目录权限"))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_validation() {
        let (h, p, path) = parse_endpoint("ftp://nas.local:2121/Echo/", false, false).unwrap();
        assert_eq!(
            (h.as_str(), p, path.as_str()),
            ("nas.local", 2121, "/Echo/")
        );
        assert_eq!(
            parse_endpoint("ftps://nas/Echo/", true, true).unwrap().1,
            990
        );
        assert_eq!(
            parse_endpoint("ftps://nas/Echo/", true, false).unwrap().1,
            21
        );
        assert!(parse_endpoint("ftp://nas/", false, false).is_err());
        assert!(parse_endpoint("ftps://nas/Echo/", false, false).is_err());
        assert!(parse_endpoint("ftp://nas/Echo/", true, false).is_err());
        assert!(parse_endpoint("ftp://nas:0/Echo/", false, false).is_err());
        assert!(parse_endpoint("ftp://user:pw@nas/Echo/", false, false).is_err());
        assert!(parse_endpoint("http://nas/Echo/", false, false).is_err());
    }

    #[test]
    fn refuses_plaintext_login_if_server_declines_tls() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = socket.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            conn.write_all(b"220 Ready\r\n").unwrap();
            let mut lines = BufReader::new(conn.try_clone().unwrap()).lines();
            assert_eq!(lines.next().unwrap().unwrap(), "AUTH TLS");
            conn.write_all(b"502 TLS unavailable\r\n").unwrap();
            assert!(lines.next().is_none());
        });
        let settings = SyncSettings {
            provider: SyncProvider::Ftps,
            endpoint: format!("ftps://{addr}/Echo/"),
            ..Default::default()
        };
        let creds = Credentials {
            username: "user".into(),
            password: "test".into(),
        };
        assert!(FtpStore::new(&settings, &creds).unwrap().connect().is_err());
        server.join().unwrap();
    }
}
