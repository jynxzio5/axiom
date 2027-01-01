//! Sorting, the same for every type: what is compared becomes 64-bit numbers with the same order. For a text these
//! are 8 bytes at a time, and the next 8 only matter where all before them are equal.
//!
//! Long lists are sorted digit by digit (radix sort), which needs no comparisons at all. Short ones are merged.
//! Equal items always keep their order.

use crate::memory::{ax_alloc, ax_free};
use crate::values::{List, Text};
use alloc::vec::Vec;

/// Something to sort by, and where its item stands in the list.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Key {
    value: u64,
    item: u64,
}

/// What both ways of sorting need: a number that the order depends on.
trait Sortable: Copy {
    fn value(self) -> u64;
}

impl Sortable for u64 {
    fn value(self) -> u64 {
        self
    }
}

impl Sortable for Key {
    fn value(self) -> u64 {
        self.value
    }
}

/// From here on, going digit by digit is faster.
const LONG: usize = 400;
/// So many items are put in order by inserting them one after the other.
const RUN: usize = 16;
const DIGIT: usize = 8;
const DIGITS: usize = 64 / DIGIT;
const VALUES: usize = 1 << DIGIT;

/// Memory for as many items as there are in `items`.
struct Room<T> {
    at: *mut T,
    bytes: i64,
}

impl<T> Room<T> {
    fn new(count: usize) -> Room<T> {
        let bytes = (count * size_of::<T>()) as i64;
        Room { at: ax_alloc(bytes).cast(), bytes }
    }
}

impl<T> Drop for Room<T> {
    fn drop(&mut self) {
        // SAFETY: nobody else has this memory.
        unsafe { ax_free(self.at.cast(), self.bytes) };
    }
}

fn sort<T: Sortable>(items: &mut [T]) {
    let before = |a: T, b: T| a.value() < b.value();
    if items.windows(2).all(|pair| !before(pair[1], pair[0])) {
        return;
    }
    if items.windows(2).all(|pair| before(pair[1], pair[0])) {
        return items.reverse();
    }
    if items.len() < LONG { merge_sort(items, before) } else { digit_sort(items) }
}

fn digit_sort<T: Sortable>(items: &mut [T]) {
    let count = items.len();
    let room = Room::<T>::new(count);
    let mut counts = [[0usize; VALUES]; DIGITS];
    for item in items.iter() {
        let value = item.value();
        for (digit, counts) in counts.iter_mut().enumerate() {
            counts[(value >> (digit * DIGIT)) as usize % VALUES] += 1;
        }
    }
    let (mut from, mut to) = (items.as_mut_ptr(), room.at);
    // SAFETY: both have room for all items, and the counts say where each one belongs.
    unsafe {
        for (digit, counts) in counts.iter_mut().enumerate() {
            let digit_of = |value: u64| (value >> (digit * DIGIT)) as usize % VALUES;
            if counts[digit_of((*from).value())] == count {
                // All the same here.
                continue;
            }
            let mut next = 0;
            for place in counts.iter_mut() {
                next += core::mem::replace(place, next);
            }
            for i in 0..count {
                let item = *from.add(i);
                let place = &mut counts[digit_of(item.value())];
                *to.add(*place) = item;
                *place += 1;
            }
            (from, to) = (to, from);
        }
        if from != items.as_mut_ptr() {
            items.as_mut_ptr().copy_from_nonoverlapping(from, count);
        }
    }
}

fn merge_sort<T: Copy>(items: &mut [T], before: impl Fn(T, T) -> bool) {
    for run in items.chunks_mut(RUN) {
        for i in 1..run.len() {
            let item = run[i];
            let mut at = i;
            while at > 0 && before(item, run[at - 1]) {
                run[at] = run[at - 1];
                at -= 1;
            }
            run[at] = item;
        }
    }
    let count = items.len();
    if count <= RUN {
        return;
    }
    let room = Room::<T>::new(count);
    let (mut from, mut to) = (items.as_mut_ptr(), room.at);
    let mut width = RUN;
    // SAFETY: both have room for all items, and every position stays below its end.
    unsafe {
        while width < count {
            let mut start = 0;
            while start < count {
                let (middle, end) = ((start + width).min(count), (start + 2 * width).min(count));
                let (mut left, mut right, mut at) = (start, middle, start);
                while left < middle && right < end {
                    let (a, b) = (*from.add(left), *from.add(right));
                    let second = before(b, a);
                    *to.add(at) = if second { b } else { a };
                    left += !second as usize;
                    right += second as usize;
                    at += 1;
                }
                to.add(at).copy_from_nonoverlapping(from.add(left), middle - left);
                to.add(at + middle - left).copy_from_nonoverlapping(from.add(right), end - right);
                start = end;
            }
            (from, to) = (to, from);
            width *= 2;
        }
        if from != items.as_mut_ptr() {
            items.as_mut_ptr().copy_from_nonoverlapping(from, count);
        }
    }
}

// ---- numbers

/// A type of numbers. The compiler passes the logarithm of its size in bytes, 4 more for one with a sign, and 8 more
/// for floats.
#[derive(Clone, Copy)]
struct Kind(i64);

const SIGN: u64 = 1 << 63;

impl Kind {
    fn has_sign(self) -> bool {
        self.0 & 4 != 0
    }

    fn is_float(self) -> bool {
        self.0 & 8 != 0
    }

    /// The number at `index` as one with the same order.
    ///
    /// # Safety
    /// There is a number of this kind.
    #[inline(always)]
    unsafe fn read(self, items: *const u8, index: usize) -> u64 {
        unsafe {
            let number = match self.0 & 3 {
                0 => *items.add(index) as i8 as i64,
                1 => *items.cast::<i16>().add(index) as i64,
                2 if self.is_float() => (*items.cast::<f32>().add(index) as f64).to_bits() as i64,
                2 => *items.cast::<i32>().add(index) as i64,
                _ => *items.cast::<i64>().add(index),
            };
            if self.is_float() {
                // Among floats with a sign, the larger bits are the smaller number. What is no number comes last.
                let number = number as u64;
                return if f64::from_bits(number).is_nan() {
                    u64::MAX
                } else if number & SIGN != 0 {
                    !number
                } else {
                    number | SIGN
                };
            }
            if self.has_sign() { number as u64 ^ SIGN } else { number as u64 & (u64::MAX >> (64 - (8 << (self.0 & 3)))) }
        }
    }

    /// The opposite of `read`.
    ///
    /// # Safety
    /// As for `read`.
    #[inline(always)]
    unsafe fn write(self, items: *mut u8, index: usize, number: u64) {
        let number = if !self.is_float() {
            if self.has_sign() { number ^ SIGN } else { number }
        } else if number == u64::MAX {
            f64::NAN.to_bits()
        } else if number & SIGN != 0 {
            number ^ SIGN
        } else {
            !number
        };
        unsafe {
            match self.0 & 3 {
                0 => *items.add(index) = number as u8,
                1 => *items.cast::<u16>().add(index) = number as u16,
                2 if self.is_float() => *items.cast::<f32>().add(index) = f64::from_bits(number) as f32,
                2 => *items.cast::<u32>().add(index) = number as u32,
                _ => *items.cast::<u64>().add(index) = number,
            }
        }
    }
}

/// Sorts a list of numbers.
#[unsafe(no_mangle)]
pub extern "C" fn ax_sort_numbers(list: &mut List, kind: i64) {
    let (count, kind) = (list.len as usize, Kind(kind));
    if count < 2 {
        return;
    }
    let room = Room::<u64>::new(count);
    // SAFETY: the compiler passes the kind of the list's items.
    unsafe {
        for i in 0..count {
            room.at.add(i).write(kind.read(list.items, i));
        }
        sort(core::slice::from_raw_parts_mut(room.at, count));
        for i in 0..count {
            kind.write(list.items, i, *room.at.add(i));
        }
    }
}

/// Sorts a list by numbers, one for each item.
#[unsafe(no_mangle)]
pub extern "C" fn ax_sort_by_numbers(list: &mut List, numbers: &List, kind: i64, item_size: i64) {
    let (count, kind) = (numbers.len as usize, Kind(kind));
    if count < 2 {
        return;
    }
    let keys = Room::<Key>::new(count);
    // SAFETY: the compiler passes as many numbers as there are items, and their kind.
    unsafe {
        for i in 0..count {
            let value = kind.read(numbers.items, i);
            // `-0.0` and `0.0` are equal, so their items keep their order.
            let value = if kind.is_float() && value == !SIGN { SIGN } else { value };
            keys.at.add(i).write(Key { value, item: i as u64 });
        }
        let keys = core::slice::from_raw_parts_mut(keys.at, count);
        sort(keys);
        arrange(list, keys, item_size);
    }
}

/// Moves the items of a list into the order of their keys.
///
/// # Safety
/// There is a key for every item.
unsafe fn arrange(list: &mut List, keys: &[Key], item_size: i64) {
    let size = item_size as usize;
    let items = ax_alloc(list.cap * item_size);
    unsafe {
        for (to, key) in keys.iter().enumerate() {
            core::ptr::copy_nonoverlapping(list.items.add(key.item as usize * size), items.add(to * size), size);
        }
        ax_free(list.items, list.cap * item_size);
    }
    list.items = items;
}

// ---- texts

/// Few texts are compared as a whole.
const FEW: usize = 24;

/// The 8 bytes of a text from `start` on as a number, with zeros where it has ended.
fn part(text: &[u8], start: usize) -> u64 {
    let rest = text.get(start..).unwrap_or_default();
    match rest.first_chunk::<8>() {
        Some(eight) => u64::from_be_bytes(*eight),
        None => rest.iter().enumerate().fold(0, |all, (i, &byte)| all | (byte as u64) << (56 - 8 * i)),
    }
}

/// Sorts a list by texts, one for each item. The list may be the one with the texts.
#[unsafe(no_mangle)]
pub extern "C" fn ax_sort_by_texts(list: &mut List, texts: *const List, item_size: i64) {
    // SAFETY: the compiler passes a list of texts with as many items.
    unsafe {
        let (texts, count) = ((*texts).items.cast::<Text>(), (*texts).len as usize);
        if count < 2 {
            return;
        }
        let keys = Room::<Key>::new(count);
        for i in 0..count {
            keys.at.add(i).write(Key { value: 0, item: i as u64 });
        }
        let keys = core::slice::from_raw_parts_mut(keys.at, count);
        sort_texts(keys, |key| (*texts.add(key.item as usize)).text().as_bytes());
        arrange(list, keys, item_size);
    }
}

fn sort_texts<'a>(keys: &mut [Key], text: impl Fn(Key) -> &'a [u8]) {
    // Keys from `start` to `end` whose texts are equal up to `done`.
    let mut left: Vec<(usize, usize, usize)> = alloc::vec![(0, keys.len(), 0)];
    while let Some((start, end, done)) = left.pop() {
        let group = &mut keys[start..end];
        if group.len() <= FEW {
            merge_sort(group, |a, b| text(a)[done..] < text(b)[done..]);
            continue;
        }
        for key in group.iter_mut() {
            key.value = part(text(*key), done);
        }
        sort(group);
        let mut first = 0;
        for next in 1..=group.len() {
            if next < group.len() && group[next].value == group[first].value {
                continue;
            }
            let same = &mut group[first..next];
            if same.len() > 1 {
                // Those that end here come first, the shortest before the others.
                let end = done + 8;
                for key in same.iter_mut() {
                    key.value = text(*key).len().min(end + 1) as u64;
                }
                sort(same);
                let longer = same.partition_point(|key| key.value <= end as u64);
                left.push((start + first + longer, start + next, end));
            }
            first = next;
        }
    }
}
