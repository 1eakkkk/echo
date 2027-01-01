//! 当前 Windows 用户的本机保护。不同类型的文件使用不同的附加熵。

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

fn blob(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: data.as_ptr().cast_mut(),
    })
}

pub fn protect(bytes: &[u8], context: &[u8]) -> io::Result<Vec<u8>> {
    let input = blob(bytes)?;
    let entropy = blob(context)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: 输入、附加熵在调用期间有效。未指定 LOCAL_MACHINE，只绑定当前用户。
    let ok = unsafe {
        CryptProtectData(
            &input,
            null(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    take_output(ok, out)
}

pub fn unprotect(bytes: &[u8], context: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    let input = blob(bytes)?;
    let entropy = blob(context)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: 同上。不弹出系统 UI，也不请求描述字符串。
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    take_output(ok, out).map(Zeroizing::new)
}

fn take_output(ok: i32, out: CRYPT_INTEGER_BLOB) -> io::Result<Vec<u8>> {
    if ok == 0 || out.pbData.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: 成功后 DPAPI 返回独占的可写缓冲区，复制后抹除并按约定释放。
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = bytes.to_vec();
        bytes.zeroize();
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}
