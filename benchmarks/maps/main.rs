use std::collections::HashMap;

fn main() {
    let mut words: HashMap<String, i64> = HashMap::new();
    let mut numbers: HashMap<i64, i64> = HashMap::new();
    let mut seed = 12345i64;
    for _ in 0..2_000_000 {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        let word = format!("w{}", seed / 65536);
        let seen = words.get(&word).copied().unwrap_or(0);
        words.insert(word, seen + 1);
        let number = seed / 1024;
        let seen = numbers.get(&number).copied().unwrap_or(0);
        numbers.insert(number, seen + 1);
    }
    let mut most = 0;
    for value in numbers.values() {
        most = most.max(*value);
    }
    println!("{} {} {most}", words.len(), numbers.len());
}
