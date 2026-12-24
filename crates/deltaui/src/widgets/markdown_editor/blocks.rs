//! Views in place of a picture's line or a code block: the editor finds these blocks and makes
//! room for them in the text, the app says what is shown there.
//!
//! The document ([`Doc`](crate::widgets::text_doc::Doc)) keeps the list of blocks and gives each
//! an id that stays while the text around and in it changes, so that its view stays too.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use deltaui_reactive::{Owner, Signal, untrack};
use taffy::NodeId;
use taffy::prelude::*;

use super::LinkTarget;
use crate::tree::with_tree;
use crate::view::Element;

/// A part of the text that [`blocks`](super::MarkdownEditorView::blocks) can show a view for.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum MarkdownBlock {
    /// A line with nothing but `![[picture.png]]` or `![text](address)`.
    Image {
        /// What it embeds.
        target: LinkTarget,
        /// The text that describes it, or the part after a `|`; for `![[…]]` without one the
        /// target.
        text: String,
    },
    /// A fenced code block.
    Code {
        /// The first word after the opening fence, such as `mermaid`.
        language: String,
        /// The lines between the fences. Changes while they are edited; the view stays.
        code: Signal<String>,
    },
}

/// What a block is made from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Source {
    Image(LinkTarget, String),
    Code(Rc<str>, String),
}

impl Source {
    /// Whether the view of `self` can show `other` after an update.
    fn becomes(&self, other: &Self) -> bool {
        matches!((self, other), (Self::Code(a, _), Self::Code(b, _)) if a == b)
    }
}

/// A block in a document.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub id: u64,
    /// Its paragraphs.
    pub lines: Range<usize>,
    pub source: Source,
    /// The height of its view; `None` if it has none and is shown as text.
    pub height: Option<f32>,
}

/// The blocks of a document.
#[derive(Default)]
pub(crate) struct Blocks {
    pub list: Vec<Block>,
    /// Goes up when a block comes, goes or changes.
    pub version: u64,
    last_id: u64,
}

impl Blocks {
    /// Takes over what is in the text now. A block that is still there keeps its id.
    pub(crate) fn update(&mut self, found: Vec<(Range<usize>, Source)>) {
        let same = self.list.len() == found.len()
            && (self.list.iter().zip(&found)).all(|(b, (_, source))| b.source == *source);
        if same {
            for (b, (lines, _)) in self.list.iter_mut().zip(found) {
                b.lines = lines;
            }
            return;
        }
        self.version += 1;
        let mut old: Vec<Option<Block>> = std::mem::take(&mut self.list)
            .into_iter()
            .map(Some)
            .collect();
        let mut take = |fits: &dyn Fn(&Source) -> bool| {
            old.iter_mut()
                .find(|b| b.as_ref().is_some_and(|b| fits(&b.source)))
                .and_then(Option::take)
        };
        // First what is unchanged, so that an edited block doesn't take the view of another.
        let mut kept: Vec<Option<Block>> = found
            .iter()
            .map(|(_, source)| take(&|b| b == source))
            .collect();
        for (slot, (_, source)) in kept.iter_mut().zip(&found) {
            if slot.is_none() {
                *slot = take(&|b| b.becomes(source));
            }
        }
        for (slot, (lines, source)) in kept.into_iter().zip(found) {
            let (id, height) = slot.map_or_else(
                || {
                    self.last_id += 1;
                    (self.last_id, None)
                },
                |b| (b.id, b.height),
            );
            self.list.push(Block {
                id,
                lines,
                source,
                height,
            });
        }
    }
}

pub(crate) type Build = Rc<dyn Fn(MarkdownBlock) -> Option<Element>>;

/// The view of a block, or that the app has none for it.
struct Shown {
    owner: Owner,
    code: Signal<String>,
    /// The box that holds the view, and where its top was put.
    cell: Option<(NodeId, Cell<f32>)>,
}

/// The views of an editor's blocks.
pub(crate) struct Views {
    /// Lies under the text and scrolls with it.
    pub layer: NodeId,
    build: Build,
    parent: Option<Owner>,
    shown: RefCell<HashMap<u64, Shown>>,
    version: Cell<u64>,
}

impl Views {
    pub(crate) fn new(build: Build) -> Self {
        let layer = with_tree(|t| {
            let l = t.new_box(Style {
                position: Position::Absolute,
                inset: Rect::zero(),
                overflow: taffy::Point {
                    x: taffy::Overflow::Hidden,
                    y: taffy::Overflow::Hidden,
                },
                ..Default::default()
            });
            t.set_clip(l, true);
            l
        });
        Self {
            layer,
            build,
            parent: Owner::current(),
            shown: RefCell::default(),
            version: Cell::new(0),
        }
    }

    /// Whether the views are not those of this version of the blocks.
    pub(crate) fn is_behind(&self, version: u64) -> bool {
        self.version.get() != version
    }

    /// Builds the views of new blocks and drops those of old ones. Calls the app, so nothing may
    /// be borrowed.
    pub(crate) fn update(&self, version: u64, blocks: &[Block]) {
        self.version.set(version);
        let gone: Vec<Shown> = {
            let mut shown = self.shown.borrow_mut();
            let ids: Vec<u64> = shown
                .keys()
                .filter(|id| blocks.iter().all(|b| b.id != **id))
                .copied()
                .collect();
            ids.iter().filter_map(|id| shown.remove(id)).collect()
        };
        for old in gone {
            old.owner.dispose();
            if let Some((cell, _)) = old.cell {
                with_tree(|t| t.remove_subtree(cell));
            }
        }
        for b in blocks {
            let known = self.shown.borrow().get(&b.id).map(|s| s.code);
            match (known, &b.source) {
                (Some(code), Source::Code(_, text)) => {
                    code.set_if_changed(text.clone());
                }
                (Some(_), Source::Image(..)) => {}
                (None, source) => {
                    let shown = self.show(source);
                    self.shown.borrow_mut().insert(b.id, shown);
                }
            }
        }
    }

    fn show(&self, source: &Source) -> Shown {
        let owner = crate::control::child_owner(self.parent);
        let (code, element) = owner.with(|| {
            let code = Signal::new(match source {
                Source::Code(_, text) => text.clone(),
                Source::Image(..) => String::new(),
            });
            let block = match source.clone() {
                Source::Image(target, text) => MarkdownBlock::Image { target, text },
                Source::Code(language, _) => MarkdownBlock::Code {
                    language: language.to_string(),
                    code,
                },
            };
            (code, untrack(|| (self.build)(block)))
        });
        let cell = element.map(|e| {
            with_tree(|t| {
                let cell = t.new_box(Style {
                    display: Display::Flex,
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::START,
                    position: Position::Absolute,
                    inset: Rect {
                        left: length(0.0),
                        right: length(0.0),
                        top: length(0.0),
                        bottom: auto(),
                    },
                    ..Default::default()
                });
                t.add_child(cell, e.id);
                t.add_child(self.layer, cell);
                (cell, Cell::new(0.0))
            })
        });
        Shown { owner, code, cell }
    }

    /// The height of a block's view as it was laid out last; `None` without a view.
    pub(crate) fn height(&self, id: u64) -> Option<f32> {
        let shown = self.shown.borrow();
        let (cell, _) = shown.get(&id)?.cell.as_ref()?;
        Some(with_tree(|t| t.size_of(*cell).1))
    }

    /// Puts the view of a block at the height `top` of the text; whether it moved.
    pub(crate) fn place(&self, id: u64, top: f32) -> bool {
        let shown = self.shown.borrow();
        let Some((cell, at)) = shown.get(&id).and_then(|s| s.cell.as_ref()) else {
            return false;
        };
        if at.replace(top) == top {
            return false;
        }
        with_tree(|t| t.set_base(*cell, |b| b.inset.top = length(top)));
        true
    }

    pub(crate) fn dispose(&self) {
        for (_, shown) in self.shown.take() {
            shown.owner.dispose();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(lang: &str, text: &str) -> Source {
        Source::Code(lang.into(), text.into())
    }

    fn ids(b: &Blocks) -> Vec<u64> {
        b.list.iter().map(|b| b.id).collect()
    }

    #[test]
    fn a_block_keeps_its_id_while_it_is_edited_and_moved() {
        let mut b = Blocks::default();
        b.update(vec![(0..3, code("m", "a")), (4..7, code("m", "b"))]);
        assert_eq!(ids(&b), [1, 2]);
        let version = b.version;
        b.update(vec![(1..4, code("m", "a")), (5..8, code("m", "b"))]);
        assert_eq!((ids(&b), b.version), (vec![1, 2], version), "only moved");
        assert_eq!(b.list[1].lines, 5..8);
        b.update(vec![(0..3, code("m", "a")), (4..7, code("m", "bc"))]);
        assert_eq!(ids(&b), [1, 2]);
        assert!(b.version > version);
        // The first one goes: the second keeps its own.
        b.update(vec![(0..3, code("m", "bc"))]);
        assert_eq!(ids(&b), [2]);
        b.update(vec![(0..3, code("other", "bc"))]);
        assert_eq!(ids(&b), [3]);
    }
}
