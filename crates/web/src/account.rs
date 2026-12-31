//! FxA scoped key delivery. The private key never leaves this browser tab.
use super::*;
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use p256::{PublicKey, SecretKey, ecdh::diffie_hellman, elliptic_curve::sec1::ToEncodedPoint};
use sha2::{Digest, Sha256};
const PRIVATE: &str = "send:login-key";
const CACHE: &str = "send:list-key";

pub fn login() -> Result<()> {
    let mut bytes = [0u8; 32];
    let private = loop {
        win()
            .crypto()?
            .get_random_values_with_u8_array(&mut bytes)?;
        if let Ok(k) = SecretKey::from_slice(&bytes) {
            break k;
        }
    };
    let point = private.public_key().to_encoded_point(false);
    let public = json!({"kty":"EC","crv":"P-256","x":encode(point.x().unwrap()),"y":encode(point.y().unwrap()),"ext":true,"key_ops":[]});
    win()
        .session_storage()?
        .ok_or_else(bad)?
        .set_item(PRIVATE, &encode(&bytes))?;
    let url = web_sys::Url::new_with_base("/login", &win().location().href()?)?;
    let params = url.search_params();
    params.set("keys_jwk", &encode(public.to_string().as_bytes()));
    let email = input("email").value();
    if !email.is_empty() {
        params.set("email", &email)
    }
    params.set("entrypoint", "send-header");
    let search = web_sys::UrlSearchParams::new_with_str(&win().location().search()?)?;
    for k in [
        "utm_campaign",
        "utm_source",
        "utm_content",
        "utm_medium",
        "utm_term",
    ] {
        if let Some(v) = search.get(k) {
            params.set(k, &v)
        }
    }
    win().location().assign(&url.href())
}

fn unwrap_bundle(private: &[u8], bundle: &str, scope: &str) -> Option<[u8; 16]> {
    let [header, "", iv, body, tag]: [&str; 5] =
        bundle.split('.').collect::<Vec<_>>().try_into().ok()?
    else {
        return None;
    };
    let h: Value = serde_json::from_slice(&decode(header)?).ok()?;
    let epk = &h["epk"];
    if h["alg"] != "ECDH-ES"
        || h["enc"] != "A256GCM"
        || epk["kty"] != "EC"
        || epk["crv"] != "P-256"
        || h.get("crit").is_some()
    {
        return None;
    }
    let mut point = vec![4];
    for k in ["x", "y"] {
        let coordinate: [u8; 32] = decode(epk[k].as_str()?)?.try_into().ok()?;
        point.extend(coordinate);
    }
    let peer = PublicKey::from_sec1_bytes(&point).ok()?;
    let secret = SecretKey::from_slice(private).ok()?;
    let shared = diffie_hellman(secret.to_nonzero_scalar(), peer.as_affine());
    // RFC 7518 section 4.6.2, direct agreement with a 256-bit content key.
    let mut hash = Sha256::new();
    hash.update(1u32.to_be_bytes());
    hash.update(shared.raw_secret_bytes());
    for bytes in [
        b"A256GCM".to_vec(),
        decode(h["apu"].as_str().unwrap_or(""))?,
        decode(h["apv"].as_str().unwrap_or(""))?,
    ] {
        hash.update((bytes.len() as u32).to_be_bytes());
        hash.update(bytes);
    }
    hash.update(256u32.to_be_bytes());
    let iv: [u8; 12] = decode(iv)?.try_into().ok()?;
    let tag: [u8; 16] = decode(tag)?.try_into().ok()?;
    let mut cipher = decode(body)?;
    cipher.extend(tag);
    let data = Aes256Gcm::new(&hash.finalize())
        .decrypt(
            &iv.into(),
            Payload {
                msg: &cipher,
                aad: header.as_bytes(),
            },
        )
        .ok()?;
    let keys: Value = serde_json::from_slice(&data).ok()?;
    let material = decode(keys[scope]["k"].as_str()?)?;
    if material.is_empty() {
        return None;
    }
    Some(file_list_key(&material))
}

pub fn key(account: &Value) -> Result<[u8; 16]> {
    let bundle = account["bundle"].as_str().ok_or_else(sync_error)?;
    let scope = account["scope"].as_str().ok_or_else(sync_error)?;
    let local = win().local_storage()?.ok_or_else(sync_error)?;
    let fingerprint = encode(&Sha256::digest(bundle.as_bytes()));
    if let Some(value) = local.get_item(CACHE)?
        && let Some((id, key)) = value.split_once(':')
        && id == fingerprint
    {
        return decode(key)
            .and_then(|v| v.try_into().ok())
            .ok_or_else(sync_error);
    }
    let session = win().session_storage()?.ok_or_else(sync_error)?;
    let private = session
        .get_item(PRIVATE)?
        .and_then(|p| decode(&p))
        .ok_or_else(sync_error)?;
    let key = unwrap_bundle(&private, bundle, scope).ok_or_else(sync_error)?;
    local.set_item(CACHE, &format!("{fingerprint}:{}", encode(&key)))?;
    session.remove_item(PRIVATE)?;
    local.set_item("send:login", &js_sys::Date::now().to_string())?;
    Ok(key)
}
pub fn sync_error() -> JsValue {
    pair("Synchronizacja nie powiodła się. Historia lokalna została zachowana. Zaloguj się ponownie, aby odzyskać klucz.","Sync failed. Local files were kept. Sign in again to recover the key.").into()
}
pub fn clear() -> Result<()> {
    if let Some(s) = win().local_storage()? {
        s.remove_item(CACHE)?;
        s.remove_item("user")?;
        if let Some(id) = config()["ACCOUNTS"]["account"].as_str() {
            s.remove_item(&format!("send:history:{id}"))?
        }
    }
    if let Some(s) = win().session_storage()? {
        s.remove_item(PRIVATE)?
    }
    Ok(())
}
pub fn kid(key: &[u8]) -> String {
    encode(&Sha256::digest(key))[..16].to_owned()
}
pub fn encrypt(key: &[u8], bytes: &[u8], salt: [u8; 16]) -> Result<Vec<u8>> {
    let mut output = salt.to_vec();
    output.extend((RECORD as u32).to_be_bytes());
    output.push(0);
    let mut records = Records::new(key, &salt);
    let mut chunks = bytes.chunks(PAYLOAD).peekable();
    while let Some(chunk) = chunks.next() {
        output.extend(
            records
                .seal(chunk.to_vec(), chunks.peek().is_none())
                .ok_or_else(sync_error)?,
        );
    }
    Ok(output)
}
pub fn decrypt(key: &[u8], bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() < 38 || bytes[16..21] != [0, 1, 0, 0, 0] {
        return Err(sync_error());
    }
    let mut data = Vec::new();
    let mut records = Records::new(key, &bytes[..16]);
    let mut chunks = bytes[21..].chunks(RECORD).peekable();
    while let Some(chunk) = chunks.next() {
        data.extend(
            records
                .open(chunk, chunks.peek().is_none())
                .ok_or_else(sync_error)?,
        );
    }
    Ok(data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_list_records() {
        for n in [2, PAYLOAD, PAYLOAD + 1, 3 * PAYLOAD] {
            let original = vec![42; n];
            let encoded = encrypt(&[7; 16], &original, [9; 16]).unwrap();
            assert_eq!(decrypt(&[7; 16], &encoded).unwrap(), original);
        }
    }
}
