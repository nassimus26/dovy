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

use crate::fs::Job;

pub const FIRST: i64 = 60;
pub const LAST: i64 = 79;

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

/// What failed: data that does not authenticate or parse, or an algorithm
/// this build does not have.
const INVALID_DATA: i64 = 7;
const UNSUPPORTED: i64 = 8;

/// Whether `op` is one of these.
pub fn owns(op: i64) -> bool {
    (FIRST..=LAST).contains(&op)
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
        fn EVP_sha1() -> *const Md;
        fn EVP_md5() -> *const Md;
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
    }

    const EVP_PKEY_ED25519: c_int = 949;
    const RSA_PKCS1_PSS_PADDING: c_int = 6;

    fn md(name: &[u8]) -> Result<*const Md, i64> {
        // SAFETY: these give static tables.
        unsafe {
            Ok(match name {
                // For `crypto.legacy` alone.
                b"sha1" => EVP_sha1(),
                // For the Java key stores of `keystore-java` alone.
                b"md5" => EVP_md5(),
                b"sha256" => EVP_sha256(),
                b"sha384" => EVP_sha384(),
                b"sha512" => EVP_sha512(),
                b"sha3-256" => EVP_sha3_256(),
                b"sha3-512" => EVP_sha3_512(),
                _ => return Err(UNSUPPORTED),
            })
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
    /// `rsa-pkcs1-sha256`, `ed25519`.
    fn scheme(name: &[u8]) -> Result<(*const Md, bool), i64> {
        if name == b"ed25519" {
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

    fn bad<T>() -> Result<T, i64> {
        Err(INVALID_DATA)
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
                    if PKCS5_PBKDF2_HMAC(f[0].as_ptr(), f[0].len(), f[1].as_ptr(), f[1].len(), iterations as u32, m, n, job.out) != 1 {
                        return bad();
                    }
                    job.len = n;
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
                    let mut ok = EVP_DigestSignInit(ctx, &mut pctx, m, core::ptr::null_mut(), key) == 1;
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
                    let mut ok = EVP_DigestVerifyInit(ctx, &mut pctx, m, core::ptr::null_mut(), key) == 1;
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
                    let n = i2d_PUBKEY(key, &mut out);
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
}
