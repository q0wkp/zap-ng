// SPDX-FileCopyrightText: 2026 q0wkp
// SPDX-License-Identifier: AGPL-3.0-only

//! What a release publishes, made up for a test and signed as releases are, with a key of the
//! test's own.

use base64::prelude::{BASE64_STANDARD, Engine as _};
use remote_server::setup;
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use sha2::{Digest as _, Sha256};

use crate::Package;

/// The secret half of the key that signs a test's releases.
pub const KEY: [u8; 32] = [7; 32];

/// The public half of [`KEY`], in base64.
pub fn public_key() -> String {
    let key = Ed25519KeyPair::from_seed_unchecked(&KEY).expect("the test's key is a key");
    BASE64_STANDARD.encode(key.public_key())
}

/// What the release `tag` publishes for `package`, by URL: the file itself, holding
/// `contents`, its SHA-256 and the signature of that, made with `key`.
pub fn published(
    package: &Package,
    tag: &str,
    contents: Vec<u8>,
    key: &[u8; 32],
) -> [(String, Vec<u8>); 3] {
    let url = package.download_url(tag);
    let name = url.rsplit('/').next().unwrap_or(&url);
    let checksum = format!("{}  {name}\n", hex::encode(Sha256::digest(&contents)));
    let checksum_url = setup::checksum_url(&url);
    let signature = sign(checksum.as_bytes(), key);
    [
        (setup::signature_url(&checksum_url), signature.into_bytes()),
        (checksum_url, checksum.into_bytes()),
        (url, contents),
    ]
}

/// What `gpg --armor --detach-sign` writes for `document` with an Ed25519 key: a version 4
/// signature packet, here without subpackets.
fn sign(document: &[u8], key: &[u8; 32]) -> String {
    const HASHED: [u8; 6] = [4, 0, 22, 8, 0, 0];
    let mut hasher = Sha256::new();
    hasher.update(document);
    hasher.update(HASHED);
    hasher.update([4, 0xff, 0, 0, 0, HASHED.len() as u8]);
    let digest = hasher.finalize();
    let signature = Ed25519KeyPair::from_seed_unchecked(key)
        .expect("the test's key is a key")
        .sign(&digest);

    let mut body = HASHED.to_vec();
    // No unhashed subpackets, then the start of the digest.
    body.extend([0, 0, digest[0], digest[1]]);
    for half in signature.as_ref().chunks(32) {
        // Each half is a number of 256 bits.
        body.extend([1, 0]);
        body.extend(half);
    }
    let mut packet = vec![0xc2, body.len() as u8];
    packet.extend(body);
    format!(
        "-----BEGIN PGP SIGNATURE-----\n\n{}\n-----END PGP SIGNATURE-----\n",
        BASE64_STANDARD.encode(packet)
    )
}
