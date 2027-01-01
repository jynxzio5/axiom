//! Hashes for `Map`. The compiler writes the code for numbers itself.

use crate::values::Text;
use core::sync::atomic::{AtomicU64, Ordering};

/// Every hash starts with it. It is different in every run, so nobody can prepare keys that all get the
/// same hash and make a program slow.
#[unsafe(no_mangle)]
#[allow(non_upper_case_globals)]
pub static ax_seed: AtomicU64 = AtomicU64::new(0);

/// Called at the start of a program with maps.
#[unsafe(no_mangle)]
pub extern "C" fn ax_choose_seed() {
    ax_seed.store(crate::system::random(), Ordering::Relaxed);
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
    let (start, len) = (bytes.as_ptr(), bytes.len());
    let mut hash = hash ^ (len as u64).wrapping_mul(SPREAD[1]);
    // SAFETY: every position is checked against the length.
    let four = |at: usize| unsafe { start.add(at).cast::<u32>().read_unaligned() } as u64;
    // SAFETY: as above.
    let eight = |at: usize| unsafe { start.add(at).cast::<u64>().read_unaligned() };
    let (a, b) = match len {
        0 => (0, 0),
        1..4 => ((bytes[0] as u64) << 16 | (bytes[len / 2] as u64) << 8 | bytes[len - 1] as u64, 0),
        // The two halves overlap when there are fewer than 16 bytes.
        4..8 => (four(0), four(len - 4)),
        8..=16 => (eight(0), eight(len - 8)),
        _ => {
            let mut at = 0;
            while at + 16 < len {
                hash = mix(eight(at) ^ SPREAD[0], eight(at + 8) ^ hash);
                at += 16;
            }
            (eight(len - 16), eight(len - 8))
        }
    };
    mix(a ^ hash, SPREAD[0] ^ b)
}
