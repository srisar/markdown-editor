---
title: Sample
---

# Markdown Editor

A **fast**, *native* editor with `inline code`, ~~strikes~~, ***both***, a [web link](https://example.com), a bare https://example.org/a_b, and a footnote[^1]. Unicode: naïve café 日本語 😀.

## Lists

- First item with enough text that it wraps onto a second line when the preview pane is narrow enough to need it
  - Nested item
    - Third level
- [x] Finished task
- [ ] Open task

3. Third
4. Fourth

> A quote with **bold** text.
>
> > And a nested quote.

> [!WARNING]
> Alerts look like this.

## Code

```rust
/// Adds one.
fn add(x: u32) -> u32 {
    let text = "hello"; // comment
    x + 1
}
```

## Table

| Name | Description | Price |
|:-----|:-----------:|------:|
| Apple | A round fruit that keeps the doctor away, or so they say, every single day | 1.20 |
| `Pear` | **Green** | 10.00 |

## Pictures

![Logo](<img/a b.png>) and inline ![dot](img/dot.png) picture, a missing ![gone](nope.png), a remote ![badge](https://x.y/b.svg).

<div align="center"><b>HTML</b> shows its text</div>

---

### Jump

Go to [Lists](#lists) or open [other](other.md).

[^1]: The footnote text.
