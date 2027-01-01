fn main() {
    let mut words = Vec::new();
    for i in 0..2_000_000 {
        words.push(format!("word {}", i % 1000));
    }
    let mut total = 0;
    for word in &words {
        if word.contains("99") {
            total += word.len();
        }
    }
    println!("{}", total + words.join(" ").len());
}
