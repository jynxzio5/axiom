//! Finds a part in a text.

use core::arch::x86_64::{__m128i, _mm_and_si128, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi8};

/// How many positions are looked at together.
const STEP: usize = 16;
/// Comparing longer parts at every position could take very long when the text repeats itself.
const LONG: usize = 32;

/// Where `part` starts for the first time.
pub fn find(text: &[u8], part: &[u8]) -> Option<usize> {
    let Some(last) = part.len().checked_sub(1) else { return Some(0) };
    if part.len() > text.len() {
        return None;
    }
    if part.len() > LONG {
        return find_long(text, part);
    }
    let positions = text.len() - last;
    let (start, mut at) = (text.as_ptr(), 0);
    // SAFETY: a position is only used when the whole part fits behind it, and so do the 16 bytes at `at + last`.
    unsafe {
        let is_at = |at: usize| (0..part.len()).all(|i| *start.add(at + i) == *part.get_unchecked(i));
        // First the places where the first and the last byte fit.
        let (first, end) = (_mm_set1_epi8(part[0] as i8), _mm_set1_epi8(part[last] as i8));
        while at + STEP <= positions {
            let bytes = |at: usize| _mm_loadu_si128(start.add(at).cast::<__m128i>());
            let mut fits = _mm_movemask_epi8(_mm_and_si128(_mm_cmpeq_epi8(bytes(at), first), _mm_cmpeq_epi8(bytes(at + last), end)));
            while fits != 0 {
                let found = at + fits.trailing_zeros() as usize;
                if is_at(found) {
                    return Some(found);
                }
                fits &= fits - 1;
            }
            at += STEP;
        }
        (at..positions).find(|&at| is_at(at))
    }
}

/// Keeps a number for the bytes at each position, which changes with every step in a simple way, and only compares
/// where it is the one of the part.
fn find_long(text: &[u8], part: &[u8]) -> Option<usize> {
    const FACTOR: u64 = 0x9E37_79B9_7F4A_7C15;
    let number = |bytes: &[u8]| bytes.iter().fold(0u64, |all, &byte| all.wrapping_mul(FACTOR).wrapping_add(byte as u64));
    let wanted = number(part);
    let mut here = number(&text[..part.len()]);
    // What the first byte counts for.
    let first = (1..part.len()).fold(1u64, |all, _| all.wrapping_mul(FACTOR));
    let mut at = 0;
    loop {
        if here == wanted && text[at..at + part.len()] == *part {
            return Some(at);
        }
        let next = text.get(at + part.len())?;
        here = here.wrapping_sub((text[at] as u64).wrapping_mul(first)).wrapping_mul(FACTOR).wrapping_add(*next as u64);
        at += 1;
    }
}
