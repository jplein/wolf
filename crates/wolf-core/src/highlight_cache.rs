//! The Markdown preview's code-block highlights, kept between renders by language and text.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

use crate::input::Nvim;
use crate::markdown::{BlockHighlight, CodeBlockInfo};
use crate::nvim::highlight_code_blocks;
use crate::render::DefaultColors;

/// Neovim's highlight answers for the code blocks of the latest preview render, by language and
/// text, shared by a core's preview windows.
///
/// An answer holds for one highlight state, so [`invalidate`](Self::invalidate) drops every answer
/// at a `wolf_theme` notification, and [`set_default_colours`](Self::set_default_colours) when the
/// editor's default colours change: Neovim's own colorscheme recolours on a background flip with
/// no `ColorScheme` event. A render keeps only its own blocks' answers, so the cache never holds
/// more than one document. Its lock is a leaf, never held across an `.await`.
#[derive(Clone, Default)]
pub(crate) struct HighlightCache {
    state: Arc<Mutex<CacheState>>,
}

/// What a [`HighlightCache`] guards.
#[derive(Default)]
struct CacheState {
    /// Advanced by every invalidation, so a render that asked Neovim before one stores nothing.
    epoch: u64,
    /// The default colours of the last `default_colors_set`.
    defaults: Option<DefaultColors>,
    /// Neovim's answer by language, then block text: `None` where it highlighted nothing.
    entries: HashMap<String, HashMap<String, Option<BlockHighlight>>>,
}

impl HighlightCache {
    /// Drops every answer: the colorscheme may have changed.
    pub(crate) fn invalidate(&self) {
        let mut state = self.state.lock();
        state.epoch = state.epoch.wrapping_add(1);
        state.entries.clear();
    }

    /// The epoch, which every invalidation advances: a preview body rendered at an older one
    /// may carry stale colours.
    pub(crate) fn epoch(&self) -> u64 {
        self.state.lock().epoch
    }

    /// Records the editor's default colours, and drops every answer when they changed.
    pub(crate) fn set_default_colours(&self, defaults: DefaultColors) {
        let changed = {
            let mut state = self.state.lock();
            let changed = state.defaults != Some(defaults);
            state.defaults = Some(defaults);
            changed
        };
        if changed {
            self.invalidate();
        }
    }

    /// The highlights of `blocks`, aligned by index: the answers the cache holds, and Neovim's
    /// for the blocks it does not hold, asked in one call.
    ///
    /// A block without a language is never asked, since Neovim answers `false` for it. When the
    /// call fails, the blocks it asked render plain and nothing is stored, so the next render asks
    /// again.
    pub(crate) async fn highlights(
        &self,
        nvim: &Nvim,
        blocks: &[CodeBlockInfo],
    ) -> Vec<Option<BlockHighlight>> {
        let (epoch, mut known, misses) = self.lookup(blocks);
        if !misses.is_empty() {
            let asked: Vec<CodeBlockInfo> = misses.iter().map(|&i| blocks[i].clone()).collect();
            let Some(answers) = highlight_code_blocks(nvim, &asked).await else {
                return known;
            };
            for (i, answer) in misses.into_iter().zip(answers) {
                known[i] = answer;
            }
        }
        self.store(epoch, blocks, &known);
        known
    }

    /// The epoch, the answers held for `blocks`, and the indices of the blocks with a language
    /// the cache holds no answer for.
    fn lookup(&self, blocks: &[CodeBlockInfo]) -> (u64, Vec<Option<BlockHighlight>>, Vec<usize>) {
        let state = self.state.lock();
        let mut known = vec![None; blocks.len()];
        let mut misses = Vec::new();
        for (i, block) in blocks.iter().enumerate() {
            let Some(lang) = block.lang.as_deref() else {
                continue;
            };
            let cached = state
                .entries
                .get(lang)
                .and_then(|texts| texts.get(&block.text));
            match cached {
                Some(answer) => known[i] = answer.clone(),
                None => misses.push(i),
            }
        }
        (state.epoch, known, misses)
    }

    /// Replaces the held answers with `answers` for `blocks`, unless the cache was invalidated
    /// after `epoch`.
    fn store(&self, epoch: u64, blocks: &[CodeBlockInfo], answers: &[Option<BlockHighlight>]) {
        let mut entries: HashMap<String, HashMap<String, Option<BlockHighlight>>> = HashMap::new();
        for (block, answer) in blocks.iter().zip(answers) {
            if let Some(lang) = &block.lang {
                let texts = entries.entry(lang.clone()).or_default();
                texts.insert(block.text.clone(), answer.clone());
            }
        }
        let mut state = self.state.lock();
        if state.epoch == epoch {
            state.entries = entries;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Rgb;

    /// A block of `text` in `lang`.
    fn block(lang: &str, text: &str) -> CodeBlockInfo {
        CodeBlockInfo {
            lang: Some(lang.to_string()),
            text: text.to_string(),
        }
    }

    /// An answer with no spans.
    fn answer() -> Option<BlockHighlight> {
        Some(BlockHighlight { spans: Vec::new() })
    }

    /// Default colours with background `bg`.
    fn defaults(bg: u32) -> DefaultColors {
        DefaultColors {
            fg: None,
            bg: Some(Rgb::from_packed(bg)),
            special: None,
        }
    }

    /// Whether the cache holds an answer for `block`.
    fn holds(cache: &HighlightCache, block: &CodeBlockInfo) -> bool {
        cache.lookup(std::slice::from_ref(block)).2.is_empty()
    }

    #[test]
    fn a_store_after_an_invalidation_is_dropped() {
        let cache = HighlightCache::default();
        let blocks = [block("lua", "local a = 1\n")];
        let (epoch, _, misses) = cache.lookup(&blocks);
        assert_eq!(misses, [0], "an empty cache must miss the block");

        cache.invalidate();
        cache.store(epoch, &blocks, &[answer()]);

        assert!(
            !holds(&cache, &blocks[0]),
            "an answer asked before an invalidation must not be stored after it"
        );
    }

    #[test]
    fn only_a_change_of_the_default_colours_drops_the_answers() {
        let cache = HighlightCache::default();
        let blocks = [block("lua", "local a = 1\n")];
        cache.set_default_colours(defaults(0x0011_1111));
        let (epoch, _, _) = cache.lookup(&blocks);
        cache.store(epoch, &blocks, &[answer()]);
        assert!(
            holds(&cache, &blocks[0]),
            "premise: the stored answer must hit"
        );

        cache.set_default_colours(defaults(0x0011_1111));
        assert!(
            holds(&cache, &blocks[0]),
            "the same default colours again must keep the answers"
        );

        cache.set_default_colours(defaults(0x00ee_eeee));
        assert!(
            !holds(&cache, &blocks[0]),
            "changed default colours must drop the answers"
        );
    }

    #[test]
    fn a_render_keeps_only_its_own_blocks() {
        let cache = HighlightCache::default();
        // A and B differ in language too, so A's answer is not merely overwritten under B's.
        let a = block("rust", "let a = 1;\n");
        let b = block("lua", "local b = 2\n");
        let (epoch, _, _) = cache.lookup(&[]);
        cache.store(epoch, &[a.clone(), b.clone()], &[answer(), answer()]);
        assert!(holds(&cache, &a), "premise: the first render must keep A");

        cache.store(epoch, std::slice::from_ref(&b), &[answer()]);

        assert!(holds(&cache, &b), "the second render must keep its own B");
        assert!(
            !holds(&cache, &a),
            "the second render, which held no A, must drop A's answer"
        );
    }
}
