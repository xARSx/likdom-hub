// Проверка подписи обновления своим ключом ECDSA P-256 через Windows CNG (bcrypt.dll) — без сторонних библиотек.
// Хэш SHA-256 от GitHub защищает только от битой загрузки; подпись — ещё и от подмены релиза при взломе аккаунта.
// Ключ создаёт и релиз подписывает tools/sign-release.ps1; закрытый ключ хранится только у сопровождающего.
use std::ffi::c_void;
use std::ptr::null_mut;

/// Открытый ключ релизов: BCRYPT_ECCPUBLIC_BLOB (ECS1, 32 байта) + X + Y.
const RELEASE_KEY: &str = "45435331200000009f2b3792bb67334b6632e8e3434000ffc28a697c195c563ade7cb6fefc85053c7c5780dc274585ba91e8db415faf1512b30a481ab8480a0d1d26d9525b3727c5";

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(alg: *mut *mut c_void, id: *const u16, imp: *const u16, flags: u32) -> i32;
    fn BCryptCloseAlgorithmProvider(alg: *mut c_void, flags: u32) -> i32;
    fn BCryptHash(alg: *mut c_void, secret: *const u8, cb_secret: u32, input: *const u8, cb_input: u32, out: *mut u8, cb_out: u32) -> i32;
    fn BCryptImportKeyPair(alg: *mut c_void, import: *mut c_void, blob: *const u16, key: *mut *mut c_void, input: *const u8, cb: u32, flags: u32) -> i32;
    fn BCryptVerifySignature(key: *mut c_void, pad: *const c_void, hash: *const u8, cb_hash: u32, sig: *const u8, cb_sig: u32, flags: u32) -> i32;
    fn BCryptDestroyKey(key: *mut c_void) -> i32;
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Провайдер CNG, который закрывается сам.
struct Alg(*mut c_void);
impl Alg {
    fn open(id: &str) -> Option<Alg> {
        let mut h = null_mut();
        // SAFETY: id — UTF-16 с нулём; h получает дескриптор или остаётся null при ошибке.
        (unsafe { BCryptOpenAlgorithmProvider(&mut h, w(id).as_ptr(), std::ptr::null(), 0) } == 0).then_some(Alg(h))
    }
}
impl Drop for Alg {
    fn drop(&mut self) {
        // SAFETY: дескриптор получен из BCryptOpenAlgorithmProvider и закрывается один раз.
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let alg = Alg::open("SHA256")?;
    let mut out = [0u8; 32];
    let len = u32::try_from(data.len()).ok()?;
    // SAFETY: буферы живут до конца вызова, длины соответствуют.
    (unsafe { BCryptHash(alg.0, std::ptr::null(), 0, data.as_ptr(), len, out.as_mut_ptr(), 32) } == 0).then_some(out)
}

/// Сверяет SHA-256 файла с контрольной суммой из релиза.
pub(crate) fn matches_sha256(data: &[u8], expected_hex: &str) -> bool {
    let (Some(expected), Some(actual)) = (unhex(expected_hex), sha256(data)) else { return false };
    expected.as_slice() == actual.as_slice()
}

fn verify_with(key_hex: &str, data: &[u8], sig_hex: &str) -> bool {
    let (Some(key), Some(sig), Some(hash)) = (unhex(key_hex), unhex(sig_hex), sha256(data)) else { return false };
    if key.len() != 72 || sig.len() != 64 {
        return false;
    }
    let Some(alg) = Alg::open("ECDSA_P256") else { return false };
    let mut h = null_mut();
    // SAFETY: блоб ключа — 72 байта ECCPUBLICBLOB, буферы живут до конца вызовов, ключ уничтожается ниже.
    unsafe {
        if BCryptImportKeyPair(alg.0, null_mut(), w("ECCPUBLICBLOB").as_ptr(), &mut h, key.as_ptr(), 72, 0) != 0 {
            return false;
        }
        let ok = BCryptVerifySignature(h, std::ptr::null(), hash.as_ptr(), 32, sig.as_ptr(), 64, 0) == 0;
        BCryptDestroyKey(h);
        ok
    }
}

/// Файл обновления подписан ключом релизов (подпись — 128 hex-символов из likdom-hub.exe.sig).
pub fn verify(data: &[u8], sig_hex: &str) -> bool {
    verify_with(RELEASE_KEY, data, sig_hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_key_signature() {
        // Подпись b"likdom-test" ключом релизов, сделана tools/sign-release.ps1 13.12.2026.
        let sig = "9a8145a78953f16e5bf2753b493cf98db3c2d2a9bb3e5f30252a9fb1c2222ed91a158830d5b37e8bec3231e0f00ee3a1534b9115359370237d1d2a0deb7c26ff";
        assert!(verify(b"likdom-test", sig));
        assert!(verify(b"likdom-test", &format!("{sig}\r\n")));
        assert!(!verify(b"likdom-tesT", sig), "другие данные");
        let mut bad = sig.to_string();
        bad.replace_range(0..2, "9b");
        assert!(!verify(b"likdom-test", &bad), "испорченная подпись");
        assert!(!verify(b"likdom-test", ""), "нет подписи");
        assert!(!verify(b"likdom-test", "zz"), "не hex");
    }
}
