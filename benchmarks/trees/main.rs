struct Node {
    children: Vec<Node>,
}

fn grow(depth: i64) -> Node {
    let mut children = Vec::new();
    if depth > 0 {
        children.push(grow(depth - 1));
        children.push(grow(depth - 1));
    }
    Node { children }
}

fn count(node: &Node) -> i64 {
    let mut total = 1;
    for child in &node.children {
        total += count(child);
    }
    total
}

fn main() {
    let mut total = 0;
    for _ in 0..40 {
        total += count(&grow(16));
    }
    println!("{total}");
}
