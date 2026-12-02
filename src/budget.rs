use crate::{
    knowledge::{Diagnostic, warning},
    project::Version,
    workspace::{Item, Kind, Object, Value},
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Conservative layout contract, in CSS px. Calibrate using reader viewport
/// tests, not the window size of the CLI process.
pub const BUDGET: usize = 690;
const WIDTH: usize = 94;
const LINE: usize = 24;
const CODE_LINE: usize = 20;

fn wrapped(text: &str, width: usize) -> usize {
    text.lines()
        .map(|line| {
            let cells = line
                .chars()
                .map(|c| if c.is_ascii() { 1 } else { 2 })
                .sum::<usize>();
            cells.max(1).div_ceil(width)
        })
        .sum::<usize>()
        .max(1)
}

fn markdown(text: &str) -> usize {
    let mut height = 0;
    let mut line = String::new();
    let mut scale = LINE;
    let mut flush = |line: &mut String, scale| {
        if !line.is_empty() {
            height += wrapped(line, WIDTH) * scale;
            line.clear();
        }
    };
    for event in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_MATH) {
        match event {
            Event::Start(Tag::Heading { .. }) => scale = 36,
            Event::Start(Tag::CodeBlock(_)) => scale = CODE_LINE,
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::TableRow,
            ) => {
                line.push('\n');
                flush(&mut line, scale + 8);
                scale = LINE;
            }
            Event::End(TagEnd::TableCell) => line.push(' '),
            Event::Text(text) | Event::Code(text) | Event::InlineMath(text) => line.push_str(&text),
            Event::SoftBreak => {
                if scale == CODE_LINE {
                    line.push('\n')
                } else {
                    line.push(' ')
                }
            }
            Event::HardBreak => line.push('\n'),
            Event::DisplayMath(_) => {
                flush(&mut line, scale);
                line.push_str("\n\n\n");
                flush(&mut line, LINE);
            }
            Event::Start(Tag::Image { .. }) => {
                flush(&mut line, scale);
                line.push_str(&"\n".repeat(13));
                flush(&mut line, LINE);
            }
            Event::Rule => {
                flush(&mut line, scale);
                line.push('\n');
                flush(&mut line, LINE);
            }
            _ => {}
        }
    }
    flush(&mut line, scale);
    height
}

fn fields(values: &[Value], version: &Version) -> Vec<(String, usize)> {
    values
        .iter()
        .filter(|field| field.display && !matches!(field.kind, Kind::Title | Kind::Next))
        .map(|field| {
            let heading = if field.label != field.name && !field.items.is_empty() {
                32
            } else {
                0
            };
            let height = field
                .items
                .iter()
                .map(|item| match item {
                    Item::Text { text } => markdown(text),
                    Item::Object { .. } | Item::External { .. } => 30,
                    Item::Record { fields: values } => {
                        10 + fields(values, version)
                            .iter()
                            .map(|(_, value)| value)
                            .sum::<usize>()
                    }
                    Item::File { path, range, .. } => {
                        let file = version.files.get(path);
                        if field.kind == Kind::Code {
                            30 + CODE_LINE
                                * range.as_ref().map_or_else(
                                    || {
                                        file.and_then(|file| file.text.as_ref())
                                            .map_or(35, |text| text.lines().count())
                                    },
                                    |value| value.end - value.start + 1,
                                )
                        } else if field.kind == Kind::Document && !crate::mdx::is_mdx(path) {
                            file.and_then(|file| file.text.as_ref())
                                .map_or(BUDGET + 1, |text| markdown(text) + 28)
                        } else if path.rsplit_once('.').is_some_and(|(_, ext)| {
                            matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg")
                        }) {
                            320
                        } else {
                            32
                        }
                    }
                })
                .sum::<usize>();
            (field.name.clone(), height + heading)
        })
        .collect()
}

#[derive(serde::Serialize)]
pub struct ReadingHeight {
    pub estimate: usize,
    pub budget: usize,
    pub over: usize,
    pub blocks: Vec<(String, usize)>,
    pub exception: Option<String>,
}

pub fn inspect(
    object: &Object,
    version: &Version,
    exception: Option<&str>,
) -> (ReadingHeight, Option<Diagnostic>) {
    let breakdown = fields(&object.fields, version);
    let estimate = 52
        + wrapped(&object.title, 46) * 26
        + breakdown.iter().map(|(_, height)| height).sum::<usize>();
    // 94ch is the reader's desktop prose measure. Keep a fixed padding
    // allowance and a residual allowance for fonts, wrapping and block gaps.
    let estimate = estimate * 110 / 100 + 36;
    let over = estimate.saturating_sub(BUDGET);
    let detail = ReadingHeight {
        estimate,
        budget: BUDGET,
        over,
        blocks: breakdown,
        exception: exception.map(str::to_owned),
    };
    if over == 0 && exception.is_none() {
        return (detail, None);
    }
    let blocks = detail
        .blocks
        .iter()
        .filter(|(_, height)| *height > 0)
        .map(|(name, height)| format!("{name} {height}px"))
        .collect::<Vec<_>>()
        .join(", ");
    let path = crate::workspace::joined(&object.path, crate::workspace::OBJECT);
    let mut result = warning(
        if exception.is_some() {
            "warning"
        } else {
            "error"
        },
        &path,
        format!(
            "Reading height {estimate}px / {BUDGET}px ({over}px over). {blocks}{}",
            exception.map_or_else(String::new, |reason| format!(
                "; recorded exception: {reason}"
            )),
        ),
    )
    .at("reading_height", None);
    result.object = Some(object.path.clone());
    (detail, Some(result))
}
