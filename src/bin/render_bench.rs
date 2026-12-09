#[path = "../render.rs"]
mod render;

use std::hint::black_box;
use std::time::Instant;

fn sample() -> String {
    let block = r#"## Section

A paragraph with **bold**, *italic*, `inline code`, a [link](https://example.com) and ~~strike~~.
中文段落用于检查 CJK 的渲染成本，包含标点、数字 123 和英文 mixed text。

- first item
- second item
  - nested item
- [ ] open task
- [x] done task

> A quote line.

```rust
fn main() {
    println!("hello");
}
```

| Column A | Column B |
| --- | --- |
| value 1 | value 2 |
| value 3 | value 4 |

"#;
    let mut doc = String::new();
    while doc.len() < 1_000_000 {
        doc.push_str(block);
    }
    doc
}

fn main() {
    let doc = sample();
    let bytes = doc.len();
    let _ = render::render(&doc);
    let runs = 20;
    let start = Instant::now();
    for _ in 0..runs {
        black_box(render::render(&doc));
    }
    let elapsed = start.elapsed().as_secs_f64();
    let avg = elapsed / runs as f64;
    println!(
        "bytes={bytes} runs={runs} avg_ms={:.2} throughput_mb_s={:.2}",
        avg * 1000.0,
        (bytes as f64 / 1_000_000.0) / avg
    );
}
