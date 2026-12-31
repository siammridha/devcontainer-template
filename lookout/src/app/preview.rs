use std::path::{Component, Path, PathBuf};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSBackgroundColorAttributeName, NSFont,
    NSFontAttributeName, NSFontDescriptorSymbolicTraits, NSFontWeightBold,
    NSForegroundColorAttributeName, NSLinkAttributeName, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSStrikethroughStyleAttributeName, NSTextBlock,
    NSTextBlockLayer, NSTextBlockValueType, NSTextTable, NSTextTableBlock, NSTextView,
    NSUnderlineStyle,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString,
    NSNumber, NSPoint, NSRange, NSRectEdge, NSSize, NSString, ns_string,
};

use lookout::markdown::{Block, Mark, Run};
use lookout::syntax;

use super::file_window::Sizes;
use super::style::{ACC, CODE_BG, DIM, GRAY, INK, Rgba, WHITE, hex};

const BODY: f64 = 13.0;
const HEADINGS: [f64; 6] = [24.0, 20.0, 17.0, 15.0, 14.0, 13.0];
const INDENT: f64 = 18.0;
const SPACING: f64 = 10.0;
const FILL: Rgba = Rgba(WHITE, 0.07);
const RULE: Rgba = Rgba(WHITE, 0.15);
const QUOTE_BAR: Rgba = Rgba(GRAY, 0.6);
// AppKit sizes "unbounded" text with FLT_MAX; f64::MAX overflows its layout math.
const FLT_MAX: f64 = f32::MAX as f64;

fn anchor_key() -> &'static NSAttributedStringKey {
    ns_string!("LookoutAnchor")
}

pub fn text_view(mtm: MainThreadMarker) -> Retained<NSTextView> {
    // TextKit 2 has no NSTextTable, so the view starts on TextKit 1.
    let view = NSTextView::initUsingTextLayoutManager(NSTextView::alloc(mtm), false);
    view.setEditable(false);
    view.setSelectable(true);
    view.setDrawsBackground(true);
    view.setBackgroundColor(&hex(CODE_BG));
    view.setTextContainerInset(NSSize::new(24.0, 20.0));
    view.setVerticallyResizable(true);
    view.setHorizontallyResizable(false);
    view.setMinSize(NSSize::new(0.0, 0.0));
    view.setMaxSize(NSSize::new(FLT_MAX, FLT_MAX));
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    if let Some(container) = unsafe { view.textContainer() } {
        container.setSize(NSSize::new(0.0, FLT_MAX));
        container.setWidthTracksTextView(true);
    }
    view.setAccessibilityIdentifier(Some(ns_string!("file.preview")));
    view
}

pub fn is_web(link: &str) -> bool {
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| link.starts_with(scheme))
}

pub fn project_file(project: &Path, link: &str) -> Option<String> {
    let mut path = PathBuf::new();
    for part in Path::new(link).components() {
        match part {
            Component::ParentDir => {
                path.pop();
            }
            Component::CurDir => {}
            part => path.push(part),
        }
    }
    let rel = path.strip_prefix(project).ok()?.to_str()?.to_string();
    project.join(&rel).is_file().then_some(rel)
}

pub fn scroll_to(view: &NSTextView, name: &str) {
    let (Some(storage), Some(layout), Some(container)) = (unsafe {
        (
            view.textStorage(),
            view.layoutManager(),
            view.textContainer(),
        )
    }) else {
        return;
    };
    let Some(range) = heading_range(&storage, name) else {
        return;
    };
    let glyphs = unsafe {
        layout.glyphRangeForCharacterRange_actualCharacterRange(range, std::ptr::null_mut())
    };
    let rect = layout.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
    view.scrollPoint(NSPoint::new(
        0.0,
        rect.origin.y + view.textContainerOrigin().y,
    ));
}

fn heading_range(text: &NSAttributedString, name: &str) -> Option<NSRange> {
    let mut at = 0;
    while at < text.length() {
        let mut range = NSRange::new(at, 0);
        let value = unsafe { text.attribute_atIndex_effectiveRange(anchor_key(), at, &mut range) };
        let found = value
            .as_deref()
            .and_then(|v| v.downcast_ref::<NSString>())
            .is_some_and(|v| v.to_string() == name);
        if found {
            return Some(range);
        }
        at = range.end().max(at + 1);
    }
    None
}

pub fn styled(blocks: &[Block], base: &Path, sizes: &Sizes) -> Retained<NSAttributedString> {
    let mut out = Out {
        text: NSMutableAttributedString::new(),
        base,
        sizes,
        quotes: Vec::new(),
    };
    for (i, block) in blocks.iter().enumerate() {
        out.block(block, blocks.get(i + 1));
    }
    Retained::into_super(out.text)
}

fn font(size: f64, bold: bool, italic: bool) -> Retained<NSFont> {
    let plain = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    };
    if !italic {
        return plain;
    }
    let mut traits = NSFontDescriptorSymbolicTraits::TraitItalic;
    if bold {
        traits |= NSFontDescriptorSymbolicTraits::TraitBold;
    }
    let descriptor = plain
        .fontDescriptor()
        .fontDescriptorWithSymbolicTraits(traits);
    NSFont::fontWithDescriptor_size(&descriptor, size).unwrap_or(plain)
}

fn mono(size: f64, bold: bool) -> Retained<NSFont> {
    let weight = if bold {
        unsafe { NSFontWeightBold }
    } else {
        0.0
    };
    NSFont::monospacedSystemFontOfSize_weight(size, weight)
}

fn piece(
    text: &str,
    attrs: &[(&NSAttributedStringKey, &AnyObject)],
) -> Retained<NSAttributedString> {
    let (keys, values): (Vec<_>, Vec<_>) = attrs.iter().copied().unzip();
    let attributes = NSDictionary::from_slices(&keys, &values);
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attributes),
        )
    }
}

fn paragraph(blocks: &[Retained<NSTextBlock>], spacing: f64) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    style.setParagraphSpacing(spacing);
    style.setTextBlocks(&NSArray::from_retained_slice(blocks));
    style
}

fn edge(block: &NSTextBlock, layer: NSTextBlockLayer, edge: NSRectEdge, width: f64) {
    block.setWidth_type_forLayer_edge(width, NSTextBlockValueType::AbsoluteValueType, layer, edge);
}

fn line_under(width: f64, padding: f64, margin: f64) -> Retained<NSTextBlock> {
    let block = NSTextBlock::new();
    edge(&block, NSTextBlockLayer::Border, NSRectEdge::MaxY, width);
    edge(&block, NSTextBlockLayer::Padding, NSRectEdge::MaxY, padding);
    edge(&block, NSTextBlockLayer::Margin, NSRectEdge::MaxY, margin);
    block.setBorderColor_forEdge(Some(&hex(RULE)), NSRectEdge::MaxY);
    block
}

fn link_target(link: &str, base: &Path) -> String {
    if link.starts_with('#') || is_web(link) {
        return link.to_string();
    }
    let path = link.split('#').next().unwrap_or(link);
    base.join(path).to_string_lossy().into_owned()
}

struct Out<'a> {
    text: Retained<NSMutableAttributedString>,
    base: &'a Path,
    sizes: &'a Sizes,
    quotes: Vec<Retained<NSTextBlock>>,
}

impl Out<'_> {
    fn len(&self) -> usize {
        self.text.length()
    }

    fn px(&self, value: f64) -> f64 {
        value * self.sizes.scale()
    }

    fn quote(&mut self, depth: usize) {
        self.quotes.truncate(depth);
        while self.quotes.len() < depth {
            let block = NSTextBlock::new();
            edge(&block, NSTextBlockLayer::Border, NSRectEdge::MinX, 3.0);
            edge(
                &block,
                NSTextBlockLayer::Padding,
                NSRectEdge::MinX,
                self.px(12.0),
            );
            block.setBorderColor_forEdge(Some(&hex(QUOTE_BAR)), NSRectEdge::MinX);
            self.quotes.push(block);
        }
    }

    fn plain(&self, text: &str, font: &NSFont, color: Rgba) {
        let ink = hex(color);
        let attrs: [(&NSAttributedStringKey, &AnyObject); 2] = unsafe {
            [
                (NSFontAttributeName, font.as_ref()),
                (NSForegroundColorAttributeName, ink.as_ref()),
            ]
        };
        self.text.appendAttributedString(&piece(text, &attrs));
    }

    fn run(&self, run: &Run, size: f64, bold: bool, color: Rgba) {
        let bold = bold || run.bold;
        let font = if run.code {
            mono(size - self.px(1.0), bold)
        } else {
            font(size, bold, run.italic)
        };
        let ink = hex(if run.link.is_some() {
            Rgba::from(ACC)
        } else if run.image {
            DIM
        } else {
            color
        });
        let fill = hex(FILL);
        let strike = NSNumber::new_isize(NSUnderlineStyle::Single.0);
        let link = run
            .link
            .as_deref()
            .map(|l| NSString::from_str(&link_target(l, self.base)));
        let mut attrs: Vec<(&NSAttributedStringKey, &AnyObject)> = unsafe {
            vec![
                (NSFontAttributeName, font.as_ref()),
                (NSForegroundColorAttributeName, ink.as_ref()),
            ]
        };
        if run.code {
            attrs.push((unsafe { NSBackgroundColorAttributeName }, fill.as_ref()));
        }
        if run.strike {
            attrs.push((
                unsafe { NSStrikethroughStyleAttributeName },
                strike.as_ref(),
            ));
        }
        if let Some(link) = &link {
            attrs.push((unsafe { NSLinkAttributeName }, link.as_ref()));
        }
        self.text.appendAttributedString(&piece(&run.text, &attrs));
    }

    fn runs(&self, runs: &[Run], size: f64, bold: bool, color: Rgba) {
        for run in runs {
            self.run(run, size, bold, color);
        }
        self.plain("\n", &font(size, bold, false), color);
    }

    fn finish(&self, start: usize, style: &NSMutableParagraphStyle) {
        let range = NSRange::new(start, self.len() - start);
        unsafe {
            self.text.addAttribute_value_range(
                NSParagraphStyleAttributeName,
                style.as_ref(),
                range,
            );
        }
    }

    fn ink(&self) -> Rgba {
        if self.quotes.is_empty() {
            INK.into()
        } else {
            DIM
        }
    }

    fn block(&mut self, block: &Block, next: Option<&Block>) {
        let start = self.len();
        match block {
            Block::Heading {
                level,
                runs,
                anchor,
            } => {
                self.quote(0);
                let level = usize::from((*level).clamp(1, 6));
                let underlined = level <= 2;
                let blocks: Vec<_> = underlined
                    .then(|| line_under(1.0, self.px(6.0), self.px(SPACING)))
                    .into_iter()
                    .collect();
                let style = paragraph(&blocks, if underlined { 0.0 } else { self.px(SPACING) });
                style.setParagraphSpacingBefore(if start == 0 { 0.0 } else { self.px(16.0) });
                self.runs(runs, self.px(HEADINGS[level - 1]), true, INK.into());
                self.finish(start, &style);
                let anchor = NSString::from_str(anchor);
                let range = NSRange::new(start, self.len() - start);
                unsafe {
                    self.text
                        .addAttribute_value_range(anchor_key(), anchor.as_ref(), range);
                }
            }
            Block::Paragraph { runs, quote } => {
                self.quote(*quote);
                let style = paragraph(&self.quotes, self.px(SPACING));
                self.runs(runs, self.px(BODY), false, self.ink());
                self.finish(start, &style);
            }
            Block::Item {
                depth,
                mark,
                runs,
                quote,
            } => {
                self.quote(*quote);
                let more = matches!(next, Some(Block::Item { .. }));
                let style = paragraph(&self.quotes, self.px(if more { 4.0 } else { SPACING }));
                style.setFirstLineHeadIndent(self.px(INDENT) * *depth as f64);
                style.setHeadIndent(self.px(INDENT) * (*depth + 1) as f64);
                style.setTabStops(Some(&NSArray::new()));
                style.setDefaultTabInterval(self.px(INDENT));
                let marker = match mark {
                    Mark::Bullet => "•".to_string(),
                    Mark::Number(n) => format!("{n}."),
                    Mark::Task(false) => "☐".to_string(),
                    Mark::Task(true) => "☑".to_string(),
                };
                self.plain(
                    &format!("{marker}\t"),
                    &font(self.px(BODY), false, false),
                    self.ink(),
                );
                self.runs(runs, self.px(BODY), false, self.ink());
                self.finish(start, &style);
            }
            Block::Code { lang, text, quote } => {
                self.quote(*quote);
                let spans = lang
                    .as_deref()
                    .map(|lang| syntax::highlight_fence(lang, text));
                let fill = NSTextBlock::new();
                fill.setBackgroundColor(Some(&hex(FILL)));
                fill.setWidth_type_forLayer(
                    self.px(10.0),
                    NSTextBlockValueType::AbsoluteValueType,
                    NSTextBlockLayer::Padding,
                );
                edge(
                    &fill,
                    NSTextBlockLayer::Margin,
                    NSRectEdge::MaxY,
                    self.px(SPACING),
                );
                let mut blocks = self.quotes.clone();
                blocks.push(fill);
                let style = paragraph(&blocks, 0.0);
                let newline = mono(self.px(BODY - 1.0), false);
                for (i, line) in text.split('\n').enumerate() {
                    let line_spans = spans.as_ref().and_then(|s| s.get(i));
                    self.text
                        .appendAttributedString(&self.sizes.code(line, line_spans));
                    self.plain("\n", &newline, INK.into());
                }
                self.finish(start, &style);
            }
            Block::Table { header, rows } => {
                self.quote(0);
                self.table(header, rows);
            }
            Block::Rule => {
                self.quote(0);
                let rule = line_under(1.0, 0.0, self.px(SPACING));
                edge(
                    &rule,
                    NSTextBlockLayer::Margin,
                    NSRectEdge::MinY,
                    self.px(6.0),
                );
                let style = paragraph(&[rule], 0.0);
                self.plain("\n", &font(2.0, false, false), INK.into());
                self.finish(start, &style);
            }
            Block::Html(text) => {
                self.quote(0);
                let style = paragraph(&[], self.px(SPACING));
                self.plain(
                    &format!("{text}\n"),
                    &font(self.px(BODY), false, false),
                    INK.into(),
                );
                self.finish(start, &style);
            }
        }
    }

    fn table(&self, header: &[Vec<Run>], rows: &[Vec<Vec<Run>>]) {
        let columns = rows.iter().map(Vec::len).fold(header.len(), usize::max);
        if columns == 0 {
            return;
        }
        let table = NSTextTable::new();
        table.setNumberOfColumns(columns);
        table.setCollapsesBorders(true);
        let all = std::iter::once((header, true)).chain(rows.iter().map(|r| (r.as_slice(), false)));
        for (row, (cells, bold)) in all.enumerate() {
            for column in 0..columns {
                let cell =
                    NSTextTableBlock::initWithTable_startingRow_rowSpan_startingColumn_columnSpan(
                        NSTextTableBlock::alloc(),
                        &table,
                        row as isize,
                        1,
                        column as isize,
                        1,
                    );
                cell.setWidth_type_forLayer(
                    0.5,
                    NSTextBlockValueType::AbsoluteValueType,
                    NSTextBlockLayer::Border,
                );
                cell.setWidth_type_forLayer(
                    self.px(6.0),
                    NSTextBlockValueType::AbsoluteValueType,
                    NSTextBlockLayer::Padding,
                );
                cell.setBorderColor(Some(&hex(RULE)));
                let style = paragraph(&[Retained::into_super(cell)], 0.0);
                let start = self.len();
                self.runs(
                    cells.get(column).map(Vec::as_slice).unwrap_or_default(),
                    self.px(BODY),
                    bold,
                    INK.into(),
                );
                self.finish(start, &style);
            }
        }
        self.plain(
            "\n",
            &font(self.px(SPACING / 2.0), false, false),
            INK.into(),
        );
    }
}
