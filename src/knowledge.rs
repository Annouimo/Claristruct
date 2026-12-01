use crate::{
    project::{Config, File},
    python,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Serialize)]
pub struct Range {
    pub path: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Serialize, Clone)]
pub struct Focus {
    pub id: usize,
    pub title: String,
    pub document: Option<String>,
    pub markdown: String,
    pub ranges: Vec<Range>,
    pub changes: Vec<String>,
    pub document_range: Option<[usize; 2]>,
    pub deleted: bool,
    pub mdx_kind: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Definition {
    pub name: String,
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub signature: String,
    pub signature_start: usize,
    pub comment: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct Diagnostic {
    pub level: &'static str,
    pub path: String,
    pub detail: String,
    pub focus: Option<usize>,
}

pub fn warning(level: &'static str, path: &str, detail: impl Into<String>) -> Diagnostic {
    Diagnostic {
        level,
        path: path.into(),
        detail: detail.into(),
        focus: None,
    }
}

pub struct Knowledge {
    pub foci: Vec<Focus>,
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<Definition>>,
    pub labels: BTreeMap<String, Range>,
    pub imports: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

pub fn analyze(files: &BTreeMap<String, File>, config: &Config) -> Knowledge {
    let mut result = Knowledge {
        foci: vec![],
        diagnostics: vec![],
        definitions: BTreeMap::new(),
        labels: BTreeMap::new(),
        imports: BTreeMap::new(),
    };
    let python_files = files
        .values()
        .filter(|file| file.path.ends_with(".py") && file.mode.starts_with("100"))
        .map(|file| file.path.as_str())
        .collect::<Vec<_>>();
    for file in files
        .values()
        .filter(|file| file.path.ends_with(".py") && file.mode.starts_with("100"))
    {
        let Some(source) = &file.text else {
            result.diagnostics.push(warning(
                "unknown",
                &file.path,
                "Python source unavailable. Review the file identity",
            ));
            continue;
        };
        match python::extract(source, |module, name| {
            import_candidate(&python_files, &file.path, module, name)
        }) {
            Ok(index) if !index.partial => {
                let definitions = index
                    .symbols
                    .into_iter()
                    .map(|symbol| Definition {
                        name: symbol.name,
                        path: file.path.clone(),
                        start: symbol.span.line,
                        end: symbol.span.end_line,
                        signature: symbol.signature,
                        signature_start: symbol.signature_start,
                        comment: symbol.docstring,
                    })
                    .collect();
                result.definitions.insert(file.path.clone(), definitions);
                let imports = result.imports.entry(file.path.clone()).or_default();
                for target in index.imports.iter().flat_map(|import| &import.targets) {
                    if let Some(name) = &target.name {
                        let paths = imports.entry(name.clone()).or_default();
                        let path = python_files[target.file].to_owned();
                        if !paths.contains(&path) {
                            paths.push(path);
                        }
                    }
                }
                labels(&file.path, source, &mut result);
            }
            _ => result.diagnostics.push(warning(
                "unknown",
                &file.path,
                "Python parsing is incomplete. Source text remains available",
            )),
        }
    }
    let documents = config.documents.clone().unwrap_or_else(|| {
        files
            .values()
            .filter(|file| markdown_path(&file.path) && file.mode.starts_with("100"))
            .map(|file| file.path.clone())
            .collect()
    });
    let mut used = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for path in documents {
        if !seen.insert(path.clone()) {
            result
                .diagnostics
                .push(warning("error", &path, "Document is listed more than once"));
            continue;
        }
        let Some(text) = files
            .get(&path)
            .filter(|file| file.mode.starts_with("100") && markdown_path(&path))
            .and_then(|file| file.text.as_deref())
        else {
            result.diagnostics.push(warning(
                "error",
                &path,
                "Configured document is not readable Markdown in this snapshot",
            ));
            continue;
        };
        let parser = Parser::new_ext(text, Options::all());
        let mut reference_spans = parser
            .reference_definitions()
            .iter()
            .map(|(_, def)| def.span.clone())
            .collect::<Vec<_>>();
        reference_spans.sort_by_key(|span| span.start);
        let references = reference_spans
            .into_iter()
            .filter_map(|span| text.get(span))
            .collect::<Vec<_>>()
            .join("\n");
        let blocks = if crate::mdx::is_mdx(&path) {
            match mdx_blocks(text, &path) {
                Ok(blocks) => blocks,
                Err(error) => {
                    result.diagnostics.push(warning(
                        "unknown",
                        &path,
                        format!("MDX static parsing failed: {error}"),
                    ));
                    vec![Block {
                        text,
                        title: path.clone(),
                        line: 1,
                        kind: Some("unparsed".into()),
                        links: vec![],
                    }]
                }
            }
        } else {
            markdown_blocks(text, &path)
                .into_iter()
                .map(|(text, title, line)| Block {
                    text,
                    title,
                    line,
                    kind: None,
                    links: vec![],
                })
                .collect()
        };
        for Block {
            text: block,
            mut title,
            line: start,
            kind,
            mut links,
        } in blocks
        {
            let source = if references.is_empty() || kind.is_some() {
                block.to_owned()
            } else {
                format!("{block}\n\n{references}\n")
            };
            if kind.is_none() {
                for event in Parser::new_ext(&source, Options::all()) {
                    if let Event::Start(Tag::Link { dest_url, .. }) = event {
                        links.push(dest_url.into_string());
                    }
                }
            }
            let mut ranges = Vec::new();
            for dest_url in links {
                let Some((raw_path, raw_label)) = dest_url.split_once('#') else {
                    continue;
                };
                if raw_path.is_empty() || raw_path.contains(':') || raw_path.starts_with("//") {
                    continue;
                }
                let target = relative(&path, raw_path);
                let python = target
                    .as_deref()
                    .is_some_and(|target| target.ends_with(".py"))
                    || raw_path.ends_with(".py");
                if !python {
                    continue;
                }
                let label = percent_encoding::percent_decode_str(raw_label).decode_utf8_lossy();
                let key = target.map(|target| format!("{target}#{label}"));
                if let Some((key, range)) = key
                    .as_ref()
                    .and_then(|key| result.labels.get(key).map(|range| (key, range)))
                {
                    if used.insert((result.foci.len(), key.clone())) {
                        ranges.push(range.clone());
                    }
                } else {
                    result.diagnostics.push(warning(
                        "error",
                        &path,
                        format!("Missing or invalid source link {dest_url}"),
                    ));
                }
            }
            if title.is_empty() {
                title = path.rsplit('/').next().unwrap_or(&path).to_owned();
            }
            result.foci.push(Focus {
                id: result.foci.len(),
                title,
                document: Some(path.clone()),
                markdown: source,
                ranges,
                changes: vec![],
                document_range: Some([
                    start,
                    start + block.trim_end_matches('\n').matches('\n').count(),
                ]),
                deleted: false,
                mdx_kind: kind,
            });
        }
    }
    for key in result.labels.keys() {
        if !used.iter().any(|(_, used)| used == key) {
            result.diagnostics.push(warning(
                "warning",
                key,
                "Source label is unused by the configured documents",
            ));
        }
    }
    result
}

fn import_candidate(
    files: &[&str],
    source: &str,
    module: &str,
    name: Option<&str>,
) -> Option<python::Target> {
    let name = name?;
    let normalized = module.trim_start_matches('.');
    let dots = module.len() - normalized.len();
    let relative = normalized.replace('.', "/");
    let parent = source.rsplit_once('/').map_or("", |(parent, _)| parent);
    let prefix = if dots == 0 {
        None
    } else {
        let mut directory = parent;
        for _ in 1..dots {
            directory = directory.rsplit_once('/')?.0;
        }
        Some(directory)
    };
    let candidates = files
        .iter()
        .enumerate()
        .filter(|(_, path)| {
            let module = path
                .strip_suffix("/__init__.py")
                .or_else(|| path.strip_suffix(".py"))
                .unwrap_or(path);
            if let Some(prefix) = prefix {
                let expected = if relative.is_empty() {
                    prefix.to_owned()
                } else if prefix.is_empty() {
                    relative.clone()
                } else {
                    format!("{prefix}/{relative}")
                };
                module == expected
            } else {
                module == relative
                    || module
                        .strip_suffix(&relative)
                        .is_some_and(|prefix| prefix.ends_with('/') && source.starts_with(prefix))
            }
        })
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    if candidates.len() != 1 {
        return None;
    }
    Some(python::Target {
        file: candidates[0],
        name: Some(name.into()),
        evidence: "repository candidate",
    })
}

fn markdown_path(path: &str) -> bool {
    if crate::mdx::is_mdx(path) {
        return true;
    }
    path.rsplit_once('.').is_some_and(|(_, extension)| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
    })
}

struct Block<'a> {
    text: &'a str,
    title: String,
    line: usize,
    kind: Option<String>,
    links: Vec<String>,
}

fn mdx_blocks<'a>(source: &'a str, path: &str) -> Result<Vec<Block<'a>>, String> {
    use markdown::mdast::Node;
    let mut options = markdown::ParseOptions::mdx();
    options.mdx_esm_parse = Some(Box::new(|source| {
        let mut parser = tree_sitter::Parser::new();
        let grammar = tree_sitter_javascript::LANGUAGE.into();
        if parser.set_language(&grammar).is_ok()
            && parser.parse(source, None).is_some_and(|tree| {
                let root = tree.root_node();
                !root.has_error()
                    && root.named_children(&mut root.walk()).all(|node| {
                        matches!(
                            node.kind(),
                            "import_statement" | "export_statement" | "comment"
                        )
                    })
            })
        {
            markdown::MdxSignal::Ok
        } else {
            markdown::MdxSignal::Eof(
                "Unresolved JavaScript module declaration".into(),
                "claristruct".to_owned().into(),
                "mdx-module".to_owned().into(),
            )
        }
    }));
    options.constructs.frontmatter = true;
    options.constructs.gfm_table = true;
    options.constructs.math_flow = true;
    options.constructs.math_text = true;
    let ast = markdown::to_mdast(source, &options).map_err(|error| error.to_string())?;
    let Some(nodes) = ast.children() else {
        return Ok(vec![]);
    };
    let refs = nodes
        .iter()
        .filter_map(|node| match node {
            Node::Definition(reference) => {
                Some((reference.identifier.as_str(), reference.url.as_str()))
            }
            _ => None,
        })
        .collect::<BTreeMap<_, _>>();
    fn collect(node: &Node, refs: &BTreeMap<&str, &str>, result: &mut Vec<String>) {
        match node {
            Node::Link(link) => result.push(link.url.clone()),
            Node::LinkReference(link) => {
                if let Some(url) = refs.get(link.identifier.as_str()) {
                    result.push((*url).into());
                }
            }
            _ => {}
        }
        if let Some(children) = node.children() {
            for child in children {
                collect(child, refs, result);
            }
        }
    }
    let mut title = path.rsplit('/').next().unwrap_or(path).to_owned();
    Ok(nodes
        .iter()
        .filter_map(|node| {
            let pos = node.position()?;
            let kind = match node {
                Node::MdxjsEsm(_) => "module",
                Node::MdxJsxFlowElement(_) => "component",
                Node::MdxFlowExpression(_) => "expression",
                Node::Yaml(_) => "frontmatter",
                _ => "markdown",
            };
            if matches!(node, Node::Heading(_)) {
                title = node.to_string();
            }
            let mut links = vec![];
            collect(node, &refs, &mut links);
            let text = source.get(pos.start.offset..pos.end.offset)?;
            Some(Block {
                text,
                title: title.clone(),
                line: pos.start.line,
                kind: Some(kind.into()),
                links,
            })
        })
        .collect())
}

fn markdown_blocks<'a>(source: &'a str, path: &str) -> Vec<(&'a str, String, usize)> {
    let mut offsets = Vec::new();
    let mut heading = path.rsplit('/').next().unwrap_or(path).to_owned();
    let mut heading_text = String::new();
    let mut depth = 0;
    let mut start = 0;
    let mut heading_open = false;
    for (event, bytes) in Parser::new_ext(source, Options::all()).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    start = bytes.start;
                    heading_open = matches!(tag, Tag::Heading { .. });
                    heading_text.clear();
                }
                depth += 1;
            }
            Event::Text(text) | Event::Code(text) if heading_open => heading_text.push_str(&text),
            Event::End(kind) => {
                depth -= 1;
                if depth == 0 {
                    if matches!(kind, TagEnd::Heading(_)) && !heading_text.is_empty() {
                        heading.clone_from(&heading_text);
                    }
                    if let Some(block) = source.get(start..bytes.end) {
                        offsets.push((block, heading.clone(), start));
                    }
                    heading_open = false;
                }
            }
            Event::Rule if depth == 0 => {
                offsets.push((&source[bytes.clone()], heading.clone(), bytes.start))
            }
            _ => {}
        }
    }
    if offsets.is_empty() && !source.trim().is_empty() {
        offsets.push((source, heading, 0));
    }
    let mut cursor = 0;
    let mut line = 1;
    offsets
        .into_iter()
        .map(|(block, title, offset)| {
            line += source[cursor..offset].matches('\n').count();
            cursor = offset;
            (block, title, line)
        })
        .collect()
}

fn relative(document: &str, raw_path: &str) -> Option<String> {
    let path = percent_encoding::percent_decode_str(raw_path)
        .decode_utf8()
        .ok()?;
    if path.starts_with('/') || path.contains(['\\', '\0']) || path.contains(':') {
        return None;
    }
    let mut parts = Path::new(document)
        .parent()?
        .to_str()?
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    for part in path.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            entry => parts.push(entry),
        }
    }
    Some(parts.join("/"))
}

fn labels(path: &str, source: &str, knowledge: &mut Knowledge) {
    let language = tree_sitter_python::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return;
    }
    let Some(tree) = parser.parse(source, None) else {
        return;
    };
    let mut stack = vec![tree.root_node()];
    let mut comments = Vec::new();
    while let Some(node) = stack.pop() {
        if node.kind() == "comment" {
            comments.push(node);
        } else {
            stack.extend(node.named_children(&mut node.walk()));
        }
    }
    comments.sort_by_key(|node| node.start_byte());
    let mut seen = BTreeSet::new();
    let mut open = None;
    for node in comments {
        let line = node.start_position().row + 1;
        let comment = &source[node.byte_range()];
        let marker = comment.trim_start_matches('#').trim();
        let mut parts = marker.split_whitespace();
        let Some(kind) = parts
            .next()
            .filter(|kind| matches!(*kind, "@label" | "@begin" | "@end"))
        else {
            continue;
        };
        let name = parts.next().unwrap_or_default();
        let line_start = node.start_byte() - node.start_position().column;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
            || parts.next().is_some()
            || !source[line_start..node.start_byte()].trim().is_empty()
        {
            knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Invalid standalone label marker at line {line}"),
            ));
            continue;
        }
        let key = format!("{path}#{name}");
        if kind != "@end" && !seen.insert(key.clone()) {
            knowledge.labels.remove(&key);
            knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Duplicate label {name} at line {line}"),
            ));
            continue;
        }
        match kind {
            "@begin" if open.is_none() => {
                open = Some((key, name, line, node.start_position().column))
            }
            "@end"
                if open.as_ref().is_some_and(|(_, start, first, indent)| {
                    *start == name && line > *first + 1 && *indent == node.start_position().column
                }) =>
            {
                let (key, _, first, _) = open.take().unwrap();
                knowledge.labels.insert(
                    key,
                    Range {
                        path: path.into(),
                        start: first + 1,
                        end: line - 1,
                    },
                );
            }
            "@label" => {
                let mut sibling = node.next_named_sibling();
                while sibling.is_some_and(|next| next.kind() == "comment") {
                    sibling = sibling.unwrap().next_named_sibling();
                }
                if let Some(next) = sibling
                    .filter(|next| next.start_position().column == node.start_position().column)
                {
                    let span = python::Span::from(next);
                    knowledge.labels.insert(
                        key,
                        Range {
                            path: path.into(),
                            start: span.line,
                            end: span.end_line,
                        },
                    );
                } else {
                    knowledge.diagnostics.push(warning(
                        "error",
                        path,
                        format!("No complete next syntax node for {name} at line {line}"),
                    ));
                }
            }
            _ => knowledge.diagnostics.push(warning(
                "error",
                path,
                format!("Unmatched or nested range marker {name} at line {line}"),
            )),
        }
    }
    if let Some((_, name, line, _)) = open {
        knowledge.diagnostics.push(warning(
            "error",
            path,
            format!("Unclosed range {name} at line {line}"),
        ));
    }
}

#[cfg(test)]
mod mdx_tests {
    use super::*;

    #[test]
    fn parses_mdx_positions_and_links_without_evaluating_expressions() {
        let source = "---\ntitle: Café\n---\n\nimport Widget from './Widget.astro'\n\nexport const value = (() => { throw Error('never executes') })()\n\n# 工程\n\n[标签](model.py#point)\n\n<Widget value={value} />\n";
        let blocks = mdx_blocks(source, "reading.mdx").unwrap();
        assert_eq!(blocks[0].kind.as_deref(), Some("frontmatter"));
        assert_eq!(blocks[1].kind.as_deref(), Some("module"));
        assert_eq!(blocks[1].line, 5);
        assert_eq!(blocks[2].kind.as_deref(), Some("module"));
        assert_eq!(blocks[4].links, ["model.py#point"]);
        assert_eq!(blocks[4].line, 11);
        assert_eq!(blocks[5].kind.as_deref(), Some("component"));
    }
}
