const SIZE: usize = 500;

fn main() {
    let mut a = Vec::new();
    let mut b = Vec::new();
    for y in 0..SIZE {
        let mut row = Vec::new();
        let mut other = Vec::new();
        for x in 0..SIZE {
            row.push((x + y) as f64);
            other.push(x as f64 - y as f64);
        }
        a.push(row);
        b.push(other);
    }
    let mut sum = 0.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut cell = 0.0;
            for k in 0..SIZE {
                cell += a[y][k] * b[k][x];
            }
            sum += cell;
        }
    }
    println!("{sum:.0}");
}
