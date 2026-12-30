//! What still shows of a block of code that is folded.
use std::ops::Range;

/// Words that end a block, in small letters.
const WORDS: [&str; 14] = [
    "end", "fi", "done", "esac", "endif", "#endif", "#endregion", "endfunction", "endwhile", "endfor", "endforeach",
    "endswitch", "endcase", "endmodule",
];

/// The part of a block's last line that closes it, such as `}`, `});`, `</div>` or `end`. It is empty where the last
/// line is one like the others, as in Python.
pub fn end(header: &str, last: &str) -> Range<usize> {
    let text = last.trim();
    let start = last.len() - last.trim_start().len();
    let part = |len: usize| start..start + len;
    // A comment's end is often one further to the right.
    if let Some(mark) = ["*/", "-->"].into_iter().find(|mark| text.starts_with(mark)) {
        return part(mark.len());
    }
    // A block's end is as far to the left as its start. What is further to the right belongs to what is in it.
    if start > indent(header) {
        return 0..0;
    }
    if text.starts_with("</") {
        return part(text.find('>').map_or(text.len(), |at| at + 1));
    }
    if text.starts_with([')', ']', '}']) {
        return part(brackets(text));
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '#' || c == '-';
    let word = text.find(|c| !is_word(c)).unwrap_or(text.len());
    let rest = &text[word..];
    let has_value = rest.trim_start().starts_with(['=', ':']);
    if has_value || !WORDS.contains(&text[..word].to_lowercase().as_str()) {
        return 0..0;
    }
    part(word + rest.len() - rest.trim_start_matches([';', ',', '.', ')']).len())
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The length of the closing brackets at the start, with what belongs to them.
fn brackets(text: &str) -> usize {
    let mut rest = text;
    while let Some(next) = rest.strip_prefix("()").or_else(|| rest.strip_prefix([')', ']', '}', ';', ','])) {
        rest = next;
    }
    text.len() - rest.len()
}
