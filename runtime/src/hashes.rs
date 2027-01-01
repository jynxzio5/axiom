//! Hashes for `Map`. The compiler writes the code for numbers itself.

use crate::values::Text;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::atomic::{AtomicU64, Ordering};

/// Every hash starts with it. It is different in every run, so nobody can prepare keys that all get the
/// same hash and make a program slow.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static ax_seed: AtomicU64 = AtomicU64::new(0);

pub(crate) fn choose_seed() {
    ax_seed.store(RandomState::new().build_hasher().finish(), Ordering::Relaxed);
}

const SPREAD: [u64; 2] = [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03];

fn mix(a: u64, b: u64) -> u64 {
    let product = a as u128 * b as u128;
    product as u64 ^ (product >> 64) as u64
}

/// Mixes a text into a hash, 16 bytes at a time.
#[unsafe(no_mangle)]
pub extern "C" fn ax_hash_text(hash: u64, text: &Text) -> u64 {
    let bytes = text.text().as_bytes();
    crate::memory::check_text(bytes);
    let number = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |all, &byte| all << 8 | byte as u64);
    let mut hash = hash ^ (bytes.len() as u64).wrapping_mul(SPREAD[1]);
    let (parts, rest) = bytes.as_chunks::<16>();
    for part in parts {
        let whole = u128::from_le_bytes(*part);
        hash = mix(whole as u64 ^ SPREAD[0], (whole >> 64) as u64 ^ hash);
    }
    let (a, b) = rest.split_at(rest.len().min(8));
    mix(number(a) ^ hash, SPREAD[0] ^ number(b))
}
