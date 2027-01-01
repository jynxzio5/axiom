fn main() {
    let mut names = Vec::new();
    let mut seed = 12345i64;
    for _ in 0..500_000 {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        names.push(format!("name {seed}"));
    }
    names.sort();
    println!("{}, {}, {}", names[0], names[250_000], names[499_999]);
}
