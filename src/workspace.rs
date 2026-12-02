use crate::{
    analysis,
    knowledge::{Diagnostic, Range, warning},
    project::{self, File, Version},
    python,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::Path,
};

pub const OBJECT: &str = "knowledge.toml";
pub const DEFER: &str = ".claristructdefer";
const HEIGHT: &str = ".claristructheight";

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
    pub required: bool,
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
pub struct Coverage {
    pub owner: Option<String>,
    pub category: &'static str,
    pub via: Option<String>,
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
    pub order_valid: bool,
    pub coverage: BTreeMap<String, Coverage>,
    pub references: BTreeMap<String, Vec<Use>>,
    pub dependencies: Vec<Dependency>,
    pub diagnostics: Vec<Diagnostic>,
    pub deferred: Vec<String>,
    pub reading_heights: BTreeMap<String, crate::budget::ReadingHeight>,
    pub checks: BTreeMap<&'static str, &'static str>,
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

pub fn working(root: &Path, prefix: &str) -> Result<Version> {
    let mut version = Version::working(root, prefix)?;
    let Some(schema) = version
        .files
        .get(project::CONFIG)
        .and_then(|file| table(file).ok())
        .and_then(|table| table.try_into::<Schema>().ok())
        .filter(|schema| validate_schema(&schema.fields, false).is_ok())
    else {
        return Ok(version);
    };
    let mut root_policy = Version {
        commit: None,
        files: BTreeMap::new(),
    };
    if let Some(file) = Version::disk_file(root, project::IGNORE, true)? {
        root_policy.files.insert(project::IGNORE.into(), file);
    }
    let (Ok(root_scope), Ok(scope)) = (project::scope(&root_policy), project::scope(&version))
    else {
        return Ok(version);
    };
    let allowed = |path: &str| {
        root_scope(path)
            && scope(&format!("repo:/{path}"))
            && relative(path, prefix).is_none()
            && !ancestors(directory(path))
                .filter(|parent| *parent != ".")
                .any(|parent| root.join(parent).join(project::CONFIG).exists())
    };
    for doc in schema.documents {
        let Some(path) = doc
            .path
            .strip_prefix("repo:/")
            .filter(|path| document_path(path).is_ok() && allowed(path))
        else {
            continue;
        };
        let Some(mut file) =
            Version::disk_file(root, path, true)?.filter(|file| file.text.is_some())
        else {
            continue;
        };
        file.path = doc.path.clone();
        version.files.insert(doc.path, file);
        for resource in doc.resources {
            let Some(path) = resource_path(&resource).filter(|path| allowed(path)) else {
                continue;
            };
            if let Some(mut file) =
                Version::disk_file(root, path, true)?.filter(|file| file.binary.is_some())
            {
                file.path = resource.clone();
                version.files.insert(resource, file);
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

/// One exact path per line, with identical syntax for working checks and the gate.
pub fn deferral_entries(text: &str) -> impl Iterator<Item = (usize, &str, bool)> {
    let mut seen = BTreeSet::new();
    text.lines().enumerate().filter_map(move |(index, line)| {
        let path = line.trim();
        if path.is_empty() || path.starts_with('#') {
            return None;
        }
        let valid = declared_path(path)
            && !path.contains(['*', '[', ']', '?'])
            && !metadata(path)
            && seen.insert(path);
        Some((index + 1, path, valid))
    })
}

fn metadata(path: &str) -> bool {
    matches!(path, project::CONFIG | project::IGNORE | DEFER | HEIGHT)
        || path.rsplit('/').next() == Some(OBJECT)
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
        if field.kind == Kind::Title {
            ensure!(field.required, "The title field must be required");
        }
        if field.kind == Kind::Next {
            ensure!(!field.required, "The next field must be optional");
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
        ensure!(
            fields.iter().filter(|f| f.kind == Kind::Title).count() == 1,
            "Schema requires exactly one title field"
        );
        for kind in [Kind::Next, Kind::Interface] {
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
                let Some(value) = table.get(&field.name) else {
                    if field.required {
                        diagnostics
                            .push(report(format!("Missing required field {name}")).field(&name));
                    }
                    return None;
                };
                let values = if field.multiple {
                    let Some(array) = value.as_array() else {
                        diagnostics.push(report(format!("{name} requires an array")).field(&name));
                        return None;
                    };
                    if field.required && array.is_empty() {
                        diagnostics
                            .push(report(format!("Required array {name} is empty")).field(&name));
                    }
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

fn order(workspace: &mut Workspace, has_next: bool) {
    let mut siblings = BTreeMap::<Option<String>, Vec<String>>::new();
    for object in workspace
        .objects
        .values()
        .filter(|object| object.path != ".")
    {
        siblings
            .entry(object.parent.clone())
            .or_default()
            .push(object.path.clone());
    }
    if let Some(root) = workspace.objects.get(".") {
        if values(&root.fields).any(|(field, _)| field.kind == Kind::Next) {
            workspace.diagnostics.push(
                warning("error", OBJECT, "Root object cannot declare a next sibling")
                    .at("reading_chain", None),
            );
            workspace.order_valid = false;
        }
    }
    for group in siblings.values_mut() {
        if !has_next || group.is_empty() {
            continue;
        }
        let mut previous = BTreeSet::new();
        let mut following = BTreeMap::new();
        let mut valid = true;
        for path in group.iter() {
            if let Some(next) =
                values(&workspace.objects[path].fields).find_map(|(field, item)| match item {
                    Item::Object { path } if field.kind == Kind::Next => Some(path),
                    _ => None,
                })
            {
                if !group.contains(next) || !previous.insert(next.as_str()) {
                    valid = false;
                    workspace.diagnostics.push(warning(
                        "error",
                        &joined(path, OBJECT),
                        format!(
                            "Invalid next edge to {next}: different parent or duplicate predecessor"
                        ),
                    ).at("reading_chain", None));
                } else {
                    following.insert(path.as_str(), next.as_str());
                }
            }
        }
        let starts = group
            .iter()
            .filter(|path| !previous.contains(path.as_str()))
            .collect::<Vec<_>>();
        let mut sequence = Vec::new();
        let mut visited = BTreeSet::new();
        if let [first] = starts.as_slice() {
            let mut current = Some(first.as_str());
            while let Some(path) = current {
                if !visited.insert(path) {
                    break;
                }
                sequence.push(path.to_owned());
                current = following.get(path).copied();
            }
        }
        if valid && sequence.len() == group.len() {
            *group = sequence;
        } else {
            workspace.order_valid = false;
            workspace.diagnostics.push(warning("error", &joined(&group[0], OBJECT), "Invalid sibling reading chain: expected a unique first object and one acyclic path covering all siblings").at("reading_chain", None));
        }
    }
    let mut stack = if workspace.objects.contains_key(".") {
        vec![".".into()]
    } else {
        siblings
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .rev()
            .collect()
    };
    while let Some(path) = stack.pop() {
        stack.extend(
            siblings
                .remove(&Some(path.clone()))
                .unwrap_or_default()
                .into_iter()
                .rev(),
        );
        workspace.order.push(path);
    }
}

pub fn inspect(
    version: &Version,
    labels: &BTreeMap<String, Range>,
    ignored: &impl Fn(&str) -> bool,
) -> Workspace {
    let mut workspace = Workspace::default();
    let schema = version
        .files
        .get(project::CONFIG)
        .context("Workspace Schema is missing; migrate this snapshot using WORKSPACE-MIGRATION.md")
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
    let mut native = BTreeMap::<String, Vec<String>>::new();
    let mut symbols = BTreeMap::new();
    let mut required_lines = BTreeMap::new();
    let mut declared_records = Vec::new();
    for path in &python_paths {
        let file = &version.files[*path];
        let source = file.text.as_deref();
        let structure = source.and_then(|source| python::extract(source, |_, _| None).ok());
        let Some(structure) = structure.filter(|index| !index.partial) else {
            workspace.diagnostics.push(warning(
                "unknown",
                path,
                "Python syntax is unavailable or incomplete; coverage and dependencies are unknown",
            ).at("code_coverage", None));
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
        required_lines.insert(
            (*path).to_owned(),
            analysis::behavior_lines(source.unwrap()),
        );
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
                if let Some(target) = &target {
                    native
                        .entry((*path).into())
                        .or_default()
                        .push(target.clone());
                }
                declared_records.push((
                    path.to_string(),
                    import.span.line,
                    import.statement.clone(),
                    status,
                    target,
                ));
            }
            if import.requests.is_empty() {
                declared_records.push((
                    path.to_string(),
                    import.span.line,
                    import.statement.clone(),
                    "unknown",
                    None,
                ));
            }
        }
        for call in structure.calls.iter().filter(|call| {
            matches!(
                call.expression.as_str(),
                "__import__" | "importlib.import_module" | "import_module"
            )
        }) {
            declared_records.push((
                path.to_string(),
                call.span.line,
                call.expression.clone(),
                "dynamic",
                None,
            ));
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
    workspace.order_valid = true;
    let next = schema.fields.iter().find(|field| field.kind == Kind::Next);
    for path in &objects {
        let descriptor = joined(path, OBJECT);
        let fields = match table(&version.files[&descriptor]) {
            Ok(table) => {
                let fields =
                    resolver.fields(path, &table, &schema.fields, "", &mut workspace.diagnostics);
                if next.is_some_and(|next| table.contains_key(&next.name))
                    && !values(&fields).any(|(field, _)| field.kind == Kind::Next)
                {
                    workspace.order_valid = false;
                }
                fields
            }
            Err(error) => {
                workspace.order_valid = false;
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
    order(
        &mut workspace,
        schema.fields.iter().any(|f| f.kind == Kind::Next),
    );
    let mut pending = VecDeque::new();
    let mut reached = BTreeMap::<String, Option<String>>::new();
    let mut by_code = BTreeMap::<String, Vec<Option<Range>>>::new();
    for object in workspace.objects.values() {
        for (field, item) in values(&object.fields) {
            if let Item::File { path, range, .. } = item {
                if !reached.contains_key(path) {
                    reached.insert(path.clone(), None);
                    pending.push_back(path.clone());
                }
                workspace
                    .references
                    .entry(path.clone())
                    .or_default()
                    .push(Use {
                        object: object.path.clone(),
                        field: field.name.clone(),
                        range: range.clone(),
                    });
                if field.kind == Kind::Code {
                    by_code.entry(path.clone()).or_default().push(range.clone());
                }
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
            } else {
                reached
                    .entry(resource.clone())
                    .or_insert_with(|| Some(path.clone()));
            }
        }
        if !reached.contains_key(path) {
            reached.insert(path.clone(), None);
            if !path.starts_with("repo:/") {
                pending.push_back(path.clone());
            }
        }
    }
    while let Some(path) = pending.pop_front() {
        let mut targets = native.remove(&path).unwrap_or_default();
        if let Some(source) = version.files[&path].text.as_deref().filter(|_| {
            markdown_path(&path)
                || [".astro", ".js", ".mjs"]
                    .iter()
                    .any(|ext| path.ends_with(ext))
        }) {
            let links = match crate::knowledge::native_links(source, &path) {
                Ok(links) => links,
                Err(error) => {
                    workspace.diagnostics.push(warning(
                        "unknown",
                        &path,
                        format!("Native references unavailable: {error}"),
                    ));
                    vec![]
                }
            };
            for raw in links {
                let raw = raw.split(['#', '?']).next().unwrap_or_default();
                if raw.is_empty() || raw.contains(':') || raw.starts_with("//") {
                    continue;
                }
                let decoded = percent_encoding::percent_decode_str(raw).decode_utf8_lossy();
                let target = normalize(directory(&path), &decoded).ok();
                if let Some(target) =
                    target.filter(|target| regular(version.files.get(target)).is_some())
                {
                    targets.push(target);
                } else {
                    workspace.diagnostics.push(warning(
                        "unknown",
                        &path,
                        format!("Unresolved native resource {raw}"),
                    ));
                }
            }
        }
        for target in targets {
            if ignored(&target) {
                workspace.diagnostics.push(warning(
                    "error",
                    &path,
                    format!("Native reference conflicts with ignore: {target}"),
                ));
            } else if !reached.contains_key(&target) && !in_nested(&target) {
                reached.insert(target.clone(), Some(path.clone()));
                pending.push_back(target);
            }
        }
    }
    let mut deferred = BTreeSet::new();
    if let Some(file) = version.files.get(DEFER) {
        match regular(Some(file)).and_then(|file| file.text.as_deref()) {
            Some(text) => {
                for (line, path, valid) in deferral_entries(text) {
                    if !valid
                        || in_nested(path)
                        || ignored(path)
                        || regular(version.files.get(path)).is_none()
                    {
                        workspace.diagnostics.push(
                            warning(
                                "error",
                                DEFER,
                                format!(
                                    "Invalid, missing, duplicate or ignored deferred file: {path}"
                                ),
                            )
                            .at("file_coverage", Some(line)),
                        );
                    } else {
                        deferred.insert(path.to_owned());
                    }
                }
            }
            None => workspace.diagnostics.push(
                warning("error", DEFER, "Deferral list must be a regular UTF-8 file")
                    .at("file_coverage", None),
            ),
        }
    }
    workspace.deferred = deferred.iter().cloned().collect();
    let mut exemptions = BTreeMap::new();
    if let Some(file) = version.files.get(HEIGHT) {
        match table(file).and_then(|table| {
            table
                .try_into::<BTreeMap<String, String>>()
                .map_err(Into::into)
        }) {
            Ok(reasons) => {
                for (key, reason) in reasons {
                    if reason.trim().is_empty() || !workspace.objects.contains_key(&key) {
                        workspace.diagnostics.push(
                            warning(
                                "error",
                                HEIGHT,
                                format!("Unknown object or missing exception rationale: {key}"),
                            )
                            .at("reading_height", None),
                        );
                    } else {
                        exemptions.insert(key, reason);
                    }
                }
            }
            Err(error) => workspace
                .diagnostics
                .push(warning("error", HEIGHT, error.to_string()).at("reading_height", None)),
        }
    }
    for object in workspace.objects.values() {
        let (height, issue) = crate::budget::inspect(
            object,
            version,
            exemptions.get(&object.path).map(String::as_str),
        );
        workspace
            .reading_heights
            .insert(object.path.clone(), height);
        workspace.diagnostics.extend(issue);
    }
    for path in version
        .files
        .keys()
        .filter(|path| path.as_str() != project::RECORD)
    {
        let owner = (!path.starts_with("repo:/"))
            .then(|| owner(&objects, directory(path)).cloned())
            .flatten();
        let category = if in_nested(path) {
            "nested_workspace"
        } else if metadata(path) {
            if ignored(path) {
                workspace.diagnostics.push(warning(
                    "error",
                    path,
                    "Protocol metadata conflicts with ignore",
                ));
            }
            "protocol"
        } else if ignored(path) {
            "ignored"
        } else if reached.get(path).is_some_and(Option::is_none) {
            "direct"
        } else if reached.contains_key(path) {
            "indirect"
        } else if deferred.contains(path) {
            "deferred"
        } else {
            workspace.diagnostics.push(
                warning(
                    "error",
                    path,
                    "File is neither referenced nor explicitly ignored",
                )
                .at("file_coverage", None),
            );
            "uncovered"
        };
        workspace.coverage.insert(
            path.clone(),
            Coverage {
                owner,
                category,
                via: reached.get(path).cloned().flatten(),
            },
        );
    }
    let mut complete_python = BTreeSet::new();
    for (path, required) in required_lines {
        let ranges = by_code.get(&path);
        let uncovered = required
            .into_iter()
            .filter(|line| {
                !ranges.is_some_and(|ranges| {
                    ranges.iter().any(|range| {
                        range
                            .as_ref()
                            .is_none_or(|range| (range.start..=range.end).contains(line))
                    })
                })
            })
            .collect::<Vec<_>>();
        if uncovered.is_empty() {
            complete_python.insert(path);
        } else {
            let deferred = deferred.contains(&path);
            let state = if deferred {
                "Deferred uncovered Python behavior"
            } else {
                "Uncovered Python behavior"
            };
            workspace.diagnostics.push(
                warning(
                    if deferred { "warning" } else { "error" },
                    &path,
                    format!("{state} at lines {}", line_ranges(&uncovered)),
                )
                .at("code_coverage", uncovered.first().copied()),
            );
        }
    }
    for path in deferred {
        if reached.contains_key(&path)
            && (!path.ends_with(".py") || complete_python.contains(&path))
        {
            workspace.diagnostics.push(
                warning(
                    "error",
                    DEFER,
                    format!(
                        "{path} is completely covered. Remove its entry from {DEFER} and recheck."
                    ),
                )
                .at("file_coverage", None),
            );
        }
    }
    for (source, line, import, state, target) in declared_records {
        let source_owner = owner(&objects, directory(&source));
        let target_owner = target
            .as_ref()
            .and_then(|path| owner(&objects, directory(path)));
        let mut status = state;
        if let (Some(a), Some(b)) = (source_owner, target_owner) {
            if a == b {
                status = if state == "reexport" {
                    "reexport"
                } else {
                    "same_object"
                };
            } else {
                let known = values(&workspace.objects[a].fields).any(|(field, item)|
                    matches!(item, Item::Object { path } if field.kind == Kind::Import && path == b));
                status = if state == "reexport" {
                    "reexport"
                } else if known {
                    "declared"
                } else {
                    "undeclared"
                };
                if !known {
                    workspace.diagnostics.push(warning("error", &source, format!("Line {line}: object {a} imports {b} through {import}; declare a direct import")).at("dependency", Some(line)));
                }
            }
        } else if target.is_some() && source_owner != target_owner {
            status = "unknown_ownership";
        }
        if matches!(
            status,
            "unknown" | "dynamic" | "unknown_ownership" | "reexport"
        ) {
            workspace.diagnostics.push(
                warning(
                    "unknown",
                    &source,
                    format!("Line {line}: dependency analysis {status} for {import}"),
                )
                .at("dependency", Some(line)),
            );
        }
        workspace.dependencies.push(Dependency {
            source,
            line,
            import,
            target,
            owner: target_owner.cloned(),
            status,
        });
    }
    for object in workspace.objects.values() {
        let mut visited = BTreeSet::new();
        let mut dependencies = internal_imports(object).collect::<Vec<_>>();
        while let Some(path) = dependencies.pop() {
            if path == object.path {
                workspace.diagnostics.push(
                    warning(
                        "warning",
                        &joined(&object.path, OBJECT),
                        "Internal knowledge import cycle",
                    )
                    .at("dependency", None),
                );
                break;
            }
            if visited.insert(path) {
                dependencies.extend(internal_imports(&workspace.objects[path]));
            }
        }
    }
    for (category, executed) in [
        ("structure", true),
        ("reading_chain", !workspace.objects.is_empty()),
        ("file_coverage", true),
        ("reading_height", !workspace.objects.is_empty()),
        ("code_coverage", !python_paths.is_empty()),
        (
            "dependency",
            !python_paths.is_empty() || !workspace.objects.is_empty(),
        ),
    ] {
        set_check(&mut workspace, category, executed);
    }
    workspace.schema = Some(schema);
    workspace
}

pub fn set_check(workspace: &mut Workspace, category: &'static str, executed: bool) {
    let status = ["error", "unknown", "warning"]
        .into_iter()
        .find(|level| {
            workspace
                .diagnostics
                .iter()
                .any(|item| item.category == category && item.level == *level)
        })
        .unwrap_or(if executed { "passed" } else { "not_run" });
    workspace.checks.insert(category, status);
}

fn internal_imports(object: &Object) -> impl Iterator<Item = &str> {
    values(&object.fields).filter_map(|(field, item)| match item {
        Item::Object { path } if field.kind == Kind::Import => Some(path.as_str()),
        _ => None,
    })
}

fn line_ranges(lines: &[usize]) -> String {
    let mut ranges = Vec::<(usize, usize)>::new();
    for &line in lines {
        if let Some((_, end)) = ranges.last_mut().filter(|(_, end)| *end + 1 == line) {
            *end = line;
        } else {
            ranges.push((line, line));
        }
    }
    ranges
        .into_iter()
        .map(|(a, b)| {
            if a == b {
                a.to_string()
            } else {
                format!("{a}–{b}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(files: &[(&str, &str)]) -> Version {
        Version {
            commit: None,
            files: files
                .iter()
                .map(|(path, content)| {
                    (
                        (*path).into(),
                        File {
                            path: (*path).into(),
                            mode: "100644".into(),
                            hash: project::digest(content.as_bytes()),
                            size: Some(content.len()),
                            text: Some((*content).into()),
                            binary: None,
                        },
                    )
                })
                .collect(),
        }
    }

    const SCHEMA: &str = r#"
[external.method]
title = "Method"
scope = "Constraints"
[[fields]]
name = "heading"
type = "title"
required = true
[[fields]]
name = "conclusion"
type = "interface"
[[fields]]
name = "incoming"
type = "import"
multiple = true
[[fields]]
name = "reading"
type = "document"
[[fields]]
name = "follows"
type = "next"
[[fields]]
name = "hidden"
type = "text"
display = false
[[fields]]
name = "claim"
type = "record"
multiple = true
fields = [
 { name = "words", type = "text", required = true },
 { name = "example", type = "code", multiple = true }
]
"#;

    fn scan(files: &[(&str, &str)]) -> Workspace {
        let mut version = fixture(files);
        version
            .files
            .extend(fixture(&[(project::CONFIG, SCHEMA)]).files);
        let symbols = crate::knowledge::analyze(&version.files);
        let scope = project::scope(&version).unwrap();
        inspect(&version, &symbols.labels, &|path| !scope(path))
    }

    #[test]
    fn resolves_nested_objects_and_covers_only_executable_ranges() {
        let ws = scan(&[
            (
                "knowledge.toml",
                "heading='Root'\nincoming=['external:method']",
            ),
            (
                "shared/a/knowledge.toml",
                "heading='A'\nfollows='/b'\nincoming=['/b']\nreading='intro.md'\nhidden='private field'\n[[claim]]\nwords='Result'\nexample=['a.py#symbol:Outer.step','a.py#label:declaration']",
            ),
            ("shared/a/deep/leaf/knowledge.toml", "heading='Leaf'"),
            (
                "b/knowledge.toml",
                "heading='B'\n[[claim]]\nwords='B'\nexample=['module.py']",
            ),
            ("b/module.py", "VALUE = 1\n"),
            ("shared/a/intro.md", "![Image](picture.svg)"),
            ("shared/a/picture.svg", "<svg/>"),
            (
                "shared/a/a.py",
                "from b.module import VALUE\n# @label declaration\nclass Outer:\n    '''Docstring'''\n    @decorator\n    def step(self, value=VALUE):\n        return value\n",
            ),
        ]);
        assert_eq!(ws.order, [".", "shared/a", "shared/a/deep/leaf", "b"]);
        assert_eq!(
            ws.objects["shared/a/deep/leaf"].parent.as_deref(),
            Some("shared/a")
        );
        assert_eq!(ws.coverage["shared/a/picture.svg"].category, "indirect");
        assert_eq!(
            ws.coverage["shared/a/picture.svg"].via.as_deref(),
            Some("shared/a/intro.md")
        );
        assert_eq!(ws.references["shared/a/a.py"].len(), 2);
        assert!(
            ws.dependencies
                .iter()
                .any(|dep| dep.status == "declared" && dep.owner.as_deref() == Some("b"))
        );
        assert!(
            ws.diagnostics
                .iter()
                .all(|item| item.category == "reading_height"),
            "{:?}",
            ws.diagnostics
                .iter()
                .map(|item| &item.detail)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn diagnoses_invalid_shapes_paths_chains_and_hidden_files() {
        let ws = scan(&[
            (
                "a/knowledge.toml",
                "heading=''\nfollows='/b'\nincoming='external:absent'\nreading='../../escape.md'\nunknown='stray'\n[[claim]]\nexample=['sample.py#symbol:present']",
            ),
            ("b/knowledge.toml", "heading='B'\nfollows='/a'"),
            (
                "a/sample.py",
                "import sys\nVALUE = 3\ndef present(arg=VALUE):\n    return arg\n",
            ),
            ("trap/a.md", "[other](b.md)"),
            ("trap/b.md", "[other](a.md)"),
            (".claristructignore", "b/knowledge.toml\nprivate.txt\n"),
            ("private.txt", "excluded"),
        ]);
        let errors = ws
            .diagnostics
            .iter()
            .map(|item| item.detail.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for expected in [
            "Blank value",
            "requires an array",
            "leaves workspace",
            "Unknown field",
            "Missing required field",
            "conflicts with ignore",
            "Uncovered Python behavior",
        ] {
            assert!(errors.contains(expected), "{expected}: {errors}");
        }
        assert!(!ws.order_valid);
        assert_eq!(ws.coverage["trap/a.md"].category, "uncovered");
        assert_eq!(ws.coverage["trap/b.md"].category, "uncovered");
        assert_eq!(ws.coverage["private.txt"].category, "ignored");
    }

    #[test]
    fn distinguishes_undeclared_dynamic_and_incomplete_dependencies() {
        let ws = scan(&[
            (
                "a/knowledge.toml",
                "heading='A'\nfollows='/b'\n[[claim]]\nwords='A'\nexample=['a.py','broken.py']",
            ),
            (
                "b/knowledge.toml",
                "heading='B'\n[[claim]]\nwords='B'\nexample=['mod.py']",
            ),
            (
                "a/a.py",
                "from b.mod import X\nimport importlib\nimportlib.import_module('example')\n",
            ),
            ("a/broken.py", "def missing(\n"),
            ("b/mod.py", "X=1\n"),
        ]);
        assert!(ws.dependencies.iter().any(|dep| dep.status == "undeclared"));
        assert!(ws.dependencies.iter().any(|dep| dep.status == "dynamic"));
        assert!(
            ws.diagnostics
                .iter()
                .any(|item| item.path == "a/broken.py" && item.level == "unknown")
        );
    }

    #[test]
    fn preserves_behavior_in_decorators_defaults_headers_and_tests() {
        let source = "# comment\n'''module docs'''\nimport math\nVALUE = 3\n@registration\ndef test_value(value=VALUE):\n    '''Test docstring'''\n    assert value == 3\n";
        assert_eq!(
            analysis::behavior_lines(source)
                .into_iter()
                .collect::<Vec<_>>(),
            [4, 5, 6, 8]
        );
    }

    #[test]
    fn rejects_duplicate_nested_fields_and_multiple_title() {
        let duplicate = SCHEMA.replace("name = \"conclusion\"", "name = \"heading\"");
        let schema: Schema = toml::from_str(&duplicate).unwrap();
        assert!(validate_schema(&schema.fields, false).is_err());
        let nested: Schema = toml::from_str(&SCHEMA.replace(
            "name = \"words\", type = \"text\"",
            "name = \"words\", type = \"title\"",
        ))
        .unwrap();
        assert!(validate_schema(&nested.fields, false).is_err());
    }
}
