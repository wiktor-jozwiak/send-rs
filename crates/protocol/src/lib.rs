//! Send v3 wire format, shared by the browser and the server.
use aes_gcm::{Aes128Gcm, KeyInit, aead::Aead};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use hmac::{Hmac, Mac};
use sha2::Sha256;
pub const RECORD: usize = 65536;
pub const PAYLOAD: usize = RECORD - 17;
pub fn encrypted_size(n: u64) -> u64 {
    21 + n + n.div_ceil(PAYLOAD as u64).max(1) * 17
}
pub fn encode(v: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(v)
}
pub fn decode(v: &str) -> Option<Vec<u8>> {
    let s = v.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(s)
        .or_else(|_| STANDARD_NO_PAD.decode(s))
        .ok()
}
fn derive<const N: usize>(secret: &[u8], salt: &[u8], info: &[u8]) -> [u8; N] {
    let mut key = [0; N];
    hkdf::Hkdf::<Sha256>::new(Some(salt), secret)
        .expand(info, &mut key)
        .unwrap();
    key
}
pub fn file_list_key(material: &[u8]) -> [u8; 16] {
    derive(material, b"", b"fileList")
}
pub fn auth(secret: &[u8]) -> [u8; 64] {
    derive(secret, b"", b"authentication")
}
// Iteration count is fixed by the original Send clients.
pub fn password(pass: &str, url: &str) -> [u8; 64] {
    pbkdf2::pbkdf2_hmac_array::<Sha256, 64>(pass.as_bytes(), url.as_bytes(), 100)
}
fn mac(key: &[u8], nonce: &[u8]) -> Hmac<Sha256> {
    let mut h = <Hmac<Sha256> as Mac>::new_from_slice(key).unwrap();
    h.update(nonce);
    h
}
pub fn sign(key: &[u8], nonce: &[u8]) -> String {
    encode(&mac(key, nonce).finalize().into_bytes())
}
pub fn verify(key: &[u8], nonce: &[u8], sig: &[u8]) -> bool {
    mac(key, nonce).verify_slice(sig).is_ok()
}
pub fn metadata(secret: &[u8], data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    let cipher = Aes128Gcm::new(&derive::<16>(secret, b"", b"metadata").into());
    let iv = [0; 12].into();
    if encrypt {
        cipher.encrypt(&iv, data)
    } else {
        cipher.decrypt(&iv, data)
    }
    .ok()
}
pub struct Records {
    cipher: Aes128Gcm,
    base: [u8; 12],
    seq: u32,
}
impl Records {
    pub fn new(secret: &[u8], salt: &[u8]) -> Self {
        Self {
            cipher: Aes128Gcm::new(
                &derive::<16>(secret, salt, b"Content-Encoding: aes128gcm\0").into(),
            ),
            base: derive(secret, salt, b"Content-Encoding: nonce\0"),
            seq: 0,
        }
    }
    fn nonce(&mut self) -> Option<[u8; 12]> {
        let mut n = self.base;
        for (a, b) in n[8..].iter_mut().zip(self.seq.to_be_bytes()) {
            *a ^= b
        }
        self.seq = self.seq.checked_add(1)?;
        Some(n)
    }
    pub fn seal(&mut self, mut data: Vec<u8>, last: bool) -> Option<Vec<u8>> {
        if data.len() > PAYLOAD {
            return None;
        }
        data.push(if last { 2 } else { 1 });
        if !last {
            data.resize(RECORD - 16, 0)
        }
        let n = self.nonce()?;
        self.cipher.encrypt(&n.into(), data.as_slice()).ok()
    }
    pub fn open(&mut self, data: &[u8], last: bool) -> Option<Vec<u8>> {
        let n = self.nonce()?;
        let mut v = self.cipher.decrypt(&n.into(), data).ok()?;
        let i = v.iter().rposition(|b| *b != 0)?;
        if v[i] != if last { 2 } else { 1 } {
            return None;
        }
        v.truncate(i);
        Some(v)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn records() {
        let mut enc = Records::new(&[1; 16], &[2; 16]);
        let mut dec = Records::new(&[1; 16], &[2; 16]);
        for last in [false, true] {
            let v = vec![42, 0];
            let c = enc.seal(v.clone(), last).unwrap();
            assert_eq!(dec.open(&c, last), Some(v));
        }
        assert!(dec.open(&[0; 32], true).is_none());
    }
    #[test]
    fn challenge() {
        let k = auth(&[3; 16]);
        let s = decode(&sign(&k, b"hello")).unwrap();
        assert!(verify(&k, b"hello", &s));
        assert!(!verify(&k, b"other", &s));
    }
}
