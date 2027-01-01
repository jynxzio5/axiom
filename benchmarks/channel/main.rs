fn main() {
    let (sender, numbers) = std::sync::mpsc::channel();
    let work = std::thread::spawn(move || {
        for i in 0..5_000_000i64 {
            sender.send(i).unwrap();
        }
    });
    let mut sum = 0;
    for number in numbers {
        sum += number;
    }
    work.join().unwrap();
    println!("{sum}");
}
