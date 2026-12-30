//! Windows seals data for the current user. On Unix the caller uses mode 0600.
use std::io;

#[cfg(windows)]
const MAGIC: &[u8] = b"FGW1\0";

#[cfg(windows)]
fn transform(bytes: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let src = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input stays valid for the call. DPAPI allocates the output,
    // which is copied before releasing it with LocalFree.
    unsafe {
        let ok = if protect {
            CryptProtectData(&src, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut dst)
        } else {
            CryptUnprotectData(&src, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut dst)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if dst.pbData.is_null() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let result = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(result)
    }
}

pub fn seal(bytes: &[u8]) -> io::Result<Vec<u8>> {
    #[cfg(windows)]
    {
        let mut result = MAGIC.to_vec();
        result.extend(transform(bytes, true)?);
        Ok(result)
    }
    #[cfg(not(windows))]
    Ok(bytes.to_vec())
}

pub fn open(bytes: &[u8]) -> io::Result<Vec<u8>> {
    #[cfg(windows)]
    if let Some(payload) = bytes.strip_prefix(MAGIC) {
        return transform(payload, false);
    }
    // Legacy installations upgrade on the next write.
    Ok(bytes.to_vec())
}

#[test]
fn round_trip_and_read_legacy() {
    let synthetic = br#"{"test":"local-only"}"#;
    let sealed = seal(synthetic).unwrap();
    #[cfg(windows)]
    assert!(!sealed.windows(synthetic.len()).any(|w| w == synthetic));
    assert_eq!(open(&sealed).unwrap(), synthetic);
    assert_eq!(open(synthetic).unwrap(), synthetic);
}
