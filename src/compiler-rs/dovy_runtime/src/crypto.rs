// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `crypto` package's operations (chapter 17.8): every primitive is
//! AWS-LC's, called here; Dovy implements none itself. They run on the
//! calling fiber, as they do not wait.
//!
//! An operation takes the algorithm's name in `a` and its inputs in `b`,
//! each field a 4-byte big-endian length then its bytes, and gives bytes.
//! The runtime with these operations is linked only into programs that use
//! `crypto` or `tls`, with AWS-LC's `libcrypto` beside it.

#![cfg_attr(not(feature = "crypto"), allow(dead_code))]

use crate::Str;
use crate::fs::Job;

const FIRST: i64 = 60;
const LAST: i64 = 79;

const DIGEST: i64 = 60;
const HMAC_OP: i64 = 61;
const HKDF_EXTRACT: i64 = 62;
const HKDF_EXPAND: i64 = 63;
const SEAL: i64 = 64;
const OPEN: i64 = 65;
const RANDOM: i64 = 66;
const X25519_KEYPAIR: i64 = 67;
const X25519_AGREE: i64 = 68;
const ED25519_KEYPAIR: i64 = 69;
const SIGN: i64 = 70;
const VERIFY: i64 = 71;
const PUBLIC_KEY: i64 = 72;
const PBKDF2: i64 = 73;
const CIPHER: i64 = 74;
const ENCAPSULATE: i64 = 75;
const DECAPSULATE: i64 = 76;
const HEADER_MASK: i64 = 77;
const ENCRYPT: i64 = 78;
const DECRYPT: i64 = 79;
/// The records of one direction of a TLS 1.3 connection (RFC 8446, 5). A
/// key is made ready once: `a` names its algorithm, `b` is the key, then the
/// 12 bytes of its IV, neither with a length; the result is its number, that
/// the other three take first in `a`.
const RECORD_KEY: i64 = 90;
/// `b` as records of a type: `a` is the key's number, the number of the
/// first record and the type. The result is what goes to the peer.
const SEAL_RECORDS: i64 = 91;
/// What is in the record `b`, its header with it: `a` is the key's number
/// and the record's. Its type is the status.
const OPEN_RECORD: i64 = 92;
/// The key is no longer used.
const DROP_RECORD_KEY: i64 = 93;

/// The most a record holds (RFC 8446, 5.1).
const MOST: usize = 16384;
/// What a sealed record has beyond that: its header, its type, its tag.
const AROUND: usize = 5 + 1 + 16;

/// What failed: data that does not authenticate or parse, or an algorithm
/// this build does not have.
const INVALID_DATA: i64 = 7;
const UNSUPPORTED: i64 = 8;

/// Whether `op` is one of these.
pub fn owns(op: i64) -> bool {
    (FIRST..=LAST).contains(&op) || (RECORD_KEY..=DROP_RECORD_KEY).contains(&op)
}

/// Whether `op` is one of those on records, which [`record`] does.
pub fn on_records(op: i64) -> bool {
    (RECORD_KEY..=DROP_RECORD_KEY).contains(&op)
}

/// An operation on records: what it gives, and the status.
pub fn record(op: i64, a: &[u8], b: &[u8]) -> (Str, i64) {
    match imp::record(op, a, b) {
        Ok(done) => done,
        Err(kind) => (NOTHING, kind * 10000),
    }
}

const NOTHING: Str = Str { ptr: core::ptr::null(), len: 0 };

/// Whether `op` takes bytes from the system's random source, so that a
/// recorded run (33.4) keeps its result: the others compute theirs from
/// their arguments alone. A signature may (ECDSA, RSA-PSS and ML-DSA draw
/// a value for each), and so does the padding of an encryption (OAEP).
pub fn draws(op: i64) -> bool {
    matches!(op, RANDOM | X25519_KEYPAIR | ED25519_KEYPAIR | ENCAPSULATE | SIGN | ENCRYPT)
}

/// The fields of `b`. They borrow the job's input, which lives until the
/// job ends and which writing the output leaves alone.
fn fields<'a>(job: &Job) -> Option<[&'a [u8]; 4]> {
    // SAFETY: `b` holds `b_len` bytes, as long as the job.
    let mut rest: &'a [u8] = unsafe { core::slice::from_raw_parts(job.b, job.b_len) };
    let mut out: [&'a [u8]; 4] = [&[]; 4];
    let mut i = 0;
    while !rest.is_empty() {
        if i == 4 || rest.len() < 4 {
            return None;
        }
        let n = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if rest.len() < 4 + n {
            return None;
        }
        out[i] = &rest[4..4 + n];
        rest = &rest[4 + n..];
        i += 1;
    }
    Some(out)
}

/// The algorithm's name.
fn name(job: &Job) -> &[u8] {
    // SAFETY: `a` is NUL-terminated.
    unsafe {
        let mut n = 0;
        while *job.a.add(n) != 0 {
            n += 1;
        }
        core::slice::from_raw_parts(job.a, n)
    }
}

pub fn run(job: &mut Job) {
    let Some(f) = fields(job) else {
        job.status = INVALID_DATA * 10000;
        return;
    };
    let alg = name(job);
    // `alg` borrows `job.a`, which `push` leaves alone.
    let alg: &[u8] = unsafe { core::slice::from_raw_parts(alg.as_ptr(), alg.len()) };
    let ok = imp::run(job, alg, f);
    if let Err(kind) = ok {
        job.status = kind * 10000;
    }
}

#[cfg(feature = "crypto")]
mod imp {
    use super::*;
    use core::ffi::{c_int, c_void};

    /// AWS-LC's functions, under the prefix its build gives them.
    macro_rules! aws_lc {
        ($(fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
            unsafe extern "C" {
                $(
                    #[link_name = concat!("aws_lc_0_47_0_", stringify!($name))]
                    fn $name($($arg: $ty),*) $(-> $ret)?;
                )*
            }
        };
    }

    type Md = c_void;
    type Aead = c_void;
    type Pkey = c_void;

    aws_lc! {
        fn EVP_md5() -> *const Md;
        fn EVP_sha1() -> *const Md;
        fn EVP_sha256() -> *const Md;
        fn EVP_sha384() -> *const Md;
        fn EVP_sha512() -> *const Md;
        fn EVP_sha3_256() -> *const Md;
        fn EVP_sha3_512() -> *const Md;
        fn EVP_MD_size(md: *const Md) -> usize;
        fn EVP_Digest(data: *const u8, len: usize, out: *mut u8, out_len: *mut u32, md: *const Md, engine: *mut c_void) -> c_int;
        fn HMAC(md: *const Md, key: *const u8, key_len: usize, data: *const u8, len: usize, out: *mut u8, out_len: *mut u32) -> *mut u8;
        fn HKDF_extract(out: *mut u8, out_len: *mut usize, md: *const Md, secret: *const u8, secret_len: usize, salt: *const u8, salt_len: usize) -> c_int;
        fn HKDF_expand(out: *mut u8, out_len: usize, md: *const Md, prk: *const u8, prk_len: usize, info: *const u8, info_len: usize) -> c_int;
        fn EVP_aead_aes_128_gcm() -> *const Aead;
        fn EVP_aead_aes_256_gcm() -> *const Aead;
        fn EVP_aead_chacha20_poly1305() -> *const Aead;
        fn EVP_AEAD_key_length(aead: *const Aead) -> usize;
        fn EVP_AEAD_nonce_length(aead: *const Aead) -> usize;
        fn EVP_AEAD_max_overhead(aead: *const Aead) -> usize;
        fn EVP_AEAD_CTX_new(aead: *const Aead, key: *const u8, key_len: usize, tag_len: usize) -> *mut c_void;
        fn EVP_AEAD_CTX_free(ctx: *mut c_void);
        fn EVP_AEAD_CTX_seal(ctx: *const c_void, out: *mut u8, out_len: *mut usize, max_out: usize, nonce: *const u8, nonce_len: usize, input: *const u8, in_len: usize, ad: *const u8, ad_len: usize) -> c_int;
        fn EVP_AEAD_CTX_seal_scatter(ctx: *const c_void, out: *mut u8, out_tag: *mut u8, out_tag_len: *mut usize, max_out_tag: usize, nonce: *const u8, nonce_len: usize, input: *const u8, in_len: usize, extra: *const u8, extra_len: usize, ad: *const u8, ad_len: usize) -> c_int;
        fn EVP_AEAD_CTX_open(ctx: *const c_void, out: *mut u8, out_len: *mut usize, max_out: usize, nonce: *const u8, nonce_len: usize, input: *const u8, in_len: usize, ad: *const u8, ad_len: usize) -> c_int;
        fn RAND_bytes(buf: *mut u8, len: usize) -> c_int;
        fn X25519_keypair(public: *mut u8, private: *mut u8);
        fn X25519(out: *mut u8, private: *const u8, peer: *const u8) -> c_int;
        fn ED25519_keypair(public: *mut u8, private: *mut u8);
        fn d2i_PUBKEY(out: *mut *mut Pkey, input: *mut *const u8, len: core::ffi::c_long) -> *mut Pkey;
        fn d2i_AutoPrivateKey(out: *mut *mut Pkey, input: *mut *const u8, len: core::ffi::c_long) -> *mut Pkey;
        fn i2d_PUBKEY(key: *const Pkey, out: *mut *mut u8) -> c_int;
        fn EVP_PKEY_free(key: *mut Pkey);
        fn EVP_PKEY_new_raw_private_key(kind: c_int, engine: *mut c_void, key: *const u8, len: usize) -> *mut Pkey;
        fn EVP_MD_CTX_new() -> *mut c_void;
        fn EVP_MD_CTX_free(ctx: *mut c_void);
        fn EVP_DigestSignInit(ctx: *mut c_void, pctx: *mut *mut c_void, md: *const Md, engine: *mut c_void, key: *mut Pkey) -> c_int;
        fn EVP_DigestSign(ctx: *mut c_void, sig: *mut u8, sig_len: *mut usize, data: *const u8, len: usize) -> c_int;
        fn EVP_DigestVerifyInit(ctx: *mut c_void, pctx: *mut *mut c_void, md: *const Md, engine: *mut c_void, key: *mut Pkey) -> c_int;
        fn EVP_DigestVerify(ctx: *mut c_void, sig: *const u8, sig_len: usize, data: *const u8, len: usize) -> c_int;
        fn EVP_PKEY_CTX_set_rsa_padding(pctx: *mut c_void, padding: c_int) -> c_int;
        fn EVP_PKEY_CTX_set_rsa_pss_saltlen(pctx: *mut c_void, len: c_int) -> c_int;
        fn OPENSSL_free(p: *mut c_void);
        fn PKCS5_PBKDF2_HMAC(password: *const u8, password_len: usize, salt: *const u8, salt_len: usize, iterations: u32, md: *const Md, key_len: usize, out: *mut u8) -> c_int;
        fn EVP_aes_128_cbc() -> *const c_void;
        fn EVP_aes_192_cbc() -> *const c_void;
        fn EVP_aes_256_cbc() -> *const c_void;
        fn EVP_des_ede3_cbc() -> *const c_void;
        fn EVP_CIPHER_key_length(cipher: *const c_void) -> u32;
        fn EVP_CIPHER_iv_length(cipher: *const c_void) -> u32;
        fn EVP_CIPHER_block_size(cipher: *const c_void) -> u32;
        fn EVP_CIPHER_CTX_new() -> *mut c_void;
        fn EVP_CIPHER_CTX_free(ctx: *mut c_void);
        fn EVP_CipherInit_ex(ctx: *mut c_void, cipher: *const c_void, engine: *mut c_void, key: *const u8, iv: *const u8, enc: c_int) -> c_int;
        fn EVP_CipherUpdate(ctx: *mut c_void, out: *mut u8, out_len: *mut c_int, input: *const u8, in_len: c_int) -> c_int;
        fn EVP_CipherFinal_ex(ctx: *mut c_void, out: *mut u8, out_len: *mut c_int) -> c_int;
        fn AES_set_encrypt_key(key: *const u8, bits: u32, out: *mut c_void) -> c_int;
        fn AES_encrypt(input: *const u8, out: *mut u8, key: *const c_void);
        fn CRYPTO_chacha_20(out: *mut u8, input: *const u8, len: usize, key: *const u8, nonce: *const u8, counter: u32);
        fn EC_KEY_new_by_curve_name(nid: c_int) -> *mut c_void;
        fn EC_KEY_free(key: *mut c_void);
        fn EC_KEY_generate_key(key: *mut c_void) -> c_int;
        fn EC_KEY_get0_group(key: *const c_void) -> *const c_void;
        fn EC_KEY_get0_public_key(key: *const c_void) -> *const c_void;
        fn EC_KEY_get0_private_key(key: *const c_void) -> *const c_void;
        fn EC_KEY_set_private_key(key: *mut c_void, private: *const c_void) -> c_int;
        fn EC_POINT_new(group: *const c_void) -> *mut c_void;
        fn EC_POINT_free(point: *mut c_void);
        fn EC_POINT_point2oct(group: *const c_void, point: *const c_void, form: c_int, buf: *mut u8, len: usize, ctx: *mut c_void) -> usize;
        fn EC_POINT_oct2point(group: *const c_void, point: *mut c_void, buf: *const u8, len: usize, ctx: *mut c_void) -> c_int;
        fn ECDH_compute_key(out: *mut c_void, out_len: usize, peer: *const c_void, key: *const c_void, kdf: *const c_void) -> c_int;
        fn BN_bin2bn(input: *const u8, len: usize, out: *mut c_void) -> *mut c_void;
        fn BN_bn2bin_padded(out: *mut u8, len: usize, n: *const c_void) -> c_int;
        fn BN_free(n: *mut c_void);
        fn EVP_PKEY_CTX_new(key: *mut Pkey, engine: *mut c_void) -> *mut c_void;
        fn EVP_PKEY_CTX_new_id(id: c_int, engine: *mut c_void) -> *mut c_void;
        fn EVP_PKEY_CTX_free(ctx: *mut c_void);
        fn EVP_PKEY_CTX_kem_set_params(ctx: *mut c_void, nid: c_int) -> c_int;
        fn EVP_PKEY_CTX_pqdsa_set_params(ctx: *mut c_void, nid: c_int) -> c_int;
        fn EVP_PKEY_pqdsa_get_type(key: *const Pkey) -> c_int;
        fn EVP_PKEY_id(key: *const Pkey) -> c_int;
        fn EVP_PKEY2PKCS8(key: *const Pkey) -> *mut c_void;
        fn i2d_PKCS8_PRIV_KEY_INFO(info: *const c_void, out: *mut *mut u8) -> c_int;
        fn PKCS8_PRIV_KEY_INFO_free(info: *mut c_void);
        fn EVP_PKEY_keygen_init(ctx: *mut c_void) -> c_int;
        fn EVP_PKEY_keygen(ctx: *mut c_void, out: *mut *mut Pkey) -> c_int;
        fn EVP_PKEY_get_raw_public_key(key: *const Pkey, out: *mut u8, len: *mut usize) -> c_int;
        fn EVP_PKEY_get_raw_private_key(key: *const Pkey, out: *mut u8, len: *mut usize) -> c_int;
        fn EVP_PKEY_kem_new_raw_public_key(nid: c_int, input: *const u8, len: usize) -> *mut Pkey;
        fn EVP_PKEY_kem_new_raw_secret_key(nid: c_int, input: *const u8, len: usize) -> *mut Pkey;
        fn EVP_PKEY_encapsulate(ctx: *mut c_void, ct: *mut u8, ct_len: *mut usize, ss: *mut u8, ss_len: *mut usize) -> c_int;
        fn EVP_PKEY_decapsulate(ctx: *mut c_void, ss: *mut u8, ss_len: *mut usize, ct: *const u8, ct_len: usize) -> c_int;
        fn EVP_PKEY_encrypt_init(ctx: *mut c_void) -> c_int;
        fn EVP_PKEY_encrypt(ctx: *mut c_void, out: *mut u8, out_len: *mut usize, input: *const u8, in_len: usize) -> c_int;
        fn EVP_PKEY_decrypt_init(ctx: *mut c_void) -> c_int;
        fn EVP_PKEY_decrypt(ctx: *mut c_void, out: *mut u8, out_len: *mut usize, input: *const u8, in_len: usize) -> c_int;
        fn EVP_PKEY_CTX_set_rsa_oaep_md(ctx: *mut c_void, md: *const Md) -> c_int;
        fn EVP_PKEY_CTX_set_rsa_mgf1_md(ctx: *mut c_void, md: *const Md) -> c_int;
    }

    const NID_X9_62_PRIME256V1: c_int = 415;
    const NID_KEM: c_int = 970;
    const NID_MLKEM768: c_int = 989;
    const NID_MLKEM1024: c_int = 990;
    const POINT_CONVERSION_UNCOMPRESSED: c_int = 4;

    fn kem(name: &[u8]) -> Result<c_int, i64> {
        match name {
            b"ml-kem-768" => Ok(NID_MLKEM768),
            b"ml-kem-1024" => Ok(NID_MLKEM1024),
            _ => Err(UNSUPPORTED),
        }
    }

    /// A P-256 key pair: the 32-byte private scalar, then the 65-byte
    /// uncompressed public point.
    unsafe fn p256_keypair(job: &mut Job) -> Result<(), i64> {
        // SAFETY: the key is freed before returning; buffers are sized.
        unsafe {
            let key = EC_KEY_new_by_curve_name(NID_X9_62_PRIME256V1);
            if key.is_null() {
                return bad();
            }
            let (mut private, mut public) = ([0u8; 32], [0u8; 65]);
            let ok = EC_KEY_generate_key(key) == 1
                && BN_bn2bin_padded(private.as_mut_ptr(), 32, EC_KEY_get0_private_key(key)) == 1
                && EC_POINT_point2oct(
                    EC_KEY_get0_group(key),
                    EC_KEY_get0_public_key(key),
                    POINT_CONVERSION_UNCOMPRESSED,
                    public.as_mut_ptr(),
                    65,
                    core::ptr::null_mut(),
                ) == 65;
            EC_KEY_free(key);
            if !ok {
                return bad();
            }
            job.push(&private);
            job.push(&public);
            Ok(())
        }
    }

    /// The P-256 shared secret of a private scalar and a peer's
    /// uncompressed point: the point's x coordinate.
    unsafe fn p256_agree(job: &mut Job, private: &[u8], peer: &[u8]) -> Result<(), i64> {
        if private.len() != 32 || peer.len() != 65 || peer[0] != 4 {
            return bad();
        }
        // SAFETY: every object made is freed before returning.
        unsafe {
            let key = EC_KEY_new_by_curve_name(NID_X9_62_PRIME256V1);
            if key.is_null() {
                return bad();
            }
            let group = EC_KEY_get0_group(key);
            let scalar = BN_bin2bn(private.as_ptr(), 32, core::ptr::null_mut());
            let point = EC_POINT_new(group);
            let mut out = [0u8; 32];
            let ok = !scalar.is_null()
                && !point.is_null()
                && EC_KEY_set_private_key(key, scalar) == 1
                && EC_POINT_oct2point(group, point, peer.as_ptr(), 65, core::ptr::null_mut()) == 1
                && ECDH_compute_key(out.as_mut_ptr().cast(), 32, point, key, core::ptr::null()) == 32;
            if !point.is_null() {
                EC_POINT_free(point);
            }
            if !scalar.is_null() {
                BN_free(scalar);
            }
            EC_KEY_free(key);
            if !ok {
                return bad();
            }
            job.push(&out);
            Ok(())
        }
    }

    /// An ML-KEM key pair: the decapsulation key, then the encapsulation
    /// key, both in the raw encodings of FIPS 203.
    unsafe fn kem_keypair(job: &mut Job, nid: c_int) -> Result<(), i64> {
        // SAFETY: the context and key are freed before returning.
        unsafe {
            let ctx = EVP_PKEY_CTX_new_id(NID_KEM, core::ptr::null_mut());
            if ctx.is_null() {
                return bad();
            }
            let mut key = core::ptr::null_mut();
            let ok = EVP_PKEY_CTX_kem_set_params(ctx, nid) == 1
                && EVP_PKEY_keygen_init(ctx) == 1
                && EVP_PKEY_keygen(ctx, &mut key) == 1;
            EVP_PKEY_CTX_free(ctx);
            if !ok || key.is_null() {
                return bad();
            }
            let (mut private, mut public) = ([0u8; 3168], [0u8; 1568]);
            let (mut np, mut nq) = (private.len(), public.len());
            let ok = EVP_PKEY_get_raw_private_key(key, private.as_mut_ptr(), &mut np) == 1
                && EVP_PKEY_get_raw_public_key(key, public.as_mut_ptr(), &mut nq) == 1;
            EVP_PKEY_free(key);
            if !ok {
                return bad();
            }
            job.push(&private[..np]);
            job.push(&public[..nq]);
            Ok(())
        }
    }

    const EVP_PKEY_ED25519: c_int = 949;
    /// ML-DSA (FIPS 204): the key type, and the parameter set of ML-DSA-65.
    const EVP_PKEY_PQDSA: c_int = 993;
    const NID_MLDSA65: c_int = 995;
    const RSA_PKCS1_PSS_PADDING: c_int = 6;

    fn md(name: &[u8]) -> Result<*const Md, i64> {
        // SAFETY: these give static tables.
        unsafe {
            Ok(match name {
                // For `crypto.legacy` (old PostgreSQL passwords and the
                // Java key stores of `keystore-java`) alone.
                b"md5" => EVP_md5(),
                b"sha1" => EVP_sha1(),
                b"sha256" => EVP_sha256(),
                b"sha384" => EVP_sha384(),
                b"sha512" => EVP_sha512(),
                b"sha3-256" => EVP_sha3_256(),
                b"sha3-512" => EVP_sha3_512(),
                _ => return Err(UNSUPPORTED),
            })
        }
    }

    /// The key of a direction of a connection, ready to use, and its IV.
    struct RecordKey {
        ctx: *mut c_void,
        iv: [u8; 12],
    }

    impl RecordKey {
        /// The nonce of the record `number`.
        fn nonce(&self, number: u64) -> [u8; 12] {
            let mut nonce = self.iv;
            for (n, b) in nonce[4..].iter_mut().zip(number.to_be_bytes()) {
                *n ^= b;
            }
            nonce
        }
    }

    /// The `N` numbers in `a`, zero for those that are not there.
    fn numbers<const N: usize>(a: &[u8]) -> [usize; N] {
        let mut out = [0; N];
        for (n, part) in out.iter_mut().zip(a.split(|b| *b == b' ')) {
            *n = part.iter().fold(0usize, |v, b| v.wrapping_mul(10).wrapping_add(usize::from(b.wrapping_sub(b'0'))));
        }
        out
    }

    /// The operations on records: [`RECORD_KEY`] and those after it.
    pub fn record(op: i64, a: &[u8], b: &[u8]) -> Result<(Str, i64), i64> {
        // SAFETY: AWS-LC's functions take the lengths given; the key's
        // number is one that `RECORD_KEY` gave, which `crypto.dovy` keeps
        // to itself and drops once, when nothing uses it.
        unsafe {
            if op == RECORD_KEY {
                let kind = aead(a)?;
                let n = EVP_AEAD_key_length(kind);
                if b.len() != n + 12 || EVP_AEAD_nonce_length(kind) != 12 {
                    return Err(INVALID_DATA);
                }
                let ctx = EVP_AEAD_CTX_new(kind, b.as_ptr(), n, 0);
                if ctx.is_null() {
                    return Err(INVALID_DATA);
                }
                let mut iv = [0u8; 12];
                iv.copy_from_slice(&b[n..]);
                let key = crate::sys::alloc(size_of::<RecordKey>()).cast::<RecordKey>();
                key.write(RecordKey { ctx, iv });
                return Ok((crate::number_text(key as u64), 0));
            }
            let [key, number, kind] = numbers::<3>(a);
            if key == 0 {
                return Err(INVALID_DATA);
            }
            let key = key as *mut RecordKey;
            match op {
                SEAL_RECORDS => seal(&*key, number as u64, kind as u8, b),
                OPEN_RECORD => open(&*key, number as u64, b),
                _ => {
                    EVP_AEAD_CTX_free((*key).ctx);
                    crate::sys::dealloc(key.cast());
                    Ok((NOTHING, 0))
                }
            }
        }
    }

    /// `b` in records of the type `kind`, the first with the number `number`.
    ///
    /// # Safety
    /// The key is alive.
    unsafe fn seal(key: &RecordKey, mut number: u64, kind: u8, b: &[u8]) -> Result<(Str, i64), i64> {
        let block = crate::string_block(b.len() + b.len().div_ceil(MOST).max(1) * AROUND);
        let mut rest = b;
        let mut len = 0;
        loop {
            let (now, later) = rest.split_at(rest.len().min(MOST));
            let size = now.len() + 1 + 16;
            // Application data, of what was once version 1.2.
            let header = [23, 3, 3, (size >> 8) as u8, size as u8];
            let nonce = key.nonce(number);
            let mut tail = 0usize;
            // SAFETY: guaranteed by the caller; the block has room for the
            // records, of which this one takes 5 + `size` bytes at `len`.
            let ok = unsafe {
                let out = block.add(16 + len);
                core::ptr::copy_nonoverlapping(header.as_ptr(), out, 5);
                EVP_AEAD_CTX_seal_scatter(
                    key.ctx,
                    out.add(5),
                    out.add(5 + now.len()),
                    &mut tail,
                    17,
                    nonce.as_ptr(),
                    12,
                    now.as_ptr(),
                    now.len(),
                    &kind,
                    1,
                    header.as_ptr(),
                    5,
                )
            };
            if ok != 1 || tail != 17 {
                // SAFETY: nothing else has the block.
                unsafe { crate::dovy_rt_free_dead(block) };
                return Err(INVALID_DATA);
            }
            len += 5 + size;
            number += 1;
            rest = later;
            if rest.is_empty() {
                // SAFETY: `len` bytes of the block are written.
                return Ok((Str { ptr: unsafe { block.add(16) }, len }, 0));
            }
        }
    }

    /// What is in the record `b`, and its type.
    ///
    /// # Safety
    /// The key is alive.
    unsafe fn open(key: &RecordKey, number: u64, b: &[u8]) -> Result<(Str, i64), i64> {
        let Some((header, body)) = b.split_at_checked(5) else { return Err(INVALID_DATA) };
        let nonce = key.nonce(number);
        let block = crate::string_block(body.len());
        let mut n = 0usize;
        // SAFETY: guaranteed by the caller; the block has room for `body`,
        // and what is opened is shorter. Nothing else has it, and it is
        // freed where it is not given back.
        unsafe {
            let out = block.add(16);
            let ok = EVP_AEAD_CTX_open(
                key.ctx,
                out,
                &mut n,
                body.len(),
                nonce.as_ptr(),
                12,
                body.as_ptr(),
                body.len(),
                header.as_ptr(),
                5,
            );
            // The type is the last byte that is not zero.
            while ok == 1 && n > 0 && *out.add(n - 1) == 0 {
                n -= 1;
            }
            if ok != 1 || n == 0 {
                crate::dovy_rt_free_dead(block);
                return Err(if ok == 1 { UNSUPPORTED } else { INVALID_DATA });
            }
            let kind = i64::from(*out.add(n - 1));
            if n > 16 {
                return Ok((Str { ptr: out, len: n - 1 }, kind));
            }
            // Short texts are in no block.
            let bytes = core::slice::from_raw_parts(out, n - 1);
            let text = crate::new_str(n - 1, |dst| dst.copy_from_slice(bytes));
            crate::dovy_rt_free_dead(block);
            Ok((text, kind))
        }
    }

    fn aead(name: &[u8]) -> Result<*const Aead, i64> {
        // SAFETY: these give static tables.
        unsafe {
            Ok(match name {
                b"aes-128-gcm" => EVP_aead_aes_128_gcm(),
                b"aes-256-gcm" => EVP_aead_aes_256_gcm(),
                b"chacha20-poly1305" => EVP_aead_chacha20_poly1305(),
                _ => return Err(UNSUPPORTED),
            })
        }
    }

    /// The scheme of a signature algorithm: `ecdsa-sha256`, `rsa-pss-sha256`,
    /// `rsa-pkcs1-sha256`, `ed25519`, `ml-dsa-65`. The last two sign the
    /// message itself, with no digest of their caller's choosing.
    fn scheme(name: &[u8]) -> Result<(*const Md, bool), i64> {
        if name == b"ed25519" || name == b"ml-dsa-65" {
            return Ok((core::ptr::null(), false));
        }
        let (pss, hash) = if let Some(h) = name.strip_prefix(b"rsa-pss-") {
            (true, h)
        } else if let Some(h) = name.strip_prefix(b"rsa-pkcs1-") {
            (false, h)
        } else if let Some(h) = name.strip_prefix(b"ecdsa-") {
            (false, h)
        } else {
            return Err(UNSUPPORTED);
        };
        Ok((md(hash)?, pss))
    }

    /// Whether `key` is a key of the algorithm `name`, for the two that
    /// take no digest: nothing else tells an Ed25519 signature's check
    /// from an ML-DSA one's.
    unsafe fn fits(name: &[u8], key: *const Pkey) -> bool {
        // SAFETY: `key` is a live key.
        unsafe {
            match name {
                b"ed25519" => EVP_PKEY_id(key) == EVP_PKEY_ED25519,
                b"ml-dsa-65" => EVP_PKEY_id(key) == EVP_PKEY_PQDSA && EVP_PKEY_pqdsa_get_type(key) == NID_MLDSA65,
                _ => EVP_PKEY_id(key) != EVP_PKEY_ED25519 && EVP_PKEY_id(key) != EVP_PKEY_PQDSA,
            }
        }
    }

    fn bad<T>() -> Result<T, i64> {
        Err(INVALID_DATA)
    }

    const RSA_PKCS1_OAEP_PADDING: c_int = 4;

    /// RSA-OAEP with a hash for both the label and MGF1: `rsa-oaep-sha1`
    /// (what MySQL's `caching_sha2_password` uses) or `rsa-oaep-sha256`.
    /// `public` encrypts with a DER SubjectPublicKeyInfo, otherwise the
    /// private key's DER decrypts.
    unsafe fn rsa_oaep(job: &mut Job, alg: &[u8], key: &[u8], input: &[u8], public: bool) -> Result<(), i64> {
        let hash = alg.strip_prefix(b"rsa-oaep-").ok_or(UNSUPPORTED)?;
        let m = md(hash)?;
        // SAFETY: the buffers are valid for their lengths, and each AWS-LC
        // object made here is freed here.
        unsafe {
            let pkey = if public {
                let mut p = key.as_ptr();
                d2i_PUBKEY(core::ptr::null_mut(), &mut p, key.len() as _)
            } else {
                private_key(b"rsa", key)?
            };
            if pkey.is_null() {
                return bad();
            }
            let ctx = EVP_PKEY_CTX_new(pkey, core::ptr::null_mut());
            let mut ok = !ctx.is_null()
                && (if public { EVP_PKEY_encrypt_init(ctx) } else { EVP_PKEY_decrypt_init(ctx) }) == 1
                && EVP_PKEY_CTX_set_rsa_padding(ctx, RSA_PKCS1_OAEP_PADDING) == 1
                && EVP_PKEY_CTX_set_rsa_oaep_md(ctx, m) == 1
                && EVP_PKEY_CTX_set_rsa_mgf1_md(ctx, m) == 1;
            let mut n = 0usize;
            if ok {
                let size = |ctx, out: *mut u8, n: &mut usize| {
                    if public {
                        EVP_PKEY_encrypt(ctx, out, n, input.as_ptr(), input.len())
                    } else {
                        EVP_PKEY_decrypt(ctx, out, n, input.as_ptr(), input.len())
                    }
                };
                ok = size(ctx, core::ptr::null_mut(), &mut n) == 1;
                if ok {
                    job.reserve(n.max(1));
                    ok = size(ctx, job.out, &mut n) == 1;
                    if ok {
                        job.len = n;
                    }
                }
            }
            if !ctx.is_null() {
                EVP_PKEY_CTX_free(ctx);
            }
            EVP_PKEY_free(pkey);
            if !ok {
                return bad();
            }
        }
        Ok(())
    }

    pub fn run(job: &mut Job, alg: &[u8], f: [&[u8]; 4]) -> Result<(), i64> {
        // SAFETY: every buffer passed is valid for the length given with it.
        unsafe {
            match job.op {
                DIGEST => {
                    let m = md(alg)?;
                    let mut out = [0u8; 64];
                    let mut n = 0u32;
                    if EVP_Digest(f[0].as_ptr(), f[0].len(), out.as_mut_ptr(), &mut n, m, core::ptr::null_mut()) != 1 {
                        return bad();
                    }
                    job.push(&out[..n as usize]);
                }
                HMAC_OP => {
                    let m = md(alg)?;
                    let mut out = [0u8; 64];
                    let mut n = 0u32;
                    if HMAC(m, f[0].as_ptr(), f[0].len(), f[1].as_ptr(), f[1].len(), out.as_mut_ptr(), &mut n).is_null()
                    {
                        return bad();
                    }
                    job.push(&out[..n as usize]);
                }
                HKDF_EXTRACT => {
                    let m = md(alg)?;
                    let mut out = [0u8; 64];
                    let mut n = 0usize;
                    if HKDF_extract(out.as_mut_ptr(), &mut n, m, f[1].as_ptr(), f[1].len(), f[0].as_ptr(), f[0].len())
                        != 1
                    {
                        return bad();
                    }
                    job.push(&out[..n]);
                }
                PBKDF2 => {
                    let m = md(alg)?;
                    let number = |b: &[u8]| core::str::from_utf8(b).ok().and_then(|s| s.parse::<usize>().ok());
                    let iterations = number(f[2]).ok_or(INVALID_DATA)?;
                    let n = number(f[3]).ok_or(INVALID_DATA)?;
                    if iterations == 0 || iterations > u32::MAX as usize || n == 0 || n > 1024 {
                        return bad();
                    }
                    job.reserve(n);
                    if PKCS5_PBKDF2_HMAC(
                        f[0].as_ptr(),
                        f[0].len(),
                        f[1].as_ptr(),
                        f[1].len(),
                        iterations as u32,
                        m,
                        n,
                        job.out,
                    ) != 1
                    {
                        return bad();
                    }
                    job.len = n;
                }
                HEADER_MASK => {
                    // QUIC's header protection (RFC 9001, 5.4): five bytes
                    // of mask from a 16-byte sample of the ciphertext, by
                    // AES on one block or by ChaCha20 with the sample's first
                    // four bytes as the counter and the rest as the nonce.
                    let (key, sample) = (f[0], f[1]);
                    if sample.len() != 16 {
                        return bad();
                    }
                    let mut out = [0u8; 16];
                    match alg {
                        b"aes-128" | b"aes-256" => {
                            if key.len() * 8 != if alg == b"aes-128" { 128 } else { 256 } {
                                return bad();
                            }
                            // AES_KEY: 60 round-key words and the rounds.
                            let mut schedule = [0u32; 61];
                            let ks = schedule.as_mut_ptr().cast::<c_void>();
                            if AES_set_encrypt_key(key.as_ptr(), key.len() as u32 * 8, ks) != 0 {
                                return bad();
                            }
                            AES_encrypt(sample.as_ptr(), out.as_mut_ptr(), ks);
                        }
                        b"chacha20" => {
                            if key.len() != 32 {
                                return bad();
                            }
                            let counter = u32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]);
                            let zeros = [0u8; 5];
                            CRYPTO_chacha_20(
                                out.as_mut_ptr(),
                                zeros.as_ptr(),
                                5,
                                key.as_ptr(),
                                sample[4..].as_ptr(),
                                counter,
                            );
                        }
                        _ => return Err(UNSUPPORTED),
                    }
                    job.push(&out[..5]);
                }
                CIPHER => {
                    // `aes-256-cbc-decrypt`: a block cipher in CBC mode with
                    // PKCS#7 padding, for the formats that still use one.
                    let (base, enc) = if let Some(b) = alg.strip_suffix(b"-encrypt") {
                        (b, 1)
                    } else if let Some(b) = alg.strip_suffix(b"-decrypt") {
                        (b, 0)
                    } else {
                        return Err(UNSUPPORTED);
                    };
                    let cipher = match base {
                        b"aes-128-cbc" => EVP_aes_128_cbc(),
                        b"aes-192-cbc" => EVP_aes_192_cbc(),
                        b"aes-256-cbc" => EVP_aes_256_cbc(),
                        b"des-ede3-cbc" => EVP_des_ede3_cbc(),
                        _ => return Err(UNSUPPORTED),
                    };
                    let (key, iv, input) = (f[0], f[1], f[2]);
                    if key.len() != EVP_CIPHER_key_length(cipher) as usize
                        || iv.len() != EVP_CIPHER_iv_length(cipher) as usize
                        || input.len() > i32::MAX as usize / 2
                    {
                        return bad();
                    }
                    let ctx = EVP_CIPHER_CTX_new();
                    if ctx.is_null() {
                        return bad();
                    }
                    let block = EVP_CIPHER_block_size(cipher) as usize;
                    job.reserve(input.len() + block);
                    let mut written: c_int = 0;
                    let mut last: c_int = 0;
                    let ok = EVP_CipherInit_ex(ctx, cipher, core::ptr::null_mut(), key.as_ptr(), iv.as_ptr(), enc) == 1
                        && EVP_CipherUpdate(ctx, job.out, &mut written, input.as_ptr(), input.len() as c_int) == 1
                        && EVP_CipherFinal_ex(ctx, job.out.add(written as usize), &mut last) == 1;
                    EVP_CIPHER_CTX_free(ctx);
                    if !ok {
                        return bad();
                    }
                    job.len = (written + last) as usize;
                }
                HKDF_EXPAND => {
                    let m = md(alg)?;
                    let n =
                        core::str::from_utf8(f[2]).ok().and_then(|s| s.parse::<usize>().ok()).ok_or(INVALID_DATA)?;
                    if n > 255 * EVP_MD_size(m) {
                        return bad();
                    }
                    job.reserve(n);
                    if HKDF_expand(job.out, n, m, f[0].as_ptr(), f[0].len(), f[1].as_ptr(), f[1].len()) != 1 {
                        return bad();
                    }
                    job.len = n;
                }
                SEAL | OPEN => {
                    let a = aead(alg)?;
                    let (key, nonce, input, ad) = (f[0], f[1], f[2], f[3]);
                    if key.len() != EVP_AEAD_key_length(a) || nonce.len() != EVP_AEAD_nonce_length(a) {
                        return bad();
                    }
                    let ctx = EVP_AEAD_CTX_new(a, key.as_ptr(), key.len(), 0);
                    if ctx.is_null() {
                        return bad();
                    }
                    let max = input.len() + EVP_AEAD_max_overhead(a);
                    job.reserve(max.max(1));
                    let mut n = 0usize;
                    let call = if job.op == SEAL { EVP_AEAD_CTX_seal } else { EVP_AEAD_CTX_open };
                    let ok = call(
                        ctx,
                        job.out,
                        &mut n,
                        max,
                        nonce.as_ptr(),
                        nonce.len(),
                        input.as_ptr(),
                        input.len(),
                        ad.as_ptr(),
                        ad.len(),
                    );
                    EVP_AEAD_CTX_free(ctx);
                    if ok != 1 {
                        return bad();
                    }
                    job.len = n;
                }
                RANDOM => {
                    let n =
                        core::str::from_utf8(f[0]).ok().and_then(|s| s.parse::<usize>().ok()).ok_or(INVALID_DATA)?;
                    job.reserve(n.max(1));
                    if RAND_bytes(job.out, n) != 1 {
                        return bad();
                    }
                    job.len = n;
                }
                // Key pairs and agreement name their algorithm; X25519
                // when none is named.
                X25519_KEYPAIR if alg == b"p-256" => p256_keypair(job)?,
                X25519_KEYPAIR if alg.starts_with(b"ml-kem-") => kem_keypair(job, kem(alg)?)?,
                X25519_AGREE if alg == b"p-256" => p256_agree(job, f[0], f[1])?,
                X25519_KEYPAIR | X25519_AGREE if !alg.is_empty() && alg != b"x25519" => return Err(UNSUPPORTED),
                ENCRYPT => rsa_oaep(job, alg, f[0], f[1], true)?,
                DECRYPT => rsa_oaep(job, alg, f[0], f[1], false)?,
                ENCAPSULATE => {
                    // A random secret for the holder of the encapsulation
                    // key: the ciphertext, then the secret.
                    let nid = kem(alg)?;
                    let key = EVP_PKEY_kem_new_raw_public_key(nid, f[0].as_ptr(), f[0].len());
                    if key.is_null() {
                        return bad();
                    }
                    let ctx = EVP_PKEY_CTX_new(key, core::ptr::null_mut());
                    let (mut ct, mut ss) = ([0u8; 1568], [0u8; 32]);
                    let (mut nc, mut ns) = (ct.len(), ss.len());
                    let ok = !ctx.is_null()
                        && EVP_PKEY_encapsulate(ctx, ct.as_mut_ptr(), &mut nc, ss.as_mut_ptr(), &mut ns) == 1;
                    if !ctx.is_null() {
                        EVP_PKEY_CTX_free(ctx);
                    }
                    EVP_PKEY_free(key);
                    if !ok {
                        return bad();
                    }
                    job.push(&ct[..nc]);
                    job.push(&ss[..ns]);
                }
                DECAPSULATE => {
                    let nid = kem(alg)?;
                    let key = EVP_PKEY_kem_new_raw_secret_key(nid, f[0].as_ptr(), f[0].len());
                    if key.is_null() {
                        return bad();
                    }
                    let ctx = EVP_PKEY_CTX_new(key, core::ptr::null_mut());
                    let mut ss = [0u8; 32];
                    let mut ns = ss.len();
                    let ok = !ctx.is_null()
                        && EVP_PKEY_decapsulate(ctx, ss.as_mut_ptr(), &mut ns, f[1].as_ptr(), f[1].len()) == 1;
                    if !ctx.is_null() {
                        EVP_PKEY_CTX_free(ctx);
                    }
                    EVP_PKEY_free(key);
                    if !ok {
                        return bad();
                    }
                    job.push(&ss[..ns]);
                }
                X25519_KEYPAIR => {
                    let (mut public, mut private) = ([0u8; 32], [0u8; 32]);
                    X25519_keypair(public.as_mut_ptr(), private.as_mut_ptr());
                    job.push(&private);
                    job.push(&public);
                }
                X25519_AGREE => {
                    if f[0].len() != 32 || f[1].len() != 32 {
                        return bad();
                    }
                    let mut out = [0u8; 32];
                    if X25519(out.as_mut_ptr(), f[0].as_ptr(), f[1].as_ptr()) != 1 {
                        return bad();
                    }
                    job.push(&out);
                }
                ED25519_KEYPAIR if alg == b"ml-dsa-65" => {
                    // A new ML-DSA-65 key, as its PKCS #8 encoding.
                    let ctx = EVP_PKEY_CTX_new_id(EVP_PKEY_PQDSA, core::ptr::null_mut());
                    let mut key = core::ptr::null_mut();
                    let made = !ctx.is_null()
                        && EVP_PKEY_CTX_pqdsa_set_params(ctx, NID_MLDSA65) == 1
                        && EVP_PKEY_keygen_init(ctx) == 1
                        && EVP_PKEY_keygen(ctx, &mut key) == 1;
                    EVP_PKEY_CTX_free(ctx);
                    if !made || key.is_null() {
                        return bad();
                    }
                    let info = EVP_PKEY2PKCS8(key);
                    EVP_PKEY_free(key);
                    if info.is_null() {
                        return bad();
                    }
                    let mut out = core::ptr::null_mut();
                    let n = i2d_PKCS8_PRIV_KEY_INFO(info, &mut out);
                    PKCS8_PRIV_KEY_INFO_free(info);
                    if n <= 0 {
                        return bad();
                    }
                    job.push(core::slice::from_raw_parts(out, n as usize));
                    OPENSSL_free(out.cast());
                }
                ED25519_KEYPAIR => {
                    let (mut public, mut private) = ([0u8; 32], [0u8; 64]);
                    ED25519_keypair(public.as_mut_ptr(), private.as_mut_ptr());
                    // The seed: the first half of AWS-LC's private key.
                    job.push(&private[..32]);
                    job.push(&public);
                }
                SIGN => {
                    let (m, pss) = scheme(alg)?;
                    let key = private_key(alg, f[0])?;
                    let ctx = EVP_MD_CTX_new();
                    let mut pctx = core::ptr::null_mut();
                    let mut ok =
                        fits(alg, key) && EVP_DigestSignInit(ctx, &mut pctx, m, core::ptr::null_mut(), key) == 1;
                    if ok && pss {
                        ok = EVP_PKEY_CTX_set_rsa_padding(pctx, RSA_PKCS1_PSS_PADDING) == 1
                            && EVP_PKEY_CTX_set_rsa_pss_saltlen(pctx, -1) == 1;
                    }
                    let mut n = 0usize;
                    ok = ok && EVP_DigestSign(ctx, core::ptr::null_mut(), &mut n, f[1].as_ptr(), f[1].len()) == 1;
                    if ok {
                        job.reserve(n.max(1));
                        ok = EVP_DigestSign(ctx, job.out, &mut n, f[1].as_ptr(), f[1].len()) == 1;
                        job.len = if ok { n } else { 0 };
                    }
                    EVP_MD_CTX_free(ctx);
                    EVP_PKEY_free(key);
                    if !ok {
                        return bad();
                    }
                }
                VERIFY => {
                    let (m, pss) = scheme(alg)?;
                    let mut p = f[0].as_ptr();
                    let key = d2i_PUBKEY(core::ptr::null_mut(), &mut p, f[0].len() as _);
                    if key.is_null() {
                        return bad();
                    }
                    let ctx = EVP_MD_CTX_new();
                    let mut pctx = core::ptr::null_mut();
                    let mut ok =
                        fits(alg, key) && EVP_DigestVerifyInit(ctx, &mut pctx, m, core::ptr::null_mut(), key) == 1;
                    if ok && pss {
                        ok = EVP_PKEY_CTX_set_rsa_padding(pctx, RSA_PKCS1_PSS_PADDING) == 1
                            && EVP_PKEY_CTX_set_rsa_pss_saltlen(pctx, -1) == 1;
                    }
                    ok = ok && EVP_DigestVerify(ctx, f[2].as_ptr(), f[2].len(), f[1].as_ptr(), f[1].len()) == 1;
                    EVP_MD_CTX_free(ctx);
                    EVP_PKEY_free(key);
                    job.push(if ok { b"1" } else { b"0" });
                }
                PUBLIC_KEY => {
                    // The SubjectPublicKeyInfo of a private key.
                    let key = private_key(alg, f[0])?;
                    let mut out = core::ptr::null_mut();
                    let n = if fits(alg, key) { i2d_PUBKEY(key, &mut out) } else { 0 };
                    EVP_PKEY_free(key);
                    if n <= 0 {
                        return bad();
                    }
                    job.push(core::slice::from_raw_parts(out, n as usize));
                    OPENSSL_free(out.cast());
                }
                _ => return Err(UNSUPPORTED),
            }
        }
        Ok(())
    }

    /// A private key: a PKCS #8 or traditional DER encoding, or for Ed25519
    /// also its 32-byte seed.
    unsafe fn private_key(alg: &[u8], der: &[u8]) -> Result<*mut Pkey, i64> {
        // SAFETY: `der` is valid for its length.
        let key = unsafe {
            if alg == b"ed25519" && der.len() == 32 {
                EVP_PKEY_new_raw_private_key(EVP_PKEY_ED25519, core::ptr::null_mut(), der.as_ptr(), 32)
            } else {
                let mut p = der.as_ptr();
                d2i_AutoPrivateKey(core::ptr::null_mut(), &mut p, der.len() as _)
            }
        };
        if key.is_null() { Err(INVALID_DATA) } else { Ok(key) }
    }
}

#[cfg(not(feature = "crypto"))]
mod imp {
    use super::*;

    pub fn run(_: &mut Job, _: &[u8], _: [&[u8]; 4]) -> Result<(), i64> {
        Err(UNSUPPORTED)
    }

    pub fn record(_: i64, _: &[u8], _: &[u8]) -> Result<(Str, i64), i64> {
        Err(UNSUPPORTED)
    }
}
