//! A visual row whose offsets remain in source UTF-8 bytes.
use gpui::{App, Pixels, Point, ShapedLine, SharedString, TextAlign, Window, point, px};
use std::ops::Range;

pub(crate) struct InlineFragment {
    pub(crate) range: Range<usize>,
    pub(crate) x: Pixels,
    pub(crate) width: Pixels,
    pub(crate) text: Option<ShapedLine>,
}

pub(crate) struct InputLine {
    pub(crate) len: usize,
    pub(crate) width: Pixels,
    pub(crate) text: SharedString,
    content: Content,
}
// A shaped row is boxed: `ShapedLine` keeps its decoration runs inline, kilobytes
// per row, and a long wrapped line lays out tens of thousands of unshaped rows
// that would otherwise each be that large. Only shaped rows near the viewport
// pay the allocation.
enum Content {
    Text(Box<ShapedLine>),
    Inline(Vec<InlineFragment>),
}
impl From<ShapedLine> for InputLine {
    fn from(line: ShapedLine) -> Self {
        Self {
            len: line.len,
            width: line.width,
            text: line.text.clone(),
            content: Content::Text(Box::new(line)),
        }
    }
}
impl InputLine {
    pub(crate) fn inline(text: SharedString, fragments: Vec<InlineFragment>) -> Self {
        let width = fragments.last().map_or(px(0.), |f| f.x + f.width);
        Self {
            len: text.len(),
            text,
            width,
            content: Content::Inline(fragments),
        }
    }
    /// A row away from the viewport, keeping its length without being shaped.
    ///
    /// It has no glyphs and no width: it is never painted where it can be seen, and only its
    /// length is needed to place the rows after it.
    pub(crate) fn unshaped(len: usize) -> Self {
        Self {
            len,
            width: px(0.),
            text: SharedString::default(),
            content: Content::Inline(Vec::new()),
        }
    }
    /// Godot-style visual/logical map for this row.
    ///
    /// GPUI's `LineLayout` lookups assume a glyph's logical byte index and its
    /// x rise together. In an RTL run glyphs are stored in visual order, so
    /// that assumption breaks the caret, selection and click mapping. The
    /// `gpui-bidi` map keeps both orders and gets direction from UAX #9 levels,
    /// which is correct even at run edges. Pure LTR rows keep GPUI's cheaper
    /// path.
    #[cfg(feature = "gpui-pre")]
    fn bidi_map(&self) -> Option<gpui_bidi::VisualMap> {
        match &self.content {
            Content::Text(line) => {
                let map = gpui_bidi::shaped::map_of(&**line, self.len);
                map.is_bidi().then_some(map)
            }
            Content::Inline(_) => None,
        }
    }

    pub(crate) fn x_for_index(&self, ix: usize) -> Pixels {
        #[cfg(feature = "gpui-pre")]
        if let Some(map) = self.bidi_map() {
            return px(map.x_for_index(ix));
        }
        match &self.content {
            Content::Text(line) => line.x_for_index(ix),
            Content::Inline(fragments) => {
                for f in fragments {
                    if ix < f.range.end {
                        return f.x
                            + f.text.as_ref().map_or(
                                if ix <= f.range.start { px(0.) } else { f.width },
                                |line| {
                                    let local = ix.saturating_sub(f.range.start);
                                    #[cfg(feature = "gpui-pre")]
                                    {
                                        let map = gpui_bidi::shaped::map_of(
                                            line,
                                            f.range.end - f.range.start,
                                        );
                                        if map.is_bidi() {
                                            return px(map.x_for_index(local));
                                        }
                                    }
                                    line.x_for_index(local)
                                },
                            );
                    }
                }
                self.width
            }
        }
    }
    pub(crate) fn closest_index_for_x(&self, x: Pixels) -> usize {
        #[cfg(feature = "gpui-pre")]
        if let Some(map) = self.bidi_map() {
            return map.index_for_x(f32::from(x));
        }
        match &self.content {
            Content::Text(line) => line.closest_index_for_x(x),
            Content::Inline(fragments) => {
                for f in fragments {
                    if x <= f.x + f.width {
                        return f.text.as_ref().map_or(
                            if x - f.x < f.width / 2. {
                                f.range.start
                            } else {
                                f.range.end
                            },
                            |line| {
                                #[cfg(feature = "gpui-pre")]
                                {
                                    let map = gpui_bidi::shaped::map_of(
                                        line,
                                        f.range.end - f.range.start,
                                    );
                                    if map.is_bidi() {
                                        return f.range.start
                                            + map.index_for_x(f32::from(x - f.x));
                                    }
                                }
                                f.range.start + line.closest_index_for_x(x - f.x)
                            },
                        );
                    }
                }
                self.len
            }
        }
    }
    pub(crate) fn index_for_x(&self, x: Pixels) -> Option<usize> {
        #[cfg(feature = "gpui-pre")]
        if let Some(map) = self.bidi_map() {
            return Some(map.index_for_x(f32::from(x)));
        }
        match &self.content {
            Content::Text(line) => line.index_for_x(x),
            Content::Inline(_) => {
                (x >= px(0.) && x <= self.width).then(|| self.closest_index_for_x(x))
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, false, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_background(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, true, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_pass(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        background: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let paint = |line: &ShapedLine, pos, align, width, window: &mut Window, cx: &mut App| {
            if background {
                let _ = line.paint_background(pos, height, align, width, window, cx);
            } else {
                let _ = line.paint(pos, height, align, width, window, cx);
            }
        };
        match &self.content {
            Content::Text(line) => paint(line, pos, align, width, window, cx),
            Content::Inline(fragments) => {
                let remaining = (width.unwrap_or(self.width) - self.width).max(px(0.));
                let offset = match align {
                    TextAlign::Right => remaining,
                    TextAlign::Center => remaining / 2.,
                    _ => px(0.),
                };
                for f in fragments {
                    if let Some(line) = &f.text {
                        paint(
                            line,
                            pos + point(offset + f.x, px(0.)),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            }
        }
    }
}
