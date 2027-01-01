use std::sync::{Arc, Mutex};

fn main() {
    let total = Arc::new(Mutex::new(0i64));
    let mut threads = Vec::new();
    for _ in 0..8 {
        let sum = total.clone();
        threads.push(std::thread::spawn(move || {
            for _ in 0..1_000_000 {
                *sum.lock().unwrap() += 1;
            }
        }));
    }
    for one in threads {
        one.join().unwrap();
    }
    println!("{}", total.lock().unwrap());
}
