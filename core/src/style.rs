//! Markdown colouring for the editor, one line at a time.

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Text = 0,
    /// Syntax such as `**`, `#` or `>`: drawn faded.
    Mark = 1,
    Heading = 2,
    Bold = 3,
    Italic = 4,
    BoldItalic = 5,
    Strike = 6,
    Code = 7,
    Link = 8,
    Url = 9,
    Bullet = 10,
    Html = 11,
}

/// How many bytes ahead to look for the end of a bold, code or link span. Without a limit, a
/// long line with many unclosed marks would freeze the editor.
const REACH: usize = 1000;

/// What carries over from one line to the next. Stored by Scintilla as an integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(pub i32);

impl State {
    pub const NORMAL: State = State(0);
    /// Before the first line, where `---` opens front matter.
    pub const START: State = State(1);
    const FRONT_MATTER: State = State(2);
    const COMMENT: State = State(3);

    /// Inside a code fence: which character opened it, and how many of them.
    fn fence(tilde: bool, len: usize) -> State {
        State(16 | (tilde as i32) << 5 | (len.min(1 << 20) as i32) << 8)
    }

    /// Whether the next line is inside a code block.
    pub fn in_code(self) -> bool {
        self.as_fence().is_some()
    }

    fn as_fence(self) -> Option<(u8, usize)> {
        let c = if self.0 & 32 != 0 { b'~' } else { b'`' };
        (self.0 & 16 != 0).then_some((c, (self.0 >> 8) as usize))
    }
}

/// Styles one line, given without its line break. The lengths add up to `line.len()`.
pub fn style_line(line: &str, state: State) -> (Vec<(usize, Tok)>, State) {
    let mut toks = vec![Tok::Text; line.len()];
    let next = Line { text: line, bytes: line.as_bytes(), toks: &mut toks }.run(state);
    let mut out: Vec<(usize, Tok)> = Vec::new();
    for tok in toks {
        match out.last_mut() {
            Some((len, last)) if *last == tok => *len += 1,
            _ => out.push((1, tok)),
        }
    }
    (out, next)
}

struct Line<'a> {
    text: &'a str,
    bytes: &'a [u8],
    toks: &'a mut [Tok],
}

impl Line<'_> {
    fn run(&mut self, state: State) -> State {
        let len = self.bytes.len();
        let trimmed = self.text.trim();
        if let Some((c, opened)) = state.as_fence() {
            self.toks.fill(Tok::Code);
            let closes = trimmed.len() >= opened && trimmed.bytes().all(|b| b == c);
            return if closes { State::NORMAL } else { state };
        }
        let mut at;
        match state {
            State::START if self.text.trim_end() == "---" => {
                self.toks.fill(Tok::Html);
                return State::FRONT_MATTER;
            }
            State::FRONT_MATTER => {
                self.toks.fill(Tok::Html);
                let closes = matches!(self.text.trim_end(), "---" | "...");
                return if closes { State::NORMAL } else { state };
            }
            State::COMMENT => match self.text.find("-->") {
                None => {
                    self.toks.fill(Tok::Html);
                    return state;
                }
                Some(end) => {
                    at = end + 3;
                    self.toks[..at].fill(Tok::Html);
                }
            },
            _ => {
                if let Some(fence) = fence_start(trimmed) {
                    self.toks.fill(Tok::Code);
                    return fence;
                }
                if is_rule(trimmed) {
                    self.toks.fill(Tok::Mark);
                    return State::NORMAL;
                }
                at = self.prefix();
            }
        }
        let hashes = self.run_length(at, b'#');
        let mut base = Tok::Text;
        if (1..=6).contains(&hashes) && matches!(self.bytes.get(at + hashes), None | Some(b' ')) {
            let end = (at + hashes + 1).min(len);
            self.toks[at..end].fill(Tok::Mark);
            at = end;
            base = Tok::Heading;
        }
        // A comment left open here continues on the next line.
        let open = self.text[at..].rfind("<!--").map(|found| at + found);
        let open = open.filter(|&open| !self.text[open..].contains("-->"));
        self.inline(at, open.unwrap_or(len), base);
        match open {
            Some(open) => {
                self.toks[open..].fill(Tok::Html);
                State::COMMENT
            }
            None => State::NORMAL,
        }
    }

    /// Styles quote and list markers at the start of the line and returns where they end.
    fn prefix(&mut self) -> usize {
        let mut at = 0;
        loop {
            let start = at + self.bytes[at..].iter().take_while(|b| b.is_ascii_whitespace()).count();
            let rest = &self.bytes[start.min(self.bytes.len())..];
            let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            let (len, tok) = match rest.get(digits) {
                Some(b'>') if digits == 0 => (1, Tok::Mark),
                Some(b'-' | b'*' | b'+') if digits == 0 => (1, Tok::Bullet),
                Some(b'.' | b')') if (1..=9).contains(&digits) => (digits + 1, Tok::Bullet),
                _ => return at,
            };
            let spaced = rest.get(len).is_some_and(|b| *b == b' ' || *b == b'\t');
            if tok == Tok::Bullet && !spaced {
                return at;
            }
            let mut end = start + len + spaced as usize;
            if tok == Tok::Bullet
                && ["[ ] ", "[x] ", "[X] "].iter().any(|task| self.text[end..].starts_with(task))
            {
                end += 4;
            }
            self.toks[start..end].fill(tok);
            at = end;
        }
    }

    fn run_length(&self, at: usize, c: u8) -> usize {
        self.bytes[at..].iter().take_while(|&&b| b == c).count()
    }

    /// Whether the byte before or after a delimiter belongs to a word. Non-ASCII counts as one.
    fn wordy(&self, at: usize) -> bool {
        self.bytes.get(at).is_some_and(|b| b.is_ascii_alphanumeric() || *b >= 0x80)
    }

    fn blank(&self, at: usize) -> bool {
        self.bytes.get(at).is_none_or(u8::is_ascii_whitespace)
    }

    fn inline(&mut self, start: usize, end: usize, base: Tok) {
        self.toks[start..end].fill(base);
        let mut at = start;
        while at < end {
            let c = self.bytes[at];
            at = match c {
                b'\\' => at + 1 + self.bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation) as usize,
                b'`' => self.code(at, end),
                b'*' | b'_' | b'~' => self.emphasis(at, end, base),
                b'[' => self.link(at, at, end).unwrap_or(at + 1),
                b'!' if self.bytes.get(at + 1) == Some(&b'[') => {
                    self.link(at, at + 1, end).unwrap_or(at + 2)
                }
                b'<' => self.angle(at, end).unwrap_or(at + 1),
                b'h' if at == 0 || !self.wordy(at - 1) => self.url(at, end).unwrap_or(at + 1),
                _ => at + 1,
            };
        }
    }

    fn code(&mut self, at: usize, end: usize) -> usize {
        let len = self.run_length(at, b'`');
        let end = end.min(at + len + REACH);
        let mut close = at + len;
        while close < end {
            let run = self.run_length(close, b'`');
            if run == len {
                self.toks[at..close + run].fill(Tok::Code);
                return close + run;
            }
            close += run.max(1);
        }
        at + len
    }

    fn emphasis(&mut self, at: usize, end: usize, base: Tok) -> usize {
        let c = self.bytes[at];
        let len = self.run_length(at, c);
        let open = at + len;
        let usable = if c == b'~' { len == 2 } else { len <= 3 };
        if !usable || self.blank(open) || (c == b'_' && at > 0 && self.wordy(at - 1)) {
            return open;
        }
        let mut close = open;
        let end = end.min(open + REACH);
        while close < end {
            let run = self.run_length(close, c);
            let after = close + run;
            // `**a *b***` ends with a run of three: the last two close the outer pair.
            let matches = run == len || (run >= 3 && len < 3);
            if matches && !self.blank(close - 1) && !(c == b'_' && self.wordy(after)) {
                let inner_end = after - len;
                self.inline(open, inner_end, combine(base, c, len));
                self.toks[at..open].fill(Tok::Mark);
                self.toks[inner_end..after].fill(Tok::Mark);
                return after;
            }
            close = if self.bytes[close] == b'\\' { close + 2 } else { close + run.max(1) };
        }
        open
    }

    /// `[text](target)`, with `start` at the `[` or at the `!` of an image.
    fn link(&mut self, start: usize, open: usize, end: usize) -> Option<usize> {
        let close = self.closing(open, end, b'[', b']')?;
        if self.bytes.get(close + 1) != Some(&b'(') {
            return None;
        }
        let last = self.closing(close + 1, end, b'(', b')')?;
        self.toks[start..=open].fill(Tok::Mark);
        self.toks[open + 1..close].fill(Tok::Link);
        self.toks[close..close + 2].fill(Tok::Mark);
        self.toks[close + 2..last].fill(Tok::Url);
        self.toks[last] = Tok::Mark;
        Some(last + 1)
    }

    fn closing(&self, open: usize, end: usize, up: u8, down: u8) -> Option<usize> {
        let (mut depth, mut at) = (0, open);
        let end = end.min(open + REACH);
        while at < end {
            match self.bytes[at] {
                b'\\' => at += 1,
                b if b == up => depth += 1,
                b if b == down => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(at);
                    }
                }
                _ => {}
            }
            at += 1;
        }
        None
    }

    fn angle(&mut self, at: usize, end: usize) -> Option<usize> {
        let next = *self.bytes.get(at + 1)?;
        if !(next.is_ascii_alphabetic() || next == b'/' || next == b'!') {
            return None;
        }
        let end = end.min(at + REACH);
        let close = at + self.bytes[at..end].iter().position(|&b| b == b'>')? + 1;
        let inner = &self.text[at + 1..close];
        let is_url = inner.contains("://") && !inner.contains([' ', '=']);
        self.toks[at..close].fill(if is_url { Tok::Url } else { Tok::Html });
        Some(close)
    }

    fn url(&mut self, at: usize, end: usize) -> Option<usize> {
        let rest = &self.text[at..end];
        if !rest.starts_with("http://") && !rest.starts_with("https://") {
            return None;
        }
        let len = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | ')' | '"'));
        let url = rest[..len.unwrap_or(rest.len())].trim_end_matches(['.', ',', ';', ':', '!', '?', '*']);
        self.toks[at..at + url.len()].fill(Tok::Url);
        Some(at + url.len())
    }
}

fn combine(base: Tok, c: u8, len: usize) -> Tok {
    match (base, c, len) {
        (Tok::Heading, ..) => Tok::Heading,
        (_, b'~', _) | (Tok::Strike, ..) => Tok::Strike,
        (_, _, 3) | (Tok::BoldItalic, ..) | (Tok::Bold, _, 1) | (Tok::Italic, _, 2) => Tok::BoldItalic,
        (_, _, 2) => Tok::Bold,
        _ => Tok::Italic,
    }
}

fn fence_start(line: &str) -> Option<State> {
    let c = *line.as_bytes().first()?;
    let len = line.bytes().take_while(|&b| b == c).count();
    let valid = len >= 3 && (c == b'~' || (c == b'`' && !line[len..].contains('`')));
    valid.then(|| State::fence(c == b'~', len))
}

fn is_rule(line: &str) -> bool {
    let Some(c @ (b'-' | b'*' | b'_')) = line.bytes().next() else { return false };
    line.bytes().all(|b| b == c || b == b' ') && line.bytes().filter(|&b| b == c).count() >= 3
}
