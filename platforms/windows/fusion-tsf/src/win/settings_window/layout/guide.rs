use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows::core::Result;

use crate::guide::{Group, TRY_LABEL, Token, intro};
use crate::settings::Config;
use crate::settings_form::{Page, Row};

use super::super::paint::{DETAIL_SIZE, Face, Graphics, TEXT_SIZE};
use super::Rect;

const INSET: f32 = 16.0;
const COLUMN_GAP: f32 = 20.0;
const STACK_WIDTH: f32 = 520.0;
const INLINE_GAP: f32 = 4.0;
const LINE_HEIGHT: f32 = 26.0;

#[derive(Debug)]
pub(in super::super) struct GuideText {
    pub bounds: Rect,
    pub layout: IDWriteTextLayout,
}

impl GuideText {
    fn new(graphics: &Graphics, text: &str, width: f32, size: f32, face: Face) -> Result<Self> {
        let (layout, metrics) = graphics.guide_text(text, size, face, width.max(1.0))?;
        Ok(Self {
            bounds: Rect::new(0.0, 0.0, metrics.width.ceil(), metrics.height.ceil()),
            layout,
        })
    }

    fn at(mut self, x: f32, y: f32) -> Self {
        self.bounds.x = x;
        self.bounds.y = y;
        self
    }
}

#[derive(Debug)]
pub(in super::super) struct GuideSpan {
    pub text: GuideText,
    pub keycap: Option<Rect>,
    pub muted: bool,
}

impl GuideSpan {
    fn key(text: GuideText, single_character: bool) -> Self {
        let h = (text.bounds.h + 6.0).max(24.0);
        let w = if single_character {
            h
        } else {
            text.bounds.w + 14.0
        };
        Self {
            text,
            keycap: Some(Rect::new(0.0, 0.0, w, h)),
            muted: false,
        }
    }

    fn plain(text: GuideText, muted: bool) -> Self {
        Self {
            text,
            keycap: None,
            muted,
        }
    }

    fn width(&self) -> f32 {
        self.keycap.unwrap_or(self.text.bounds).w
    }

    fn position(&mut self, x: f32, center_y: f32) {
        let text = &mut self.text.bounds;
        text.x = x + (self.keycap.map_or(text.w, |key| key.w) - text.w) / 2.0;
        text.y = center_y - text.h / 2.0;
        if let Some(key) = &mut self.keycap {
            key.x = x;
            key.y = center_y - key.h / 2.0;
        }
    }
}

#[derive(Debug)]
pub(in super::super) struct GuideRow {
    pub divider_y: Option<f32>,
    pub trigger: Vec<GuideSpan>,
    pub description: GuideText,
    pub note: Option<GuideText>,
}

#[derive(Debug)]
pub(in super::super) struct GuideExamples {
    pub bounds: Rect,
    pub label: GuideText,
    pub spans: Vec<GuideSpan>,
}

#[derive(Debug)]
pub(in super::super) struct GuideCard {
    pub bounds: Rect,
    pub title: GuideText,
    pub rows: Vec<GuideRow>,
    pub footnotes: Vec<GuideText>,
    pub examples: Option<GuideExamples>,
}

pub(super) struct GuideLayout<'a> {
    graphics: &'a Graphics,
    scheme: &'a str,
    inner_width: f32,
    column: Option<f32>,
}

impl<'a> GuideLayout<'a> {
    pub fn new(width: f32, graphics: &'a Graphics, config: &'a Config) -> Result<Self> {
        let scheme = config.scheme();
        let inner_width = (width - 2.0 * INSET).max(1.0);
        let mut guide = Self {
            graphics,
            scheme,
            inner_width,
            column: None,
        };
        if inner_width >= STACK_WIDTH {
            let mut widest: f32 = 0.0;
            for row in Page::Guide.rows() {
                if let Row::Guide(group) = row {
                    for entry in group.entries {
                        let spans = guide.spans(entry.trigger, inner_width)?;
                        widest = widest.max(
                            spans.iter().map(GuideSpan::width).sum::<f32>()
                                + INLINE_GAP * spans.len().saturating_sub(1) as f32,
                        );
                    }
                }
            }
            guide.column = Some(widest.clamp(inner_width * 0.30, inner_width * 0.42));
        }
        Ok(guide)
    }

    pub fn intro(&self, bounds: Rect) -> Result<GuideText> {
        self.text(&intro(self.scheme), bounds.w, DETAIL_SIZE, Face::Body)
            .map(|text| text.at(bounds.x, bounds.bottom() + 2.0))
    }

    pub fn card(&self, group: &Group, mut bounds: Rect) -> Result<GuideCard> {
        let x = bounds.x + INSET;
        let title = self
            .text(group.title, self.inner_width, 16.0, Face::Strong)?
            .at(x, bounds.y + 14.0);
        let mut y = title.bounds.bottom() + 8.0;
        let mut rows = Vec::with_capacity(group.entries.len());
        for entry in group.entries {
            let divider_y = (!rows.is_empty()).then_some(y);
            y += 7.0;
            let trigger_width = self.column.unwrap_or(self.inner_width);
            let (trigger, trigger_bottom) = self.trigger(entry.trigger, x, y, trigger_width)?;
            let (description_x, description_y, description_width) = match self.column {
                Some(column) => (
                    x + column + COLUMN_GAP,
                    y,
                    self.inner_width - column - COLUMN_GAP,
                ),
                None => (x, trigger_bottom + 3.0, self.inner_width),
            };
            let description =
                self.text(entry.description, description_width, TEXT_SIZE, Face::Body)?;
            let top =
                description_y + ((LINE_HEIGHT - description.bounds.h.min(20.0)) / 2.0).floor();
            let description = description.at(description_x, top);
            let note = entry
                .note
                .map(|text| {
                    self.text(text, description_width, DETAIL_SIZE, Face::Body)
                        .map(|text| text.at(description_x, description.bounds.bottom() + 3.0))
                })
                .transpose()?;
            let bottom = note.as_ref().unwrap_or(&description).bounds.bottom();
            y = bottom.max(trigger_bottom) + 7.0;
            rows.push(GuideRow {
                divider_y,
                trigger,
                description,
                note,
            });
        }
        let mut footnotes = Vec::with_capacity(group.footnotes.len());
        for &footnote in group.footnotes {
            let text = self
                .text(footnote, self.inner_width, DETAIL_SIZE, Face::Body)?
                .at(x, y + 4.0);
            y = text.bounds.bottom();
            footnotes.push(text);
        }
        let examples = self.examples(group, x, y + 5.0)?;
        if let Some(block) = &examples {
            y = block.bounds.bottom();
        }
        bounds.h = y - bounds.y + 12.0;
        Ok(GuideCard {
            bounds,
            title,
            rows,
            footnotes,
            examples,
        })
    }

    fn text(&self, text: &str, width: f32, size: f32, face: Face) -> Result<GuideText> {
        GuideText::new(self.graphics, text, width, size, face)
    }

    fn spans(&self, tokens: &[Token], width: f32) -> Result<Vec<GuideSpan>> {
        tokens
            .iter()
            .map(|token| {
                Ok(match *token {
                    Token::Key(key) => {
                        let label = key.label();
                        GuideSpan::key(
                            self.text(label, width, DETAIL_SIZE, Face::Medium)?,
                            label.chars().count() == 1,
                        )
                    }
                    Token::Text(text) => {
                        GuideSpan::plain(self.text(text, width, TEXT_SIZE, Face::Body)?, false)
                    }
                    Token::Join(text) => {
                        GuideSpan::plain(self.text(text, width, DETAIL_SIZE, Face::Body)?, true)
                    }
                })
            })
            .collect()
    }

    fn trigger(
        &self,
        tokens: &[Token],
        x: f32,
        y: f32,
        width: f32,
    ) -> Result<(Vec<GuideSpan>, f32)> {
        let mut spans = self.spans(tokens, width)?;
        let mut left = x;
        let mut top = y;
        let mut height = LINE_HEIGHT;
        let mut offset = 0;
        // Keep ranges, chords and lists of keys together when moving to the next line.
        for chunk in tokens.chunk_by(|a, b| {
            matches!(a, Token::Join(_)) || matches!(b, Token::Join("+" | "/" | "～"))
        }) {
            let runs = &mut spans[offset..offset + chunk.len()];
            let needed = runs.iter().map(GuideSpan::width).sum::<f32>()
                + INLINE_GAP * (runs.len() - 1) as f32;
            if left > x && left + needed > x + width {
                left = x;
                top += height + 4.0;
                height = LINE_HEIGHT;
            }
            for span in runs {
                height = height.max(span.keycap.unwrap_or(span.text.bounds).h);
                span.position(left, top + height / 2.0);
                left += span.width() + INLINE_GAP;
            }
            offset += chunk.len();
        }
        Ok((spans, top + height))
    }

    fn examples(&self, group: &Group, x: f32, y: f32) -> Result<Option<GuideExamples>> {
        let mut examples = group.examples(self.scheme).peekable();
        if examples.peek().is_none() {
            return Ok(None);
        }
        let pad = 10.0;
        let label = self.text(TRY_LABEL, self.inner_width, DETAIL_SIZE, Face::Body)?;
        let label_top = y + pad + (LINE_HEIGHT - label.bounds.h) / 2.0;
        let label = label.at(x + pad, label_top);
        let start = label.bounds.right() + 14.0;
        let right = x + self.inner_width - pad;
        let mut left = start;
        let mut top = y + pad;
        let mut spans = Vec::new();
        for example in examples {
            let mut parts = [
                GuideSpan::key(
                    self.text(example.keys, self.inner_width, DETAIL_SIZE, Face::Mono)?,
                    false,
                ),
                GuideSpan::plain(
                    self.text("→", self.inner_width, DETAIL_SIZE, Face::Body)?,
                    true,
                ),
                GuideSpan::plain(
                    self.text(example.candidate, self.inner_width, TEXT_SIZE, Face::Body)?,
                    false,
                ),
            ];
            let needed = parts.iter().map(GuideSpan::width).sum::<f32>() + 2.0 * INLINE_GAP;
            if left > start && left + needed > right {
                left = start;
                top += LINE_HEIGHT + 6.0;
            }
            for part in &mut parts {
                part.position(left, top + LINE_HEIGHT / 2.0);
                left += part.width() + INLINE_GAP;
            }
            spans.extend(parts);
            left += 16.0;
        }
        let bounds = Rect::new(x, y, self.inner_width, top + LINE_HEIGHT + pad - y);
        Ok(Some(GuideExamples {
            bounds,
            label,
            spans,
        }))
    }
}
