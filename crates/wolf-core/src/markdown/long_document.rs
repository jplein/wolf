//! The long document: a Markdown file of a novel's shape, which the measurements of typing on an
//! edit-in-place page and every test that needs a long document take from [`generate`], so that
//! each of them reads the same text.
//!
//! [`generate`] writes a title, then chapters, each a `##` heading over a run of paragraphs
//! hard-wrapped at [`WRAP`] columns, most of them short, as dialogue is, with a blank line between
//! blocks. Each chapter also holds one list, one block quote and one footnote reference with its
//! definition. The words come from [`WORDS`] and every choice from [`Draws`] seeded with
//! [`SEED`], so it writes the same bytes for a line count on every platform and at every run.

/// The lines [`generate`] writes by default, about those of the book whose shape it has.
pub const DEFAULT_LINES: usize = 21_700;

/// The column a paragraph's lines wrap at.
pub const WRAP: usize = 70;

/// The most lines one block takes, which a paragraph of the most lines does.
pub const MAX_BLOCK_LINES: usize = 50;

/// The lines a chapter runs to, its blank lines included, once its list, note and quote stand.
const CHAPTER_LINES: usize = 145;

/// The document's title.
const TITLE: &str = "The Generated Book";

/// The seed every choice is drawn from.
const SEED: u64 = 0x5745_4C46_5345_4544;

/// The words the text is drawn from, a space between each two.
const WORDS: &str = "the a and of to in was he she it that his her with for on at as but not they \
    had from by one all said were there when would what into could them out then over back down \
    only little long after through before again house road river window morning evening letter \
    garden silence stone light door hand face voice water winter summer field village kitchen \
    table candle shadow harbour station promise answer question remembered walked turned looked \
    listened waited carried opened closed slowly quietly suddenly perhaps nothing something \
    everything nobody somewhere afterwards understood beginning together between without across \
    beneath towards already certainly yesterday tomorrow brother sister mother father stranger \
    doctor captain teacher neighbour careful tired bright narrow heavy empty golden distant \
    ordinary patient unfinished";

/// Writes the long document of `lines` lines, give or take its last block: it ends with the first
/// block that brings it to `lines` lines or more, so it holds at most `lines` plus
/// [`MAX_BLOCK_LINES`], and every line ends with a newline. A document of fewer lines is the
/// start of one of more, to a block's end.
#[must_use]
pub fn generate(lines: usize) -> String {
    let mut draw = Draw {
        draws: Draws::new(SEED),
        words: WORDS.split(' ').collect(),
    };
    let mut text = Text::default();
    text.push(&[format!("# {TITLE}")]);
    let mut chapter = 0;
    while text.lines < lines {
        chapter += 1;
        for block in draw.chapter(chapter) {
            if text.lines >= lines {
                break;
            }
            text.push(&block);
        }
    }
    text.out
}

/// The document as it grows, and its line count.
#[derive(Default)]
struct Text {
    out: String,
    lines: usize,
}

impl Text {
    /// Appends `block`, after a blank line unless it is the first.
    fn push(&mut self, block: &[String]) {
        if self.lines > 0 {
            self.out.push('\n');
            self.lines += 1;
        }
        for line in block {
            self.out.push_str(line);
            self.out.push('\n');
        }
        self.lines += block.len();
    }
}

/// The SplitMix64 generator every choice of the text is drawn from, which a test that draws
/// choices of its own takes too, so that it draws the same numbers on every platform.
pub struct Draws {
    state: u64,
}

impl Draws {
    /// The generator seeded with `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// The next 64 bits.
    pub fn bits(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, which is above `0`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.bits() % n as u64) as usize
    }
}

/// The generator every choice of the text is drawn from, and the words it draws.
struct Draw {
    draws: Draws,
    words: Vec<&'static str>,
}

impl Draw {
    /// A number below `n`.
    fn below(&mut self, n: usize) -> usize {
        self.draws.below(n)
    }

    /// A number from `lo` to `hi`, both included.
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    /// A word of [`WORDS`], capitalized when `start` says a sentence starts, and sometimes ending
    /// one with a full stop, which sets `start`, or ending a clause with a comma.
    fn word(&mut self, start: &mut bool) -> String {
        let k = self.below(self.words.len());
        let mut word = self.words[k].to_owned();
        if *start {
            word[..1].make_ascii_uppercase();
        }
        *start = false;
        match self.below(18) {
            0 | 1 => {
                word.push('.');
                *start = true;
            }
            2 => word.push(','),
            _ => {}
        }
        word
    }

    /// `rows` lines of words, each wrapped at `wrap` columns but the last, which wraps at a width
    /// from `last_lo` to `last_hi` and ends with a full stop.
    fn lines(&mut self, rows: usize, wrap: usize, last_lo: usize, last_hi: usize) -> Vec<String> {
        let mut out = Vec::with_capacity(rows);
        let mut start = true;
        let mut pending = None;
        for row in 0..rows {
            let width = if row + 1 == rows {
                self.range(last_lo, last_hi)
            } else {
                wrap
            };
            let mut line = match pending.take() {
                Some(word) => word,
                None => self.word(&mut start),
            };
            loop {
                let word = self.word(&mut start);
                if line.len() + 1 + word.len() > width {
                    pending = Some(word);
                    break;
                }
                line.push(' ');
                line.push_str(&word);
            }
            out.push(line);
        }
        if let Some(last) = out.last_mut() {
            if last.ends_with(',') {
                last.pop();
            }
            if !last.ends_with('.') {
                last.push('.');
            }
        }
        out
    }

    /// How many lines a paragraph takes: one for most, as a line of dialogue does, and up to
    /// [`MAX_BLOCK_LINES`] for a few.
    fn rows(&mut self) -> usize {
        match self.below(100) {
            0..=34 => 1,
            35..=54 => self.range(2, 4),
            55..=84 => self.range(5, 14),
            _ => self.range(15, MAX_BLOCK_LINES),
        }
    }

    /// A paragraph, a line of dialogue in quotes when it takes one line, which ends with the
    /// reference to footnote `note` when there is one.
    fn paragraph(&mut self, note: Option<usize>) -> Vec<String> {
        let rows = self.rows();
        let mut out = if rows == 1 {
            let line = self.lines(1, WRAP, 16, WRAP - 10).concat();
            vec![format!("\"{line}\"")]
        } else {
            self.lines(rows, WRAP, 16, WRAP - 8)
        };
        if let (Some(n), Some(last)) = (note, out.last_mut()) {
            last.push_str(&format!("[^{n}]"));
        }
        out
    }

    /// A list of three items of one line each.
    fn list(&mut self) -> Vec<String> {
        (0..3)
            .map(|_| format!("- {}", self.lines(1, WRAP, 12, 40).concat()))
            .collect()
    }

    /// The definition of footnote `n`, one line long.
    fn note(&mut self, n: usize) -> Vec<String> {
        let line = self.lines(1, WRAP, 20, WRAP - 10).concat();
        vec![format!("[^{n}]: {line}")]
    }

    /// A block quote of two to four lines.
    fn quote(&mut self) -> Vec<String> {
        let rows = self.range(2, 4);
        self.lines(rows, WRAP - 2, 16, WRAP - 10)
            .into_iter()
            .map(|line| format!("> {line}"))
            .collect()
    }

    /// The blocks of chapter `n`: its heading, then paragraphs until it holds its list after the
    /// second, its note after the fourth and its quote after the sixth, and [`CHAPTER_LINES`].
    fn chapter(&mut self, n: usize) -> Vec<Vec<String>> {
        let mut blocks = vec![vec![format!("## Chapter {n}")]];
        let mut paragraphs = 0;
        let lines = |blocks: &[Vec<String>]| blocks.iter().map(|b| b.len() + 1).sum::<usize>();
        while paragraphs < 6 || lines(&blocks) < CHAPTER_LINES {
            paragraphs += 1;
            blocks.push(self.paragraph((paragraphs == 4).then_some(n)));
            match paragraphs {
                2 => blocks.push(self.list()),
                4 => blocks.push(self.note(n)),
                6 => blocks.push(self.quote()),
                _ => {}
            }
        }
        blocks
    }
}
