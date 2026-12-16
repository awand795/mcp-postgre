//! Pembacaan nilai terenkripsi buatan Laravel (`APP_KEY`).
//!
//! Kolom `database_connections.password`, `ssh_password`, `ssh_private_key`, dan
//! `ai_api_keys.api_key` diisi aplikasi Laravel lewat helper `encrypt()`. Helper itu
//! memakai `Illuminate\Encryption\Encrypter` dengan cipher `AES-256-CBC` dan
//! menghasilkan payload JSON:
//!
//! ```text
//! {"iv":"<base64 iv>","value":"<base64 ciphertext>","mac":"<hex hmac-sha256>"}
//! ```
//!
//! Dua detail yang mudah salah dan menentukan kompatibilitas:
//!
//! 1. **MAC dihitung atas string base64**, yaitu `hash_hmac('sha256', $iv . $value, $key)`
//!    dengan `$iv` dan `$value` masih dalam bentuk base64 Ã¢â‚¬â€ bukan atas byte mentah.
//! 2. **Helper `encrypt()` men-serialisasi nilai** (`serialize($value)`), sehingga
//!    hasil dekripsi berupa teks berserialisasi seperti `s:11:"rahasia-db";` dan harus
//!    diurai kembali. Helper `decrypt()` melakukan `unserialize()`.
//!
//! Implementasi di bawah menangani keduanya agar kredensial lama bisa dipakai apa adanya.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;

type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;
type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Deserialize)]
struct Payload {
    iv: String,
    value: String,
    mac: String,
}

/// Kunci enkripsi Laravel: `APP_KEY` setelah prefix `base64:` diurai.
pub struct LaravelKey(Vec<u8>);

impl LaravelKey {
    /// Menerima `APP_KEY` apa adanya, termasuk bentuk berawalan `base64:`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("APP_KEY belum diisi".into());
        }

        let bytes = match raw.strip_prefix("base64:") {
            Some(encoded) => base64::engine::general_purpose::STANDARD
                .decode(encoded.trim())
                .map_err(|e| format!("APP_KEY base64 tidak valid: {e}"))?,
            None => raw.as_bytes().to_vec(),
        };

        if bytes.is_empty() {
            return Err("APP_KEY kosong setelah diurai".into());
        }

        // AES-256-CBC membutuhkan kunci 32 byte; Laravel menolak panjang lain.
        if bytes.len() != 32 {
            return Err(format!(
                "APP_KEY harus 32 byte untuk AES-256-CBC, bukan {}",
                bytes.len()
            ));
        }

        Ok(Self(bytes))
    }

    /// Mendekripsi payload buatan `Crypt::encrypt()`/`encrypt()`.
    pub fn decrypt(&self, payload: &str) -> Result<String, String> {
        let parsed: Payload = serde_json::from_str(payload.trim())
            .map_err(|e| format!("payload terenkripsi tidak dikenali: {e}"))?;

        let iv_b64 = parsed.iv.trim().to_string();
        let value_b64 = parsed.value.trim().to_string();

        // Laravel menandatangani gabungan string base64, bukan byte mentah.
        let mut mac = HmacSha256::new_from_slice(&self.0)
            .map_err(|e| format!("kunci HMAC tidak valid: {e}"))?;
        mac.update(iv_b64.as_bytes());
        mac.update(value_b64.as_bytes());
        let expected = hex::encode(mac.finalize().into_bytes());

        let given = parsed.mac.trim().to_lowercase();
        if !constant_time_eq(expected.as_bytes(), given.as_bytes()) {
            return Err("MAC tidak cocok: APP_KEY berbeda dengan yang dipakai Laravel".into());
        }

        let iv = base64::engine::general_purpose::STANDARD
            .decode(&iv_b64)
            .map_err(|e| format!("iv base64 tidak valid: {e}"))?;

        let ciphertext = base64::engine::general_purpose::STANDARD
            .decode(&value_b64)
            .map_err(|e| format!("ciphertext base64 tidak valid: {e}"))?;

        if iv.len() != 16 {
            return Err(format!("panjang iv harus 16 byte, bukan {}", iv.len()));
        }

        let cipher = Aes256CbcDec::new_from_slices(&self.0, &iv)
            .map_err(|e| format!("kunci AES tidak valid: {e}"))?;

        let plain = cipher
            .decrypt_padded_vec_mut::<Pkcs7>(&ciphertext)
            .map_err(|_| "gagal mendekripsi: padding tidak valid".to_string())?;

        let text =
            String::from_utf8(plain).map_err(|e| format!("hasil dekripsi bukan teks: {e}"))?;

        Ok(php_unserialize_string(&text).unwrap_or(text))
    }

    /// Mengenkripsi teks dengan format yang sama seperti `encrypt()` Laravel,
    /// sehingga nilai yang disimpan Rust bisa dibaca aplikasi Laravel dan sebaliknya.
    pub fn encrypt(&self, plain: &str) -> Result<String, String> {
        let serialized = format!("s:{}:\"{}\";", plain.len(), plain);
        let iv: [u8; 16] = rand::random();
        let cipher = Aes256CbcEnc::new_from_slices(&self.0, &iv)
            .map_err(|e| format!("kunci AES tidak valid: {e}"))?;
        let ciphertext = cipher.encrypt_padded_vec_mut::<Pkcs7>(serialized.as_bytes());

        let iv_b64 = base64::engine::general_purpose::STANDARD.encode(iv);
        let value_b64 = base64::engine::general_purpose::STANDARD.encode(&ciphertext);

        let mut mac = HmacSha256::new_from_slice(&self.0)
            .map_err(|e| format!("kunci HMAC tidak valid: {e}"))?;
        mac.update(iv_b64.as_bytes());
        mac.update(value_b64.as_bytes());
        let mac_hex = hex::encode(mac.finalize().into_bytes());

        Ok(serde_json::json!({ "iv": iv_b64, "value": value_b64, "mac": mac_hex }).to_string())
    }

    /// Mengembalikan nilai apa adanya bila belum terenkripsi.
    ///
    /// Laravel mengizinkan kolom berisi teks biasa; accessor-nya mencoba `decrypt()`
    /// lalu memakai nilai asli saat gagal.
    pub fn decrypt_if_encrypted(&self, value: &str) -> String {
        match self.decrypt(value) {
            Ok(plain) => plain,
            Err(_) => value.to_string(),
        }
    }
}

/// Mengurai hasil `serialize()` PHP untuk tipe string dan null.
///
/// Hanya dua bentuk ini yang mungkin muncul pada kolom kredensial. Nilai yang tidak
/// dikenali dikembalikan `None` agar pemanggil memakai teks aslinya.
fn php_unserialize_string(text: &str) -> Option<String> {
    let text = text.trim();

    if text == "N;" {
        return Some(String::new());
    }

    // Bentuk: s:<panjang>:"<isi>";
    let rest = text.strip_prefix("s:")?;
    let (len_part, rest) = rest.split_once(':')?;
    let len: usize = len_part.trim().parse().ok()?;
    let rest = rest.strip_prefix('"')?;
    let rest = rest
        .strip_suffix("\";")
        .or_else(|| rest.strip_suffix(';'))?;

    if rest.len() < len {
        return None;
    }

    // Panjang dihitung dalam byte, bukan karakter.
    let bytes = rest.as_bytes();
    let slice = bytes.get(..len)?;
    String::from_utf8(slice.to_vec()).ok()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};

    /// Menyusun payload dengan tata cara `Illuminate\Encryption\Encrypter::encrypt()`:
    /// nilaidisisipi serialisasi PHP, MAC atas string base64.
    fn encrypt_like_laravel(key: &[u8], plain: &str) -> String {
        let serialized = format!("s:{}:\"{}\";", plain.len(), plain);
        let iv = [7u8; 16];
        let cipher = cbc::Encryptor::<aes::Aes256>::new_from_slices(key, &iv).unwrap();
        let ct = cipher.encrypt_padded_vec_mut::<Pkcs7>(serialized.as_bytes());

        let iv_b64 = base64::engine::general_purpose::STANDARD.encode(iv);
        let value_b64 = base64::engine::general_purpose::STANDARD.encode(&ct);

        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(iv_b64.as_bytes());
        mac.update(value_b64.as_bytes());
        let mac_hex = hex::encode(mac.finalize().into_bytes());

        serde_json::json!({ "iv": iv_b64, "value": value_b64, "mac": mac_hex }).to_string()
    }

    #[test]
    fn decrypts_laravel_payload() {
        let key_bytes = [3u8; 32];
        let key = LaravelKey(key_bytes.to_vec());
        let payload = encrypt_like_laravel(&key_bytes, "rahasia-db");

        assert_eq!(key.decrypt(&payload).unwrap(), "rahasia-db");
    }

    #[test]
    fn rejects_wrong_key() {
        let payload = encrypt_like_laravel(&[3u8; 32], "rahasia-db");
        let other = LaravelKey(vec![9u8; 32]);

        assert!(other.decrypt(&payload).is_err());
    }

    #[test]
    fn plaintext_passthrough() {
        let key = LaravelKey(vec![3u8; 32]);
        assert_eq!(key.decrypt_if_encrypted("sandi-lama"), "sandi-lama");
    }

    #[test]
    fn parses_base64_prefix() {
        let encoded = base64::engine::general_purpose::STANDARD.encode([1u8; 32]);
        let key = LaravelKey::parse(&format!("base64:{encoded}")).unwrap();
        assert_eq!(key.0, vec![1u8; 32]);
    }

    #[test]
    fn rejects_short_key() {
        assert!(LaravelKey::parse("base64:c2hvcnQ=").is_err());
    }

    #[test]
    fn unserializes_multibyte_value() {
        // "kata sandi" 10 byte; memastikan panjang dihitung per byte.
        assert_eq!(
            php_unserialize_string("s:10:\"kata sandi\";").unwrap(),
            "kata sandi"
        );
    }

    /// Payload nyata yang dihasilkan PHP dengan algoritma Laravel.
    /// Kunci: base64 "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=".
    #[test]
    fn decrypts_payload_generated_by_php() {
        let raw = "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=";
        let key = LaravelKey::parse(&format!("base64:{raw}")).unwrap();

        let payload = r#"{"iv":"FB2UNKTwV6a05S3trfh1GA==","value":"XX0vb2n4tHG1u\/MD3eBFmmbtQ\/x1QPviVH2hOT1hpII=","mac":"29bd2530b76381ed1839e06e860ffb2f594ddfdc4a643f5542d82d949b4758a7"}"#;

        assert_eq!(key.decrypt(payload).unwrap(), "sandi-produksi-123");
    }
}
