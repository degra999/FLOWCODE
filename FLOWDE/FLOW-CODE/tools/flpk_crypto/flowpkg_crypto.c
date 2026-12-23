/*
 * FlowCode FLPK v2 Crypto-Agile Signing, Verification & PQC Self-Test Tool
 * Phase 5 Steps 5.4, 5.6, and 5.7
 *
 * Uses audited libraries exclusively:
 *   - libsodium 1.0.18: Ed25519, X25519, ChaCha20-Poly1305-IETF, Argon2id, SHA-256
 *   - liboqs    0.17.0: FIPS 203 ML-KEM-768, FIPS 204 ML-DSA-65, FIPS 205 SLH-DSA-pure-SHA2-128s
 *
 * No hand-rolled cryptographic or post-quantum math.
 * All secret buffers are cleared with non-elidable sodium_memzero().
 * All tag/digest/ID comparisons use constant-time sodium_memcmp().
 */

#define _POSIX_C_SOURCE 200809L

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <sodium.h>
#ifndef FLOWPKG_NO_OQS
#include <oqs/oqs.h>
#endif

#define SIG_ALG_UNSIGNED              0u
#define SIG_ALG_ED25519               1u
#define SIG_ALG_HYBRID_ED25519_MLDSA  2u
#define SIG_ALG_HYBRID_ED25519_SLHDSA 3u

#define FLPK_V2_TRAILER_FIXED 44u /* hash_alg(2)+dig_len(2)+sha256(32)+sig_alg(2)+kid_len(2)+sig_len(4) */
#define FNV_OFFSET 0xcbf29ce484222325ULL
#define FNV_PRIME  0x0100000001b3ULL

static uint64_t fnv1a64(const uint8_t *buf, size_t len) {
    uint64_t h = FNV_OFFSET;
    for (size_t i = 0; i < len; i++) {
        h ^= (uint64_t)buf[i];
        h *= FNV_PRIME;
    }
    return h;
}

static uint16_t rd_u16(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static uint32_t rd_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t rd_u64(const uint8_t *p) {
    uint64_t v = 0;
    for (size_t i = 0; i < 8; i++) {
        v |= ((uint64_t)p[i]) << (i * 8);
    }
    return v;
}

static void wr_u16(uint8_t *p, uint16_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
}

static void wr_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v & 0xFFu);
    p[1] = (uint8_t)((v >> 8) & 0xFFu);
    p[2] = (uint8_t)((v >> 16) & 0xFFu);
    p[3] = (uint8_t)((v >> 24) & 0xFFu);
}

static void wr_u64(uint8_t *p, uint64_t v) {
    for (size_t i = 0; i < 8; i++) {
        p[i] = (uint8_t)((v >> (i * 8)) & 0xFFu);
    }
}

static uint8_t *read_file_all(const char *path, size_t *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return NULL;
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return NULL; }
    long sz = ftell(f);
    if (sz < 0 || (size_t)sz > (128u * 1024u * 1024u)) { fclose(f); return NULL; }
    if (fseek(f, 0, SEEK_SET) != 0) { fclose(f); return NULL; }
    uint8_t *buf = malloc((size_t)sz > 0 ? (size_t)sz : 1u);
    if (!buf) { fclose(f); return NULL; }
    if (sz > 0 && fread(buf, 1, (size_t)sz, f) != (size_t)sz) {
        free(buf);
        fclose(f);
        return NULL;
    }
    fclose(f);
    *out_len = (size_t)sz;
    return buf;
}

static int write_file_all(const char *path, const uint8_t *buf, size_t len) {
    FILE *f = fopen(path, "wb");
    if (!f) return -1;
    if (len > 0 && fwrite(buf, 1, len, f) != len) {
        fclose(f);
        return -1;
    }
    return fclose(f) == 0 ? 0 : -1;
}

static int hex_decode(const char *hex, uint8_t *out, size_t out_len) {
    if (strlen(hex) != out_len * 2) return -1;
    size_t bin_len = 0;
    return sodium_hex2bin(out, out_len, hex, out_len * 2, NULL, &bin_len, NULL) == 0 && bin_len == out_len ? 0 : -1;
}

/* RFC 8032 Section 7.1 Ed25519 Known-Answer Test vectors (TEST 1 & TEST 2) */
static int verify_rfc8032_kats(void) {
    const char *t1_sk_seed = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
    const char *t1_pk_hex  = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    const char *t1_sig_hex =
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b";

    const char *t2_sk_seed = "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb";
    const char *t2_pk_hex  = "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";
    const uint8_t t2_msg[1] = { 0x72u };
    const char *t2_sig_hex =
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da"
        "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00";

    uint8_t seed[32], pk[crypto_sign_ed25519_PUBLICKEYBYTES], sk[crypto_sign_ed25519_SECRETKEYBYTES];
    uint8_t exp_pk[32], exp_sig[64], sig[crypto_sign_ed25519_BYTES];
    unsigned long long sig_len = 0;

    /* Test 1 (empty message) */
    if (hex_decode(t1_sk_seed, seed, 32) != 0 || hex_decode(t1_pk_hex, exp_pk, 32) != 0 || hex_decode(t1_sig_hex, exp_sig, 64) != 0)
        return -1;
    crypto_sign_ed25519_seed_keypair(pk, sk, seed);
    if (sodium_memcmp(pk, exp_pk, 32) != 0) return -2;
    crypto_sign_ed25519_detached(sig, &sig_len, (const uint8_t *)"", 0, sk);
    if (sig_len != 64 || sodium_memcmp(sig, exp_sig, 64) != 0) return -3;
    if (crypto_sign_ed25519_verify_detached(sig, (const uint8_t *)"", 0, pk) != 0) return -4;

    /* Test 2 (1-byte message 0x72) */
    if (hex_decode(t2_sk_seed, seed, 32) != 0 || hex_decode(t2_pk_hex, exp_pk, 32) != 0 || hex_decode(t2_sig_hex, exp_sig, 64) != 0)
        return -5;
    crypto_sign_ed25519_seed_keypair(pk, sk, seed);
    if (sodium_memcmp(pk, exp_pk, 32) != 0) return -6;
    crypto_sign_ed25519_detached(sig, &sig_len, t2_msg, 1, sk);
    if (sig_len != 64 || sodium_memcmp(sig, exp_sig, 64) != 0) return -7;
    if (crypto_sign_ed25519_verify_detached(sig, t2_msg, 1, pk) != 0) return -8;
    /* Flip 1 bit -> must reject */
    sig[0] ^= 0x01u;
    if (crypto_sign_ed25519_verify_detached(sig, t2_msg, 1, pk) == 0) return -9;

    sodium_memzero(seed, sizeof(seed));
    sodium_memzero(sk, sizeof(sk));
    return 0;
}

static int run_pqc_self_test(void) {
    if (sodium_init() < 0) return 1;

    /* 1. RFC 8032 Ed25519 KATs */
    int kat = verify_rfc8032_kats();
    if (kat != 0) {
        fprintf(stderr, "RFC8032_KAT_FAIL code=%d\n", kat);
        return 1;
    }
    printf("RFC8032_ED25519_KATS=OK\n");

    /* 2. Phase 5.6: 256-bit ChaCha20-Poly1305 AEAD */
    uint8_t aead_key[crypto_aead_chacha20poly1305_ietf_KEYBYTES];
    uint8_t aead_nonce[crypto_aead_chacha20poly1305_ietf_NPUBBYTES];
    const uint8_t pt[] = "FloworkOS-256bit-AEAD-check";
    uint8_t ct[sizeof(pt) + crypto_aead_chacha20poly1305_ietf_ABYTES];
    uint8_t dec[sizeof(pt)];
    unsigned long long ct_len = 0, dec_len = 0;
    randombytes_buf(aead_key, sizeof(aead_key));
    randombytes_buf(aead_nonce, sizeof(aead_nonce));
    if (crypto_aead_chacha20poly1305_ietf_encrypt(ct, &ct_len, pt, sizeof(pt), NULL, 0, NULL, aead_nonce, aead_key) != 0) return 1;
    if (crypto_aead_chacha20poly1305_ietf_decrypt(dec, &dec_len, NULL, ct, ct_len, NULL, 0, aead_nonce, aead_key) != 0) return 1;
    if (dec_len != sizeof(pt) || sodium_memcmp(dec, pt, sizeof(pt)) != 0) return 1;
    ct[0] ^= 0x80u;
    if (crypto_aead_chacha20poly1305_ietf_decrypt(dec, &dec_len, NULL, ct, ct_len, NULL, 0, aead_nonce, aead_key) == 0) return 1;
    sodium_memzero(aead_key, sizeof(aead_key));
    printf("CHACHA20_POLY1305_256=OK\n");

    /* 3. Phase 5.6: Argon2id KDF (interactive params for fast unit test) */
    uint8_t salt[crypto_pwhash_SALTBYTES];
    uint8_t derived1[32], derived2[32];
    randombytes_buf(salt, sizeof(salt));
    if (crypto_pwhash(derived1, 32, "flowcode-test-pass", 18, salt,
                      crypto_pwhash_OPSLIMIT_INTERACTIVE,
                      crypto_pwhash_MEMLIMIT_INTERACTIVE,
                      crypto_pwhash_ALG_ARGON2ID13) != 0) return 1;
    if (crypto_pwhash(derived2, 32, "flowcode-test-pass", 18, salt,
                      crypto_pwhash_OPSLIMIT_INTERACTIVE,
                      crypto_pwhash_MEMLIMIT_INTERACTIVE,
                      crypto_pwhash_ALG_ARGON2ID13) != 0) return 1;
    if (sodium_memcmp(derived1, derived2, 32) != 0) return 1;
    sodium_memzero(derived1, sizeof(derived1));
    sodium_memzero(derived2, sizeof(derived2));
    printf("ARGON2ID_KDF=OK\n");

#ifndef FLOWPKG_NO_OQS
    /* 4. Phase 5.6: Hybrid X25519 + ML-KEM-768 (FIPS 203) Key Exchange */
    OQS_KEM *kem = OQS_KEM_new(OQS_KEM_alg_ml_kem_768);
    if (!kem) return 1;
    uint8_t x_sk_a[32], x_pk_a[32], x_sk_b[32], x_pk_b[32], x_ss_a[32], x_ss_b[32];
    crypto_box_keypair(x_pk_a, x_sk_a);
    crypto_box_keypair(x_pk_b, x_sk_b);
    if (crypto_scalarmult(x_ss_a, x_sk_a, x_pk_b) != 0) return 1;
    if (crypto_scalarmult(x_ss_b, x_sk_b, x_pk_a) != 0) return 1;
    uint8_t *pq_pk = malloc(kem->length_public_key);
    uint8_t *pq_sk = malloc(kem->length_secret_key);
    uint8_t *pq_ct = malloc(kem->length_ciphertext);
    uint8_t *pq_ss_a = malloc(kem->length_shared_secret);
    uint8_t *pq_ss_b = malloc(kem->length_shared_secret);
    if (!pq_pk || !pq_sk || !pq_ct || !pq_ss_a || !pq_ss_b) return 1;
    if (OQS_KEM_keypair(kem, pq_pk, pq_sk) != OQS_SUCCESS) return 1;
    if (OQS_KEM_encaps(kem, pq_ct, pq_ss_b, pq_pk) != OQS_SUCCESS) return 1;
    if (OQS_KEM_decaps(kem, pq_ss_a, pq_ct, pq_sk) != OQS_SUCCESS) return 1;
    /* Combine both shared secrets with SHA-256 */
    uint8_t comb_a[32], comb_b[32];
    crypto_hash_sha256_state st;
    crypto_hash_sha256_init(&st);
    crypto_hash_sha256_update(&st, x_ss_a, 32);
    crypto_hash_sha256_update(&st, pq_ss_a, kem->length_shared_secret);
    crypto_hash_sha256_final(&st, comb_a);
    crypto_hash_sha256_init(&st);
    crypto_hash_sha256_update(&st, x_ss_b, 32);
    crypto_hash_sha256_update(&st, pq_ss_b, kem->length_shared_secret);
    crypto_hash_sha256_final(&st, comb_b);
    if (sodium_memcmp(comb_a, comb_b, 32) != 0) return 1;
    sodium_memzero(x_sk_a, 32); sodium_memzero(x_sk_b, 32);
    sodium_memzero(x_ss_a, 32); sodium_memzero(x_ss_b, 32);
    sodium_memzero(pq_sk, kem->length_secret_key);
    sodium_memzero(pq_ss_a, kem->length_shared_secret);
    sodium_memzero(pq_ss_b, kem->length_shared_secret);
    sodium_memzero(comb_a, 32); sodium_memzero(comb_b, 32);
    free(pq_pk); free(pq_sk); free(pq_ct); free(pq_ss_a); free(pq_ss_b);
    OQS_KEM_free(kem);
    printf("HYBRID_X25519_ML_KEM_768=OK\n");
#else
    printf("HYBRID_X25519_ML_KEM_768=SKIPPED_NO_OQS\n");
#endif

    return 0;
}

#ifdef FLOWPKG_NO_OQS
typedef void OQS_SIG;
static const char *pqc_sig_alg_name(uint16_t alg_id) { (void)alg_id; return NULL; }
static OQS_SIG *OQS_SIG_new(const char *name) { (void)name; return NULL; }
static void OQS_SIG_free(OQS_SIG *s) { (void)s; }
#else
static const char *pqc_sig_alg_name(uint16_t alg_id) {
    if (alg_id == SIG_ALG_HYBRID_ED25519_MLDSA) return OQS_SIG_alg_ml_dsa_65;
    if (alg_id == SIG_ALG_HYBRID_ED25519_SLHDSA) return OQS_SIG_alg_slh_dsa_pure_sha2_128s;
    return NULL;
}
#endif

/* Sign an unsigned FLPK v2 package using Ed25519 (1), Hybrid Ed25519+ML-DSA-65 (2), or Hybrid Ed25519+SLH-DSA (3).
 * Also writes the ephemeral or generated public key bundle to pub_out for verification. */
static int cmd_sign_demo(uint16_t alg_id, const char *in_pkg, const char *out_pkg, const char *out_pub) {
    if (sodium_init() < 0) return 1;
    if (alg_id < 1u || alg_id > 3u) {
        fprintf(stderr, "unsupported sig_alg_id=%u (expected 1, 2, or 3)\n", (unsigned)alg_id);
        return 1;
    }

    size_t raw_len = 0;
    uint8_t *raw = read_file_all(in_pkg, &raw_len);
    if (!raw || raw_len < 66u) { free(raw); fprintf(stderr, "invalid input FLPK v2\n"); return 1; }
    if (memcmp(raw, "FLPK", 4) != 0 || rd_u16(raw + 4) != 2u || rd_u16(raw + 6) != 1u) {
        free(raw); fprintf(stderr, "expected FLPK v2 ABI v1\n"); return 1;
    }
    size_t payload_len = raw_len - 8u;
    if (rd_u64(raw + payload_len) != fnv1a64(raw, payload_len)) {
        free(raw); fprintf(stderr, "input FNV-1a64 mismatch\n"); return 1;
    }
    size_t body_len = payload_len - FLPK_V2_TRAILER_FIXED;
    if (rd_u16(raw + body_len) != 1u || rd_u16(raw + body_len + 2) != 32u || rd_u16(raw + body_len + 36) != 0u) {
        free(raw); fprintf(stderr, "expected unsigned FLPK v2 with SHA-256 digest\n"); return 1;
    }

    uint8_t sha[32];
    crypto_hash_sha256(sha, raw, body_len);
    if (sodium_memcmp(sha, raw + body_len + 4, 32) != 0) {
        free(raw); fprintf(stderr, "input SHA-256 mismatch\n"); return 1;
    }

    uint8_t ed_pk[crypto_sign_ed25519_PUBLICKEYBYTES];
    uint8_t ed_sk[crypto_sign_ed25519_SECRETKEYBYTES];
    uint8_t ed_sig[crypto_sign_ed25519_BYTES];
    unsigned long long ed_sig_len = 0;
    crypto_sign_ed25519_keypair(ed_pk, ed_sk);
    crypto_sign_ed25519_detached(ed_sig, &ed_sig_len, sha, 32, ed_sk);

    OQS_SIG *pq = NULL;
    uint8_t *pq_pk = NULL, *pq_sk = NULL, *pq_sig = NULL;
    size_t pq_pk_len = 0, pq_sig_len = 0;
    if (alg_id >= 2u) {
#ifdef FLOWPKG_NO_OQS
        fprintf(stderr, "unsupported sig_alg_id=%u (liboqs not linked)\n", (unsigned)alg_id);
        sodium_memzero(ed_sk, sizeof(ed_sk)); free(raw); return 1;
#else
        pq = OQS_SIG_new(pqc_sig_alg_name(alg_id));
        if (!pq) { free(raw); return 1; }
        pq_pk = malloc(pq->length_public_key);
        pq_sk = malloc(pq->length_secret_key);
        pq_sig = malloc(pq->length_signature);
        if (!pq_pk || !pq_sk || !pq_sig) { free(raw); return 1; }
        if (OQS_SIG_keypair(pq, pq_pk, pq_sk) != OQS_SUCCESS) { free(raw); return 1; }
        if (OQS_SIG_sign(pq, pq_sig, &pq_sig_len, sha, 32, pq_sk) != OQS_SUCCESS) { free(raw); return 1; }
        pq_pk_len = pq->length_public_key;
        sodium_memzero(pq_sk, pq->length_secret_key);
        free(pq_sk);
        pq_sk = NULL;
#endif
    }
    sodium_memzero(ed_sk, sizeof(ed_sk));

    /* key_id = first 8 bytes of SHA-256(ed_pk || pq_pk) */
    uint8_t kid_hash[32];
    crypto_hash_sha256_state ks;
    crypto_hash_sha256_init(&ks);
    crypto_hash_sha256_update(&ks, ed_pk, sizeof(ed_pk));
    if (pq_pk_len > 0) crypto_hash_sha256_update(&ks, pq_pk, pq_pk_len);
    crypto_hash_sha256_final(&ks, kid_hash);
    const uint16_t kid_len = 8u;

    uint32_t total_sig_len = (uint32_t)(ed_sig_len + pq_sig_len);
    size_t out_len = body_len + 36u + 8u + kid_len + total_sig_len + 8u;
    uint8_t *out = malloc(out_len);
    if (!out) { free(raw); return 1; }
    memcpy(out, raw, body_len + 36u);
    size_t p = body_len + 36u;
    wr_u16(out + p, alg_id); p += 2;
    wr_u16(out + p, kid_len); p += 2;
    wr_u32(out + p, total_sig_len); p += 4;
    memcpy(out + p, kid_hash, kid_len); p += kid_len;
    memcpy(out + p, ed_sig, (size_t)ed_sig_len); p += (size_t)ed_sig_len;
    if (pq_sig_len > 0) {
        memcpy(out + p, pq_sig, pq_sig_len);
        p += pq_sig_len;
    }
    wr_u64(out + p, fnv1a64(out, p));
    p += 8;

    /* Public key bundle: [alg_id:u16][ed_pk:32][pq_pk_len:u32][pq_pk...] */
    size_t pub_len = 2u + sizeof(ed_pk) + 4u + pq_pk_len;
    uint8_t *pub = malloc(pub_len);
    if (!pub) { free(out); free(raw); return 1; }
    wr_u16(pub, alg_id);
    memcpy(pub + 2, ed_pk, sizeof(ed_pk));
    wr_u32(pub + 2 + sizeof(ed_pk), (uint32_t)pq_pk_len);
    if (pq_pk_len > 0) memcpy(pub + 6 + sizeof(ed_pk), pq_pk, pq_pk_len);

    int rc = 0;
    if (write_file_all(out_pkg, out, p) != 0 || write_file_all(out_pub, pub, pub_len) != 0) rc = 1;
    else printf("SIGNED alg_id=%u bytes=%zu sig_len=%u\n", (unsigned)alg_id, p, (unsigned)total_sig_len);

    free(pub); free(out); free(raw);
    if (pq_pk) free(pq_pk);
    if (pq_sig) free(pq_sig);
    if (pq) OQS_SIG_free(pq);
    return rc;
}

static int cmd_verify(const char *pkg_path, const char *pub_path) {
    if (sodium_init() < 0) return 1;
    size_t raw_len = 0, pub_len = 0;
    uint8_t *raw = read_file_all(pkg_path, &raw_len);
    uint8_t *pub = read_file_all(pub_path, &pub_len);
    if (!raw || !pub || raw_len < 66u || pub_len < 38u) {
        free(raw); free(pub);
        fprintf(stderr, "verify failed: truncated input\n");
        return 1;
    }
    if (memcmp(raw, "FLPK", 4) != 0 || rd_u16(raw + 4) != 2u || rd_u16(raw + 6) != 1u) {
        free(raw); free(pub);
        fprintf(stderr, "verify failed: invalid FLPK v2 header\n");
        return 1;
    }
    size_t payload_len = raw_len - 8u;
    if (rd_u64(raw + payload_len) != fnv1a64(raw, payload_len)) {
        free(raw); free(pub);
        fprintf(stderr, "verify failed: FNV-1a64 checksum mismatch\n");
        return 1;
    }

    uint16_t pub_alg = rd_u16(pub);
    const uint8_t *ed_pk = pub + 2;
    uint32_t pq_pk_len = rd_u32(pub + 34);
    if (pub_len != 38u + pq_pk_len) {
        free(raw); free(pub);
        fprintf(stderr, "verify failed: malformed pubkey bundle\n");
        return 1;
    }
    const uint8_t *pq_pk = pub + 38;

    /* Locate variable-length signature trailer by reading from end of payload using pub_alg's exact lengths */
    OQS_SIG *pq = NULL;
    size_t exp_pq_sig_len = 0;
    if (pub_alg >= 2u) {
#ifdef FLOWPKG_NO_OQS
        free(raw); free(pub);
        fprintf(stderr, "verify failed: PQC sig_alg_id=%u unsupported (liboqs not linked)\n", (unsigned)pub_alg);
        return 1;
#else
        const char *name = pqc_sig_alg_name(pub_alg);
        if (!name) { free(raw); free(pub); return 1; }
        pq = OQS_SIG_new(name);
        if (!pq || pq_pk_len != pq->length_public_key) {
            if (pq) OQS_SIG_free(pq);
            free(raw); free(pub);
            fprintf(stderr, "verify failed: PQC pubkey length mismatch\n");
            return 1;
        }
        exp_pq_sig_len = pq->length_signature;
#endif
    }
    size_t exp_sig_len = 64u + exp_pq_sig_len;
    size_t kid_len = 8u;
    size_t trail_total = FLPK_V2_TRAILER_FIXED + kid_len + exp_sig_len;
    if (payload_len < 14u + trail_total) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: truncated signed trailer\n");
        return 1;
    }
    size_t body_len = payload_len - trail_total;
    if (rd_u16(raw + body_len) != 1u || rd_u16(raw + body_len + 2) != 32u) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: unsupported hash trailer\n");
        return 1;
    }
    uint16_t pkg_alg = rd_u16(raw + body_len + 36);
    uint16_t pkg_kid_len = rd_u16(raw + body_len + 38);
    uint32_t pkg_sig_len = rd_u32(raw + body_len + 40);
    if (pkg_alg != pub_alg || pkg_kid_len != kid_len || pkg_sig_len != exp_sig_len) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: signature slot metadata mismatch\n");
        return 1;
    }

    uint8_t sha[32];
    crypto_hash_sha256(sha, raw, body_len);
    if (sodium_memcmp(sha, raw + body_len + 4, 32) != 0) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: SHA-256 digest mismatch\n");
        return 1;
    }

    uint8_t exp_kid[32];
    crypto_hash_sha256_state ks;
    crypto_hash_sha256_init(&ks);
    crypto_hash_sha256_update(&ks, ed_pk, 32);
    if (pq_pk_len > 0) crypto_hash_sha256_update(&ks, pq_pk, pq_pk_len);
    crypto_hash_sha256_final(&ks, exp_kid);
    const uint8_t *pkg_kid = raw + body_len + 44;
    if (sodium_memcmp(exp_kid, pkg_kid, kid_len) != 0) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: key_id mismatch\n");
        return 1;
    }

    const uint8_t *ed_sig = pkg_kid + kid_len;
    if (crypto_sign_ed25519_verify_detached(ed_sig, sha, 32, ed_pk) != 0) {
        if (pq) OQS_SIG_free(pq);
        free(raw); free(pub);
        fprintf(stderr, "verify failed: Ed25519 signature invalid\n");
        return 1;
    }
#ifndef FLOWPKG_NO_OQS
    if (pq) {
        const uint8_t *pq_sig = ed_sig + 64u;
        if (OQS_SIG_verify(pq, sha, 32, pq_sig, exp_pq_sig_len, pq_pk) != OQS_SUCCESS) {
            OQS_SIG_free(pq);
            free(raw); free(pub);
            fprintf(stderr, "verify failed: PQC signature invalid\n");
            return 1;
        }
        OQS_SIG_free(pq);
    }
#else
    (void)pq_pk;
#endif

    free(raw);
    free(pub);
    printf("VERIFY_OK alg_id=%u sig_len=%u\n", (unsigned)pkg_alg, (unsigned)exp_sig_len);
    return 0;
}

static void compute_key_id(const uint8_t *ed_pk, const uint8_t *pq_pk, size_t pq_pk_len, uint8_t out8[8]) {
    uint8_t hash[32];
    crypto_hash_sha256_state ks;
    crypto_hash_sha256_init(&ks);
    crypto_hash_sha256_update(&ks, ed_pk, 32);
    if (pq_pk_len > 0) crypto_hash_sha256_update(&ks, pq_pk, pq_pk_len);
    crypto_hash_sha256_final(&ks, hash);
    memcpy(out8, hash, 8);
}

static void key_id_hex(const uint8_t kid[8], char out17[17]) {
    sodium_bin2hex(out17, 17, kid, 8);
}

/* Generate persistent keypair files:
 *   priv: [alg_id:u16][ed_pk:32][ed_sk:64][pq_pk_len:u32][pq_sk_len:u32][pq_pk...][pq_sk...]
 *   pub:  [alg_id:u16][ed_pk:32][pq_pk_len:u32][pq_pk...]
 */
static int cmd_keygen(uint16_t alg_id, const char *priv_path, const char *pub_path) {
    if (sodium_init() < 0) return 1;
    if (alg_id < 1u || alg_id > 3u) {
        fprintf(stderr, "unsupported sig_alg_id=%u (expected 1, 2, or 3)\n", (unsigned)alg_id);
        return 1;
    }
    uint8_t ed_pk[crypto_sign_ed25519_PUBLICKEYBYTES];
    uint8_t ed_sk[crypto_sign_ed25519_SECRETKEYBYTES];
    crypto_sign_ed25519_keypair(ed_pk, ed_sk);

    OQS_SIG *pq = NULL;
    uint8_t *pq_pk = NULL, *pq_sk = NULL;
    size_t pq_pk_len = 0, pq_sk_len = 0;
    if (alg_id >= 2u) {
#ifdef FLOWPKG_NO_OQS
        fprintf(stderr, "keygen failed: PQC sig_alg_id=%u unsupported (liboqs not linked)\n", (unsigned)alg_id);
        sodium_memzero(ed_sk, sizeof(ed_sk)); return 1;
#else
        pq = OQS_SIG_new(pqc_sig_alg_name(alg_id));
        if (!pq) { sodium_memzero(ed_sk, sizeof(ed_sk)); return 1; }
        pq_pk_len = pq->length_public_key;
        pq_sk_len = pq->length_secret_key;
        pq_pk = malloc(pq_pk_len);
        pq_sk = malloc(pq_sk_len);
        if (!pq_pk || !pq_sk || OQS_SIG_keypair(pq, pq_pk, pq_sk) != OQS_SUCCESS) {
            if (pq_sk) { sodium_memzero(pq_sk, pq_sk_len); free(pq_sk); }
            free(pq_pk); OQS_SIG_free(pq); sodium_memzero(ed_sk, sizeof(ed_sk));
            return 1;
        }
#endif
    }

    size_t priv_len = 2u + 32u + 64u + 4u + 4u + pq_pk_len + pq_sk_len;
    size_t pub_len = 2u + 32u + 4u + pq_pk_len;
    uint8_t *priv = malloc(priv_len);
    uint8_t *pub = malloc(pub_len);
    if (!priv || !pub) {
        free(priv); free(pub);
        if (pq_sk) { sodium_memzero(pq_sk, pq_sk_len); free(pq_sk); }
        free(pq_pk); if (pq) OQS_SIG_free(pq);
        sodium_memzero(ed_sk, sizeof(ed_sk));
        return 1;
    }
    wr_u16(priv, alg_id);
    memcpy(priv + 2, ed_pk, 32);
    memcpy(priv + 34, ed_sk, 64);
    wr_u32(priv + 98, (uint32_t)pq_pk_len);
    wr_u32(priv + 102, (uint32_t)pq_sk_len);
    if (pq_pk_len > 0) memcpy(priv + 106, pq_pk, pq_pk_len);
    if (pq_sk_len > 0) memcpy(priv + 106 + pq_pk_len, pq_sk, pq_sk_len);

    wr_u16(pub, alg_id);
    memcpy(pub + 2, ed_pk, 32);
    wr_u32(pub + 34, (uint32_t)pq_pk_len);
    if (pq_pk_len > 0) memcpy(pub + 38, pq_pk, pq_pk_len);

    uint8_t kid[8];
    char kid_s[17];
    compute_key_id(ed_pk, pq_pk, pq_pk_len, kid);
    key_id_hex(kid, kid_s);

    int rc = (write_file_all(priv_path, priv, priv_len) == 0 &&
              write_file_all(pub_path, pub, pub_len) == 0) ? 0 : 1;
    if (rc == 0) printf("KEYGEN_OK alg_id=%u key_id=%s\n", (unsigned)alg_id, kid_s);

    sodium_memzero(ed_sk, sizeof(ed_sk));
    sodium_memzero(priv, priv_len);
    if (pq_sk) { sodium_memzero(pq_sk, pq_sk_len); free(pq_sk); }
    free(priv); free(pub); free(pq_pk);
    if (pq) OQS_SIG_free(pq);
    return rc;
}

static int cmd_sign_with_key(const char *priv_path, const char *in_pkg, const char *out_pkg) {
    if (sodium_init() < 0) return 1;
    size_t priv_len = 0, raw_len = 0;
    uint8_t *priv = read_file_all(priv_path, &priv_len);
    uint8_t *raw = read_file_all(in_pkg, &raw_len);
    if (!priv || priv_len < 106u || !raw || raw_len < 66u) {
        if (priv) { sodium_memzero(priv, priv_len); free(priv); }
        free(raw);
        fprintf(stderr, "sign-key failed: invalid input\n");
        return 1;
    }
    uint16_t alg_id = rd_u16(priv);
    const uint8_t *ed_pk = priv + 2;
    const uint8_t *ed_sk = priv + 34;
    uint32_t pq_pk_len = rd_u32(priv + 98);
    uint32_t pq_sk_len = rd_u32(priv + 102);
    if (alg_id < 1u || alg_id > 3u || priv_len != 106u + (size_t)pq_pk_len + (size_t)pq_sk_len) {
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        fprintf(stderr, "sign-key failed: malformed private key\n");
        return 1;
    }
    if (memcmp(raw, "FLPK", 4) != 0 || rd_u16(raw + 4) != 2u || rd_u16(raw + 6) != 1u) {
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        fprintf(stderr, "sign-key failed: expected FLPK v2 ABI v1\n");
        return 1;
    }
    size_t payload_len = raw_len - 8u;
    if (rd_u64(raw + payload_len) != fnv1a64(raw, payload_len)) {
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        fprintf(stderr, "sign-key failed: FNV mismatch\n");
        return 1;
    }
    size_t body_len = payload_len - FLPK_V2_TRAILER_FIXED;
    if (rd_u16(raw + body_len) != 1u || rd_u16(raw + body_len + 2) != 32u || rd_u16(raw + body_len + 36) != 0u) {
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        fprintf(stderr, "sign-key failed: expected unsigned FLPK v2\n");
        return 1;
    }
    uint8_t sha[32];
    crypto_hash_sha256(sha, raw, body_len);
    if (sodium_memcmp(sha, raw + body_len + 4, 32) != 0) {
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        fprintf(stderr, "sign-key failed: SHA-256 mismatch\n");
        return 1;
    }

    uint8_t ed_sig[crypto_sign_ed25519_BYTES];
    unsigned long long ed_sig_len = 0;
    crypto_sign_ed25519_detached(ed_sig, &ed_sig_len, sha, 32, ed_sk);

    OQS_SIG *pq = NULL;
    uint8_t *pq_sig = NULL;
    size_t pq_sig_len = 0;
    const uint8_t *pq_pk = priv + 106u;
    const uint8_t *pq_sk = priv + 106u + pq_pk_len;
    (void)pq_sk; (void)pq_sk_len;
    if (alg_id >= 2u) {
#ifdef FLOWPKG_NO_OQS
        fprintf(stderr, "sign-key failed: PQC sig_alg_id=%u unsupported (liboqs not linked)\n", (unsigned)alg_id);
        sodium_memzero(priv, priv_len); free(priv); free(raw); return 1;
#else
        pq = OQS_SIG_new(pqc_sig_alg_name(alg_id));
        if (!pq || pq_pk_len != pq->length_public_key || pq_sk_len != pq->length_secret_key) {
            if (pq) OQS_SIG_free(pq);
            sodium_memzero(priv, priv_len); free(priv); free(raw);
            return 1;
        }
        pq_sig = malloc(pq->length_signature);
        if (!pq_sig || OQS_SIG_sign(pq, pq_sig, &pq_sig_len, sha, 32, pq_sk) != OQS_SUCCESS) {
            free(pq_sig); OQS_SIG_free(pq);
            sodium_memzero(priv, priv_len); free(priv); free(raw);
            return 1;
        }
#endif
    }

    uint8_t kid[8];
    char kid_s[17];
    compute_key_id(ed_pk, pq_pk, pq_pk_len, kid);
    key_id_hex(kid, kid_s);

    uint32_t total_sig_len = (uint32_t)(ed_sig_len + pq_sig_len);
    size_t out_len = body_len + 36u + 8u + 8u + total_sig_len + 8u;
    uint8_t *out = malloc(out_len);
    if (!out) {
        free(pq_sig); if (pq) OQS_SIG_free(pq);
        sodium_memzero(priv, priv_len); free(priv); free(raw);
        return 1;
    }
    memcpy(out, raw, body_len + 36u);
    size_t p = body_len + 36u;
    wr_u16(out + p, alg_id); p += 2;
    wr_u16(out + p, 8u); p += 2;
    wr_u32(out + p, total_sig_len); p += 4;
    memcpy(out + p, kid, 8u); p += 8;
    memcpy(out + p, ed_sig, (size_t)ed_sig_len); p += (size_t)ed_sig_len;
    if (pq_sig_len > 0) { memcpy(out + p, pq_sig, pq_sig_len); p += pq_sig_len; }
    wr_u64(out + p, fnv1a64(out, p)); p += 8;

    int rc = write_file_all(out_pkg, out, p) == 0 ? 0 : 1;
    if (rc == 0) printf("SIGNED_KEY alg_id=%u key_id=%s bytes=%zu sig_len=%u\n", (unsigned)alg_id, kid_s, p, (unsigned)total_sig_len);

    free(out); free(pq_sig); if (pq) OQS_SIG_free(pq);
    sodium_memzero(priv, priv_len); free(priv); free(raw);
    return rc;
}

/* Trust store format (line-oriented text):
 *   <status:trusted|revoked> <key_id_hex:16> <alg_id> <label> <pub_hex>
 */
static int cmd_trust_add(const char *store_path, const char *pub_path, const char *label) {
    if (sodium_init() < 0) return 1;
    size_t pub_len = 0;
    uint8_t *pub = read_file_all(pub_path, &pub_len);
    if (!pub || pub_len < 38u) { free(pub); fprintf(stderr, "trust-add: invalid pubkey\n"); return 1; }
    uint16_t alg_id = rd_u16(pub);
    uint32_t pq_pk_len = rd_u32(pub + 34);
    if (pub_len != 38u + pq_pk_len) { free(pub); fprintf(stderr, "trust-add: malformed pubkey\n"); return 1; }
    uint8_t kid[8];
    char kid_s[17];
    compute_key_id(pub + 2, pub + 38, pq_pk_len, kid);
    key_id_hex(kid, kid_s);

    size_t hex_sz = pub_len * 2 + 1;
    char *pub_hex = malloc(hex_sz);
    if (!pub_hex) { free(pub); return 1; }
    sodium_bin2hex(pub_hex, hex_sz, pub, pub_len);

    FILE *f = fopen(store_path, "a");
    if (!f) { free(pub_hex); free(pub); fprintf(stderr, "trust-add: cannot open store\n"); return 1; }
    fprintf(f, "trusted %s %u %s %s\n", kid_s, (unsigned)alg_id, label, pub_hex);
    fclose(f);
    free(pub_hex); free(pub);
    printf("TRUST_ADDED key_id=%s alg_id=%u label=%s\n", kid_s, (unsigned)alg_id, label);
    return 0;
}

static int cmd_trust_revoke(const char *store_path, const char *target_kid) {
    if (sodium_init() < 0) return 1;
    size_t slen = 0;
    uint8_t *raw = read_file_all(store_path, &slen);
    if (!raw) { fprintf(stderr, "trust-revoke: cannot read store\n"); return 1; }
    char *text = malloc(slen + 1);
    if (!text) { free(raw); return 1; }
    memcpy(text, raw, slen);
    text[slen] = '\0';
    free(raw);

    FILE *f = fopen(store_path, "w");
    if (!f) { free(text); return 1; }
    int revoked = 0;
    char *save = NULL;
    char *line = strtok_r(text, "\n", &save);
    while (line) {
        char st[16] = {0}, kid[32] = {0}, label[128] = {0};
        unsigned alg = 0;
        char *pub_hex = malloc(strlen(line) + 1);
        if (!pub_hex) { fclose(f); free(text); return 1; }
        if (sscanf(line, "%15s %31s %u %127s %s", st, kid, &alg, label, pub_hex) == 5) {
            if (strcmp(kid, target_kid) == 0) {
                fprintf(f, "revoked %s %u %s %s\n", kid, alg, label, pub_hex);
                revoked++;
            } else {
                fprintf(f, "%s %s %u %s %s\n", st, kid, alg, label, pub_hex);
            }
        }
        free(pub_hex);
        line = strtok_r(NULL, "\n", &save);
    }
    fclose(f);
    free(text);
    if (!revoked) { fprintf(stderr, "trust-revoke: key_id not found: %s\n", target_kid); return 1; }
    printf("TRUST_REVOKED key_id=%s count=%d\n", target_kid, revoked);
    return 0;
}

static int cmd_trust_list(const char *store_path) {
    size_t slen = 0;
    uint8_t *raw = read_file_all(store_path, &slen);
    if (!raw) { fprintf(stderr, "trust-list: cannot read store\n"); return 1; }
    char *text = malloc(slen + 1);
    if (!text) { free(raw); return 1; }
    memcpy(text, raw, slen);
    text[slen] = '\0';
    free(raw);
    char *save = NULL;
    char *line = strtok_r(text, "\n", &save);
    while (line) {
        char st[16] = {0}, kid[32] = {0}, label[128] = {0};
        unsigned alg = 0;
        if (sscanf(line, "%15s %31s %u %127s", st, kid, &alg, label) == 4) {
            printf("%s key_id=%s alg_id=%u label=%s\n", st, kid, alg, label);
        }
        line = strtok_r(NULL, "\n", &save);
    }
    free(text);
    return 0;
}

static int cmd_verify_trust(const char *pkg_path, const char *store_path) {
    if (sodium_init() < 0) return 1;
    size_t raw_len = 0, slen = 0;
    uint8_t *raw = read_file_all(pkg_path, &raw_len);
    uint8_t *sraw = read_file_all(store_path, &slen);
    if (!raw || !sraw || raw_len < 66u) {
        free(raw); free(sraw);
        fprintf(stderr, "verify-trust failed: invalid input\n");
        return 1;
    }
    char *text = malloc(slen + 1);
    if (!text) { free(raw); free(sraw); return 1; }
    memcpy(text, sraw, slen);
    text[slen] = '\0';
    free(sraw);

    int matched = 0;
    char *save = NULL;
    char *line = strtok_r(text, "\n", &save);
    while (line) {
        char st[16] = {0}, kid[32] = {0}, label[128] = {0};
        unsigned alg = 0;
        char *pub_hex = malloc(strlen(line) + 1);
        if (!pub_hex) break;
        if (sscanf(line, "%15s %31s %u %127s %s", st, kid, &alg, label, pub_hex) == 5) {
            size_t pub_len = strlen(pub_hex) / 2;
            uint8_t *pub = malloc(pub_len);
            size_t bin_len = 0;
            if (pub && sodium_hex2bin(pub, pub_len, pub_hex, strlen(pub_hex), NULL, &bin_len, NULL) == 0 && bin_len == pub_len) {
                char tmp_pub[] = "/tmp/flow_trust_pub_XXXXXX";
                int fd = mkstemp(tmp_pub);
                if (fd >= 0) {
                    ssize_t w = write(fd, pub, pub_len);
                    close(fd);
                    if (w == (ssize_t)pub_len && cmd_verify(pkg_path, tmp_pub) == 0) {
                        unlink(tmp_pub);
                        free(pub); free(pub_hex);
                        if (strcmp(st, "revoked") == 0) {
                            free(text); free(raw);
                            fprintf(stderr, "verify-trust failed: signer key_id=%s is REVOKED\n", kid);
                            return 1;
                        }
                        printf("TRUST_VERIFY_OK key_id=%s label=%s\n", kid, label);
                        matched = 1;
                        break;
                    }
                    unlink(tmp_pub);
                }
            }
            free(pub);
        }
        free(pub_hex);
        line = strtok_r(NULL, "\n", &save);
    }
    free(text); free(raw);
    if (!matched) {
        fprintf(stderr, "verify-trust failed: no trusted key verified package\n");
        return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: flowpkg_crypto self-test | sign <1|2|3> <in> <out> <pub> | verify <pkg> <pub> | keygen <1|2|3> <priv> <pub> | sign-key <priv> <in> <out> | trust-add <store> <pub> <label> | trust-revoke <store> <key_id> | trust-list <store> | verify-trust <pkg> <store>\n");
        return 2;
    }
    if (strcmp(argv[1], "self-test") == 0) {
        return run_pqc_self_test();
    }
    if (strcmp(argv[1], "sign") == 0 && argc == 6) {
        return cmd_sign_demo((uint16_t)strtoul(argv[2], NULL, 10), argv[3], argv[4], argv[5]);
    }
    if (strcmp(argv[1], "verify") == 0 && argc == 4) {
        return cmd_verify(argv[2], argv[3]);
    }
    if (strcmp(argv[1], "keygen") == 0 && argc == 5) {
        return cmd_keygen((uint16_t)strtoul(argv[2], NULL, 10), argv[3], argv[4]);
    }
    if (strcmp(argv[1], "sign-key") == 0 && argc == 5) {
        return cmd_sign_with_key(argv[2], argv[3], argv[4]);
    }
    if (strcmp(argv[1], "trust-add") == 0 && argc == 5) {
        return cmd_trust_add(argv[2], argv[3], argv[4]);
    }
    if (strcmp(argv[1], "trust-revoke") == 0 && argc == 4) {
        return cmd_trust_revoke(argv[2], argv[3]);
    }
    if (strcmp(argv[1], "trust-list") == 0 && argc == 3) {
        return cmd_trust_list(argv[2]);
    }
    if (strcmp(argv[1], "verify-trust") == 0 && argc == 4) {
        return cmd_verify_trust(argv[2], argv[3]);
    }
    fprintf(stderr, "invalid arguments\n");
    return 2;
}
