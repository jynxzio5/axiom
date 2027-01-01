const LIMIT: i64 = 50_000_000;

fn main() {
    let mut crossed = Vec::new();
    for _ in 0..LIMIT {
        crossed.push(false);
    }
    let mut count = 0;
    for i in 2..LIMIT {
        if !crossed[i as usize] {
            count += 1;
            let mut multiple = i * i;
            while multiple < LIMIT {
                crossed[multiple as usize] = true;
                multiple += i;
            }
        }
    }
    println!("{count}");
}
