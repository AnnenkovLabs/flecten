use std::collections::VecDeque;

use fl_base::BoxFuture;
use fl_base::strings::lossy;
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::task::JoinSet;

/// Keeps the start and the end of an output, so that an error at its end is never lost.
pub struct OutputEnds {
    limit: usize,
    head: Vec<u8>,
    tail: VecDeque<u8>,
    omitted: u64,
}

impl OutputEnds {
    /// Each end holds at most `limit` bytes.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            head: Vec::new(),
            tail: VecDeque::new(),
            omitted: 0,
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let room = (self.limit - self.head.len()).min(bytes.len());
        let (head, rest) = bytes.split_at(room);
        self.head.extend_from_slice(head);
        let skipped = rest.len().saturating_sub(self.limit);
        let rest = &rest[skipped..];
        let excess = (self.tail.len() + rest.len()).saturating_sub(self.limit);
        self.tail.drain(..excess);
        self.tail.extend(rest);
        self.omitted += (skipped + excess) as u64;
    }

    /// Bytes dropped between the ends.
    pub fn omitted(&self) -> u64 {
        self.omitted
    }

    /// The output as text, with `marker` in the place of what is missing.
    pub fn text(self, marker: &str) -> String {
        let Self {
            mut head,
            tail,
            omitted,
            ..
        } = self;
        // Windows shells write a byte order mark before their output.
        if head.starts_with("\u{feff}".as_bytes()) {
            head.drain(..3);
        }
        if omitted == 0 {
            head.extend(tail);
            return lossy(head);
        }
        let cut = tail.iter().take_while(|&&byte| byte & 0xc0 == 0x80).count();
        let tail: Vec<u8> = tail.into_iter().skip(cut).collect();
        if let Err(error) = std::str::from_utf8(&head)
            && error.error_len().is_none()
        {
            head.truncate(error.valid_up_to());
        }
        lossy(head) + marker + &lossy(tail)
    }
}

/// Runs the readers of the pipes of one process as one task. Each goes on in the order in which its
/// pipe got something, so an error message keeps its place between the lines around it. Tasks of
/// their own would race.
pub(crate) fn read_in_order(pipes: Vec<BoxFuture<'static, ()>>) -> JoinSet<()> {
    let mut pipes: FuturesUnordered<_> = pipes.into_iter().collect();
    let mut task = JoinSet::new();
    task.spawn(async move { while pipes.next().await.is_some() {} });
    task
}

#[cfg(test)]
mod tests {
    use super::OutputEnds;

    fn collect(limit: usize, pieces: &[&str]) -> (u64, String) {
        let mut output = OutputEnds::new(limit);
        for piece in pieces {
            output.push(piece.as_bytes());
        }
        (output.omitted(), output.text("|"))
    }

    #[test]
    fn keeps_both_ends() {
        assert_eq!(collect(4, &["ab", "cdef"]), (0, "abcdef".to_owned()));
        assert_eq!(collect(4, &["abcdefgh"]), (0, "abcdefgh".to_owned()));
        assert_eq!(collect(4, &["abcdefghi"]), (1, "abcd|fghi".to_owned()));
        assert_eq!(
            collect(4, &["abcde", "fgh", "ijklmnop"]),
            (8, "abcd|mnop".to_owned())
        );
        assert_eq!(
            collect(4, &["abcde", "fgh", "ij"]),
            (2, "abcd|ghij".to_owned())
        );
    }

    #[test]
    fn a_byte_order_mark_is_left_out() {
        assert_eq!(collect(4, &["\u{feff}ab"]), (0, "ab".to_owned()));
        assert_eq!(collect(9, &["a\u{feff}b"]), (0, "a\u{feff}b".to_owned()));
    }

    #[test]
    fn a_character_is_never_cut() {
        assert_eq!(collect(3, &["ab\u{e9}cd"]), (0, "ab\u{e9}cd".to_owned()));
        assert_eq!(collect(3, &["ab\u{e9}xx\u{e9}cd"]), (4, "ab|cd".to_owned()));
    }
}
