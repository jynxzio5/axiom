fn main() {
    let mut numbers = Vec::new();
    let mut seed = 12345i64;
    for _ in 0..2_000_000 {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        numbers.push(seed * 1_000_003);
    }
    numbers.sort();
    println!("{} {} {}", numbers[0], numbers[1_000_000], numbers[1_999_999]);
}
