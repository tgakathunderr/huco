//! Reference for binarytrees.huco: the same trees, one heap allocation per node.
enum Tree {
    Leaf(i64),
    Node(Box<Tree>, Box<Tree>),
}

fn tree(d: i64) -> Tree {
    if d == 0 {
        Tree::Leaf(1)
    } else {
        Tree::Node(Box::new(tree(d - 1)), Box::new(tree(d - 1)))
    }
}

fn nodes(t: &Tree) -> i64 {
    match t {
        Tree::Leaf(s) => *s,
        Tree::Node(l, r) => 1 + nodes(l) + nodes(r),
    }
}

fn main() {
    let deepest = std::hint::black_box(12);
    let long_lived = tree(deepest);
    for half in 2..=6 {
        let depth = half * 2;
        let count = 2_i64.pow((deepest - depth + 4) as u32);
        let total: i64 = (0..count).map(|_| nodes(&tree(depth))).sum();
        println!("{count} trees of depth {depth}: {total} nodes");
    }
    println!("long-lived tree of depth {deepest}: {} nodes", nodes(&long_lived));
}
