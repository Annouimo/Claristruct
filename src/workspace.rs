use crate::{
    knowledge::{Diagnostic, Range, warning},
    project::{self, File, Version},
    python,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const OBJECT: &str = "knowledge.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Title,
    Text,
    Interface,
    Document,
    Interactive,
    Code,
    Resource,
    Reference,
    Import,
    Next,
    Record,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    #[serde(default)]
    #[serde(rename = "required", skip_serializing)]
    _required: bool,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default = "visible")]
    pub display: bool,
    pub label: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub fields: Vec<Field>,
}

fn visible() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct External {
    pub title: String,
    pub scope: String,
    pub source: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub title: String,
    pub path: String,
    #[serde(default)]
    pub resources: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub title: Option<String>,
    pub fields: Vec<Field>,
    #[serde(default)]
    pub external: BTreeMap<String, External>,
    #[serde(default)]
    pub documents: Vec<Document>,
}

#[derive(Serialize)]
pub struct Value {
    pub name: String,
    pub label: String,
    pub kind: Kind,
    pub display: bool,
    pub items: Vec<Item>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    Text {
        text: String,
    },
    Object {
        path: String,
    },
    External {
        id: String,
    },
    File {
        path: String,
        range: Option<Range>,
        selector: Option<String>,
    },
    Record {
        fields: Vec<Value>,
    },
}

#[derive(Serialize)]
pub struct Object {
    pub path: String,
    pub parent: Option<String>,
    pub title: String,
    pub interface: Option<String>,
    pub fields: Vec<Value>,
}

#[derive(Serialize)]
pub struct Dependency {
    pub source: String,
    pub line: usize,
    pub import: String,
    pub target: Option<String>,
    pub owner: Option<String>,
    pub status: &'static str,
}

#[derive(Default, Serialize)]
pub struct Workspace {
    pub schema: Option<Schema>,
    pub objects: BTreeMap<String, Object>,
    pub order: Vec<String>,
    pub references: BTreeMap<String, Vec<Use>>,
    pub dependencies: Vec<Dependency>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize)]
pub struct Use {
    pub object: String,
    pub field: String,
    pub range: Option<Range>,
}

pub fn relative(path: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        Some(path.into())
    } else {
        path.strip_prefix(prefix)?
            .strip_prefix('/')
            .map(str::to_owned)
    }
}

pub fn location(root: &Path, input: &Path, contains: impl Fn(&str) -> bool) -> Result<String> {
    let (_, directory) = crate::git::project_location(input)?;
    let relative = directory
        .strip_prefix(root.canonicalize()?)
        .context("Workspace is outside the Git root")?;
    let mut candidates = relative.ancestors().map(|path| {
        path.to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
    });
    let requested = candidates.next().unwrap_or_default();
    for prefix in std::iter::once(requested.clone()).chain(candidates) {
        let path = joined(&prefix, project::CONFIG);
        if contains(&path) {
            return Ok(prefix);
        }
    }
    Ok(requested)
}

pub fn joined(directory: &str, path: &str) -> String {
    if directory.is_empty() || directory == "." {
        path.into()
    } else {
        format!("{directory}/{path}")
    }
}

pub fn restricted(version: Version, prefix: &str) -> Version {
    Version {
        commit: version.commit,
        files: version
            .files
            .into_iter()
            .filter_map(|(path, mut file)| {
                let path = relative(&path, prefix)?;
                file.path = path.clone();
                Some((path, file))
            })
            .collect(),
    }
}

fn declared_path(path: &str) -> bool {
    !path.contains(['\\', ':', '\0', '#', '?'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

pub fn document_path(path: &str) -> Result<&str> {
    let path = path.strip_prefix("repo:/").unwrap_or(path);
    ensure!(
        declared_path(path) && markdown_path(path) && !crate::mdx::is_mdx(path),
        "Expected an explicit Markdown file path"
    );
    Ok(path)
}

fn resource_path(path: &str) -> Option<&str> {
    let path = path.strip_prefix("repo:/")?;
    let (_, extension) = path.rsplit_once('.')?;
    (declared_path(path) && matches!(extension, "png" | "jpg" | "jpeg" | "gif" | "webp"))
        .then_some(path)
}

/// Read only explicitly declared repository documents. The workspace resolver
/// never interprets this namespace as a regular resource path.
pub fn committed(snapshot: crate::git::Snapshot, prefix: &str) -> Result<Version> {
    let mut version = Version::committed_in(&snapshot, prefix)?;
    let schema = version
        .files
        .get(project::CONFIG)
        .and_then(|file| table(file).ok())
        .and_then(|table| table.try_into::<Schema>().ok());
    let Some(schema) = schema else {
        return Ok(version);
    };
    if validate_schema(&schema.fields, false).is_err() {
        return Ok(version);
    }
    let repo_documents = schema
        .documents
        .iter()
        .filter(|doc| !doc.title.trim().is_empty())
        .filter_map(|doc| {
            let path = doc.path.strip_prefix("repo:/")?;
            (document_path(path).is_ok() && relative(path, prefix).is_none())
                .then_some((path, &doc.resources))
        })
        .collect::<BTreeMap<_, _>>();
    if repo_documents.is_empty() {
        return Ok(version);
    }
    let mut policy = Version {
        commit: None,
        files: BTreeMap::new(),
    };
    if let Some(entry) = snapshot
        .entries
        .iter()
        .find(|entry| entry.path == project::IGNORE)
    {
        if let Some(file) = Version::read_file(&snapshot, entry)? {
            policy.files.insert(project::IGNORE.into(), file);
        } else {
            return Ok(version);
        }
    }
    let Ok(allowed) = project::scope(&policy) else {
        return Ok(version);
    };
    let configurations = snapshot
        .entries
        .iter()
        .filter_map(|entry| entry.path.strip_suffix("/claristruct.toml"))
        .collect::<BTreeSet<_>>();
    let allowed_entry = |path: &str| {
        snapshot
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .filter(|entry| {
                entry.mode.starts_with("100")
                    && allowed(&entry.path)
                    && relative(path, prefix).is_none()
                    && !ancestors(directory(path)).any(|parent| configurations.contains(parent))
            })
    };
    for (path, resources) in repo_documents {
        let Some(entry) = allowed_entry(path) else {
            continue;
        };
        let Some(mut file) =
            Version::read_file(&snapshot, entry)?.filter(|file| file.text.is_some())
        else {
            continue;
        };
        file.path = format!("repo:/{path}");
        version.files.insert(file.path.clone(), file);
        for resource in resources {
            let Some(entry) = resource_path(resource).and_then(allowed_entry) else {
                continue;
            };
            if let Some(mut file) =
                Version::read_file(&snapshot, entry)?.filter(|file| file.binary.is_some())
            {
                file.path = resource.clone();
                version.files.insert(file.path.clone(), file);
            }
        }
    }
    Ok(version)
}

fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(parent, _)| parent)
}

fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |path| (*path != ".").then(|| directory(path)))
}

fn normalize(base: &str, value: &str) -> Result<String> {
    ensure!(
        !value.contains(['\\', ':', '\0']) && !value.starts_with("//"),
        "Invalid workspace path"
    );
    let mut parts: Vec<_> = if value.starts_with('/') || base == "." {
        vec![]
    } else {
        base.split('/').collect()
    };
    for segment in value.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                ensure!(parts.pop().is_some(), "Reference leaves workspace");
            }
            _ => parts.push(segment),
        }
    }
    Ok(if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    })
}

fn owner<'a>(objects: &'a BTreeSet<String>, directory: &str) -> Option<&'a String> {
    ancestors(directory).find_map(|path| objects.get(path))
}

fn regular(file: Option<&File>) -> Option<&File> {
    file.filter(|f| f.mode.starts_with("100"))
}

fn table(file: &File) -> Result<toml::Table> {
    ensure!(
        file.mode.starts_with("100"),
        "Protocol files must be regular files"
    );
    Ok(toml::from_str(
        file.text
            .as_deref()
            .context("Protocol file must be readable UTF-8")?,
    )?)
}

fn validate_schema(fields: &[Field], nested: bool) -> Result<()> {
    let mut seen = BTreeSet::new();
    for field in fields {
        ensure!(
            !field.name.trim().is_empty() && seen.insert(&field.name),
            "Blank or duplicate field name: {}",
            field.name
        );
        ensure!(
            field
                .label
                .as_ref()
                .is_none_or(|label| !label.trim().is_empty()),
            "Blank label: {}",
            field.name
        );
        if matches!(field.kind, Kind::Title | Kind::Interface | Kind::Next) {
            ensure!(
                !nested && !field.multiple,
                "{} must be top-level and single-valued",
                field.name
            );
        }
        if field.kind == Kind::Record {
            ensure!(
                !nested && !field.fields.is_empty(),
                "Records must contain fields and cannot nest"
            );
            validate_schema(&field.fields, true)?;
        } else {
            ensure!(
                field.fields.is_empty(),
                "Only record may declare internal fields: {}",
                field.name
            );
        }
    }
    if !nested {
        for kind in [Kind::Title, Kind::Interface] {
            ensure!(
                fields.iter().filter(|f| f.kind == kind).count() <= 1,
                "Schema allows at most one {kind:?} field"
            );
        }
    }
    Ok(())
}

struct Resolver<'a> {
    schema: &'a Schema,
    version: &'a Version,
    objects: &'a BTreeSet<String>,
    ignored: &'a dyn Fn(&str) -> bool,
    labels: &'a BTreeMap<String, Range>,
    symbols: &'a BTreeMap<String, Vec<(String, Range)>>,
}

impl Resolver<'_> {
    fn fields(
        &self,
        path: &str,
        table: &toml::Table,
        fields: &[Field],
        prefix: &str,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Vec<Value> {
        let report = |detail| warning("error", &joined(path, OBJECT), detail);
        for name in table
            .keys()
            .filter(|name| !fields.iter().any(|f| &f.name == *name))
        {
            diagnostics.push(report(format!("Unknown field {prefix}{name}")).field(name));
        }
        fields
            .iter()
            .filter_map(|field| {
                let name = format!("{prefix}{}", field.name);
                let value = table.get(&field.name)?;
                if field.kind == Kind::Next {
                    return None;
                }
                let values = if field.multiple {
                    let Some(array) = value.as_array() else {
                        diagnostics.push(report(format!("{name} requires an array")).field(&name));
                        return None;
                    };
                    array.as_slice()
                } else {
                    std::slice::from_ref(value)
                };
                let items: Vec<_> = values
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| {
                        let result = if field.kind == Kind::Record {
                            value.as_table().context("Expected a record").map(|table| {
                                Item::Record {
                                    fields: self.fields(
                                        path,
                                        table,
                                        &field.fields,
                                        &format!("{name}[{index}]."),
                                        diagnostics,
                                    ),
                                }
                            })
                        } else {
                            self.value(path, field.kind, value)
                        };
                        match result {
                            Ok(value) => Some(value),
                            Err(error) => {
                                diagnostics.push(
                                    report(format!("{name}[{index}]: {error:#}")).field(&name),
                                );
                                None
                            }
                        }
                    })
                    .collect();
                Some(Value {
                    name: field.name.clone(),
                    label: field.label.clone().unwrap_or_else(|| field.name.clone()),
                    kind: field.kind,
                    display: field.display,
                    items,
                })
            })
            .collect()
    }

    fn value(&self, base: &str, kind: Kind, value: &toml::Value) -> Result<Item> {
        let value = value.as_str().context("Expected a string")?;
        ensure!(!value.trim().is_empty(), "Blank value");
        if matches!(kind, Kind::Text | Kind::Interface)
            && let Some(raw) = value.strip_prefix("file:")
        {
            let path = normalize(base, raw)?;
            ensure!(
                markdown_path(&path)
                    && !crate::mdx::is_mdx(&path)
                    && !(self.ignored)(&path)
                    && regular(self.version.files.get(&path))
                        .and_then(|file| file.text.as_ref())
                        .is_some(),
                "Unavailable Markdown source: {path}"
            );
            return Ok(Item::File {
                path,
                range: None,
                selector: None,
            });
        }
        if matches!(kind, Kind::Title | Kind::Text | Kind::Interface) {
            return Ok(Item::Text { text: value.into() });
        }
        if let Some(id) = value.strip_prefix("external:") {
            ensure!(
                kind == Kind::Import && self.schema.external.contains_key(id),
                "External import is undeclared or not allowed: {id}"
            );
            return Ok(Item::External { id: id.into() });
        }
        if kind == Kind::Document && (value.contains('\n') || !markdown_path(value)) {
            return Ok(Item::Text { text: value.into() });
        }
        let (raw, fragment) = value
            .split_once('#')
            .map_or((value, None), |(path, hash)| (path, Some(hash)));
        ensure!(
            !raw.is_empty() && (fragment.is_none() || kind == Kind::Code),
            "Only code file references accept a fragment"
        );
        let path = normalize(base, raw)?;
        if matches!(kind, Kind::Reference | Kind::Import | Kind::Next) {
            ensure!(
                self.objects.contains(&path),
                "Unknown knowledge object: {path}"
            );
            ensure!(
                !(self.ignored)(&joined(&path, OBJECT)),
                "Reference conflicts with ignore: {path}"
            );
            return Ok(Item::Object { path });
        }
        ensure!(
            path != project::RECORD,
            "Private tool records cannot be knowledge resources"
        );
        ensure!(
            regular(self.version.files.get(&path)).is_some(),
            "Unknown or non-regular workspace file: {path}"
        );
        ensure!(
            !(self.ignored)(&path),
            "Reference conflicts with ignore: {path}"
        );
        if matches!(kind, Kind::Document | Kind::Interactive) {
            ensure!(
                self.version.files[&path].text.is_some(),
                "Document requires readable UTF-8: {path}"
            );
        }
        if kind == Kind::Document {
            ensure!(
                markdown_path(&path),
                "Document requires Markdown or MDX: {path}"
            );
        }
        if kind == Kind::Interactive {
            ensure!(
                crate::mdx::is_mdx(&path),
                "Interactive entry requires MDX: {path}"
            );
        }
        if kind == Kind::Code {
            ensure!(
                self.version.files[&path].text.is_some(),
                "Code must be readable UTF-8: {path}"
            );
        }
        let range = match fragment {
            None => None,
            Some(fragment) => {
                let resolved = if let Some(label) = fragment.strip_prefix("label:") {
                    self.labels.get(&format!("{path}#{label}")).cloned()
                } else if let Some(name) = fragment.strip_prefix("symbol:") {
                    let mut matches = self
                        .symbols
                        .get(&path)
                        .into_iter()
                        .flatten()
                        .filter(|(symbol, _)| symbol == name);
                    let result = matches.next();
                    ensure!(matches.next().is_none(), "Ambiguous symbol: {name}");
                    result.map(|(_, range)| range.clone())
                } else {
                    anyhow::bail!("Use #symbol: or #label: in code references");
                };
                Some(resolved.with_context(|| format!("Unknown code range {path}#{fragment}"))?)
            }
        };
        Ok(Item::File {
            path,
            range,
            selector: fragment.map(str::to_owned),
        })
    }
}

fn markdown_path(path: &str) -> bool {
    matches!(
        path.rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .as_deref(),
        Some("md" | "markdown" | "mdx")
    )
}

pub fn values(fields: &[Value]) -> impl Iterator<Item = (&Value, &Item)> {
    fields.iter().flat_map(|field| {
        field.items.iter().flat_map(move |item| {
            let inner = match item {
                Item::Record { fields } => Some(fields.as_slice()),
                _ => None,
            };
            std::iter::once((field, item)).chain(
                inner
                    .into_iter()
                    .flatten()
                    .flat_map(|field| field.items.iter().map(move |item| (field, item))),
            )
        })
    })
}

fn field_text(fields: &[Value], kind: Kind) -> Option<String> {
    values(fields).find_map(|(field, item)| match item {
        Item::Text { text } if field.kind == kind => Some(text.clone()),
        _ => None,
    })
}

pub fn inspect(
    version: &Version,
    labels: &BTreeMap<String, Range>,
    ignored: &impl Fn(&str) -> bool,
) -> Workspace {
    let mut workspace = Workspace::default();
    if !version.files.contains_key(project::CONFIG) {
        return workspace;
    }
    let schema = version
        .files
        .get(project::CONFIG)
        .context("Workspace Schema is unavailable")
        .and_then(|file| {
            let schema: Schema = table(file)?.try_into()?;
            validate_schema(&schema.fields, false)?;
            for (id, value) in &schema.external {
                ensure!(
                    !id.trim().is_empty()
                        && !id.contains([':', '/', '#'])
                        && !value.title.trim().is_empty()
                        && !value.scope.trim().is_empty(),
                    "Invalid external declaration {id}"
                );
                ensure!(
                        value.source.as_ref().is_none_or(
                            |url| url.starts_with("https://") || url.starts_with("http://")
                        ),
                        "External source must be HTTP(S): {id}"
                    );
            }
            Ok(schema)
        });
    let schema = match schema {
        Ok(schema) => schema,
        Err(error) => {
            workspace
                .diagnostics
                .push(warning("error", project::CONFIG, format!("{error:#}")));
            return workspace;
        }
    };
    let nested = version
        .files
        .keys()
        .filter(|path| path.ends_with("/claristruct.toml"))
        .map(|path| directory(path).to_owned())
        .collect::<Vec<_>>();
    for path in &nested {
        workspace.diagnostics.push(warning(
            "error",
            &joined(path, project::CONFIG),
            "Nested workspace is not supported; its objects are not imported",
        ));
    }
    let in_nested = |path: &str| nested.iter().any(|prefix| relative(path, prefix).is_some());
    let objects = version
        .files
        .keys()
        .filter(|path| path.rsplit('/').next() == Some(OBJECT) && !in_nested(path))
        .map(|path| directory(path).to_owned())
        .collect::<BTreeSet<_>>();
    let python_paths = version
        .files
        .values()
        .filter(|file| {
            file.path.ends_with(".py")
                && file.mode.starts_with("100")
                && !ignored(&file.path)
                && !in_nested(&file.path)
        })
        .map(|file| file.path.as_str())
        .collect::<Vec<_>>();
    let mut symbols = BTreeMap::new();
    let mut declared_records = Vec::new();
    for path in &python_paths {
        let file = &version.files[*path];
        let source = file.text.as_deref();
        let structure = source.and_then(|source| python::extract(source, |_, _| None).ok());
        let Some(structure) = structure.filter(|index| !index.partial) else {
            workspace.diagnostics.push(warning(
                "unknown",
                path,
                "Python syntax is unavailable or incomplete; symbol ranges are unavailable",
            ));
            continue;
        };
        let mut names: Vec<String> = Vec::new();
        let ranges = structure
            .symbols
            .iter()
            .map(|symbol| {
                let name = symbol.parent.map_or_else(
                    || symbol.name.clone(),
                    |parent| format!("{}.{}", names[parent], symbol.name),
                );
                names.push(name.clone());
                (
                    name,
                    Range {
                        path: (*path).into(),
                        start: symbol.span.line,
                        end: symbol.span.end_line,
                    },
                )
            })
            .collect::<Vec<_>>();
        symbols.insert((*path).to_owned(), ranges);
        // The parser records import references in source order and supplies their statement spans.
        for import in &structure.imports {
            for (module, name) in &import.requests {
                let (status, target) = python_module(
                    path,
                    module,
                    name.as_deref(),
                    &python_paths,
                    &schema.external,
                );
                let target = target.map(|index| python_paths[index].to_owned());
                declared_records.push((
                    path.to_string(),
                    import.span.line,
                    import.statement.clone(),
                    status,
                    target,
                ));
            }
        }
    }
    let resolver = Resolver {
        schema: &schema,
        version,
        objects: &objects,
        ignored,
        labels,
        symbols: &symbols,
    };
    for path in &objects {
        let descriptor = joined(path, OBJECT);
        let fields = match table(&version.files[&descriptor]) {
            Ok(table) => {
                resolver.fields(path, &table, &schema.fields, "", &mut workspace.diagnostics)
            }
            Err(error) => {
                workspace
                    .diagnostics
                    .push(warning("error", &descriptor, format!("{error:#}")));
                vec![]
            }
        };
        let parent = (path != ".")
            .then(|| owner(&objects, directory(path)))
            .flatten()
            .cloned();
        workspace.objects.insert(
            path.clone(),
            Object {
                path: path.clone(),
                parent,
                title: field_text(&fields, Kind::Title).unwrap_or_else(|| path.clone()),
                interface: field_text(&fields, Kind::Interface),
                fields,
            },
        );
    }
    workspace.order = objects.iter().cloned().collect();
    for object in workspace.objects.values() {
        for (field, item) in values(&object.fields) {
            if let Item::File { path, range, .. } = item {
                workspace
                    .references
                    .entry(path.clone())
                    .or_default()
                    .push(Use {
                        object: object.path.clone(),
                        field: field.name.clone(),
                        range: range.clone(),
                    });
            }
        }
    }
    let mut documents = BTreeSet::new();
    for document in &schema.documents {
        let path = &document.path;
        let unique = documents.insert(path);
        if document.title.trim().is_empty()
            || document_path(path).is_err()
            || !unique
            || in_nested(path)
            || ignored(path)
            || regular(version.files.get(path))
                .and_then(|file| file.text.as_ref())
                .is_none()
        {
            workspace.diagnostics.push(warning("error", project::CONFIG, format!(
                "Auxiliary document must be unique, regular Markdown, available and allowed: {path}"
            )));
            continue;
        }
        for resource in &document.resources {
            if !path.starts_with("repo:/")
                || resource_path(resource).is_none()
                || ignored(resource)
                || regular(version.files.get(resource)).is_none()
            {
                workspace.diagnostics.push(warning(
                    "error",
                    project::CONFIG,
                    format!(
                        "Invalid or unavailable explicit repository resource {resource} for {path}"
                    ),
                ));
            }
        }
    }
    for (source, line, import, status, target) in declared_records {
        let Some(target) = target else { continue };
        let owning = owner(&objects, directory(&target)).cloned();
        workspace.dependencies.push(Dependency {
            source,
            line,
            import,
            target: Some(target),
            owner: owning,
            status,
        });
    }
    workspace.schema = Some(schema);
    workspace
}

fn python_module(
    source: &str,
    module: &str,
    name: Option<&str>,
    files: &[&str],
    external: &BTreeMap<String, External>,
) -> (&'static str, Option<usize>) {
    let spelling = module.trim_start_matches('.');
    let dots = module.len() - spelling.len();
    let stem = spelling.replace('.', "/");
    let requested = if dots > 0 {
        let Some(parent) = ancestors(directory(source)).nth(dots - 1) else {
            return ("unknown", None);
        };
        if stem.is_empty() {
            parent.to_owned()
        } else {
            joined(parent, &stem)
        }
    } else {
        stem.clone()
    };
    let find = |stem: &str| {
        files
            .iter()
            .enumerate()
            .filter(|(_, path)| {
                let path = path
                    .strip_suffix("/__init__.py")
                    .or_else(|| path.strip_suffix(".py"))
                    .unwrap_or(path);
                path == stem
                    || (dots == 0
                        && ["src/", "lib/"]
                            .iter()
                            .any(|prefix| path.strip_prefix(prefix) == Some(stem)))
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    if let Some(name) = name {
        let with_child = find(&joined(&requested, &name.replace('.', "/")));
        match with_child.as_slice() {
            [index] => return ("internal", Some(*index)),
            [] => {}
            _ => return ("unknown", None),
        }
    }
    match find(&requested).as_slice() {
        [index] => {
            let reexport = name.is_some() && files[*index].ends_with("/__init__.py");
            (if reexport { "reexport" } else { "internal" }, Some(*index))
        }
        [] if dots == 0 => {
            let top = spelling.split('.').next().unwrap_or_default();
            let stdlib = [
                "abc",
                "argparse",
                "asyncio",
                "collections",
                "contextlib",
                "dataclasses",
                "enum",
                "functools",
                "importlib",
                "itertools",
                "json",
                "math",
                "os",
                "pathlib",
                "random",
                "re",
                "sys",
                "time",
                "typing",
                "unittest",
            ];
            if stdlib.contains(&top) {
                ("stdlib", None)
            } else if external.contains_key(top) {
                ("external", None)
            } else {
                ("unknown", None)
            }
        }
        _ => ("unknown", None),
    }
}
