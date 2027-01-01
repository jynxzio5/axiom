struct User {
    name: String,
    age: i64,
    score: f64,
}

fn main() {
    let mut users = Vec::new();
    let mut seed = 12345i64;
    for i in 0..1_000_000 {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        users.push(User { name: format!("user {i}"), age: seed / 65536 % 100, score: seed as f64 });
    }
    users.sort_by(|a, b| a.score.total_cmp(&b.score));
    let lowest = users[0].name.clone();
    users.sort_by_key(|u| u.age);
    println!("{lowest}, {}, {}", users[0].name, users[999_999].name);
}
