use crate::{
    knowledge::{self, Diagnostic, Range},
    project::{self, Version},
};
use anyhow::Result;
use serde::Serialize;
use similar::{ChangeTag, TextDiff};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct Change {
    pub id: String,
    pub path: String,
    pub side: &'static str,
    pub line: Option<usize>,
    pub text: String,
    pub target_anchor: Option<usize>,
    pub category: &'static str,
    pub objects: Vec<String>,
}

#[derive(Serialize)]
pub struct KnowledgeChange {
    pub kind: &'static str,
    pub key: String,
    pub title: String,
    pub status: &'static str,
    pub fields: Vec<String>,
}

#[derive(Serialize)]
pub struct Model {
    pub title: String,
    pub base: Option<String>,
    pub target: Option<String>,
    pub base_commit: Option<crate::git::CommitInfo>,
    pub target_commit: Option<crate::git::CommitInfo>,
    pub fingerprint: String,
    pub base_fingerprint: Option<String>,
    pub workspace_prefix: String,
    pub workspace: crate::workspace::Workspace,
    pub baseline_workspace: Option<crate::workspace::Workspace>,
    pub files: Vec<DisplayFile>,
    pub changes: Vec<Change>,
    pub knowledge_changes: Vec<KnowledgeChange>,
    pub item_comparisons:
        BTreeMap<&'static str, BTreeMap<String, BTreeMap<String, ItemComparison>>>,
    pub diagnostics: Vec<Diagnostic>,
    pub definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub labels: BTreeMap<String, Range>,
    pub base_labels: BTreeMap<String, Range>,
    pub base_definitions: BTreeMap<String, Vec<knowledge::Definition>>,
    pub base_selection: String,
    pub target_selection: String,
    pub base_strategy: &'static str,
    pub renames: Vec<(String, String)>,
    pub work_record: Option<serde_json::Value>,
}

#[derive(Serialize)]
pub struct DisplayFile {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub identity: String,
    pub excluded: bool,
    pub present_before: bool,
    pub present_after: bool,
    pub image_before: Option<String>,
    pub image_after: Option<String>,
}

#[derive(Serialize)]
pub struct ItemComparison {
    status: &'static str,
    counterpart: Option<usize>,
}

fn without_ranges(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            if object.get("type").and_then(serde_json::Value::as_str) == Some("file") {
                object.remove("range");
            }
            object.values_mut().for_each(without_ranges);
        }
        serde_json::Value::Array(array) => array.iter_mut().for_each(without_ranges),
        _ => {}
    }
}

fn item_comparisons(
    fields: &[crate::workspace::Value],
    previous: &[crate::workspace::Value],
    path: &mut Vec<String>,
    result: &mut BTreeMap<String, ItemComparison>,
) {
    use crate::workspace::{Item, Kind};
    let signature = |item: &Item| {
        let mut value = serde_json::to_value(item).expect("serializable item");
        without_ranges(&mut value);
        value.to_string()
    };
    fn identity(item: &Item) -> Vec<(&str, &str)> {
        fn code(item: &Item) -> Option<(&str, &str)> {
            match item {
                Item::File { path, selector, .. } => {
                    Some((path, selector.as_deref().unwrap_or_default()))
                }
                _ => None,
            }
        }
        match item {
            Item::Record { fields } => {
                let mut keys = fields
                    .iter()
                    .filter(|field| field.kind == Kind::Code)
                    .flat_map(|field| field.items.iter().filter_map(code))
                    .collect::<Vec<_>>();
                keys.sort_unstable();
                keys
            }
            item => code(item).into_iter().collect(),
        }
    }
    for field in fields {
        let old = previous
            .iter()
            .find(|other| other.name == field.name && other.kind == field.kind)
            .map_or(&[][..], |other| other.items.as_slice());
        let mut exact = BTreeMap::<_, std::collections::VecDeque<usize>>::new();
        for (index, item) in old.iter().enumerate() {
            exact.entry(signature(item)).or_default().push_back(index);
        }
        let pairs = field
            .items
            .iter()
            .map(|item| {
                exact
                    .get_mut(&signature(item))
                    .and_then(|indices| indices.pop_front())
            })
            .collect::<Vec<_>>();
        let unmatched = (0..old.len())
            .filter(|index| !pairs.contains(&Some(*index)))
            .collect::<Vec<_>>();
        path.push(field.name.clone());
        for (index, item) in field.items.iter().enumerate() {
            let (status, counterpart) = if let Some(other) = pairs[index] {
                ("equal", Some(other))
            } else if field.items.len() == 1
                && old.len() == 1
                && matches!((item, &old[0]), (Item::Text { .. }, Item::Text { .. }))
            {
                ("modified", Some(0))
            } else {
                let key = identity(item);
                let matching = unmatched
                    .iter()
                    .copied()
                    .filter(|index| !key.is_empty() && identity(&old[*index]) == key)
                    .collect::<Vec<_>>();
                if matching.len() == 1
                    && field
                        .items
                        .iter()
                        .filter(|item| identity(item) == key)
                        .count()
                        == 1
                {
                    ("modified", Some(matching[0]))
                } else {
                    (
                        if unmatched.is_empty() {
                            "added"
                        } else {
                            "unknown"
                        },
                        None,
                    )
                }
            };
            path.push(index.to_string());
            result.insert(
                serde_json::to_string(path).expect("serializable field path"),
                ItemComparison {
                    status,
                    counterpart,
                },
            );
            if let (Item::Record { fields }, Some(Item::Record { fields: other })) =
                (item, counterpart.map(|index| &old[index]))
            {
                item_comparisons(fields, other, path, result);
            }
            path.pop();
        }
        path.pop();
    }
}

pub fn inspect(
    version: &Version,
) -> (
    crate::workspace::Workspace,
    BTreeMap<String, Vec<knowledge::Definition>>,
    BTreeMap<String, Range>,
) {
    let rules = project::scope(version);
    let included = |path: &str| {
        rules.as_ref().is_ok_and(|scope| scope(path))
            && !path.match_indices('/').any(|(index, _)| {
                version
                    .files
                    .contains_key(&format!("{}/claristruct.toml", &path[..index]))
            })
    };
    let files = version
        .files
        .iter()
        .filter(|(path, _)| included(path))
        .map(|(path, file)| (path.clone(), file.clone()))
        .collect();
    let symbols = knowledge::analyze(&files);
    let mut model = crate::workspace::inspect(version, &symbols.labels, &|path| !included(path));
    model.diagnostics.extend(symbols.diagnostics);
    if let Err(error) = rules {
        model.diagnostics.push(knowledge::warning(
            "error",
            project::IGNORE,
            format!("{error:#}"),
        ));
    }
    crate::workspace::set_check(&mut model, "structure", true);
    (model, symbols.definitions, symbols.labels)
}

pub fn build(
    base: Option<&Version>,
    target: &Version,
    include_record: bool,
    _publication: Option<&str>,
) -> Result<Model> {
    use crate::{workspace, workspace::Workspace};
    let empty = Version {
        commit: None,
        files: BTreeMap::new(),
    };
    let old = base.unwrap_or(&empty);
    let old_scope = project::scope(old);
    let new_scope = project::scope(target);
    let included = |old_side: bool, path: &str| {
        let version = if old_side { old } else { target };
        if path.match_indices('/').any(|(index, _)| {
            version
                .files
                .contains_key(&format!("{}/claristruct.toml", &path[..index]))
        }) {
            return false;
        }
        let scope = if old_side { &old_scope } else { &new_scope };
        scope.as_ref().is_ok_and(|scope| scope(path))
    };
    let (mut workspace, definitions, labels) = inspect(target);
    let (mut baseline_workspace, base_definitions, base_labels) = if let Some(base) = base {
        let (ws, defs, labels) = inspect(base);
        (Some(ws), defs, labels)
    } else {
        (None, Default::default(), Default::default())
    };
    let paths = old
        .files
        .keys()
        .chain(target.files.keys())
        .filter(|path| path.as_str() != project::RECORD)
        .collect::<BTreeSet<_>>();
    let mut files = Vec::new();
    let mut changes = Vec::new();
    for path in paths {
        let before = old.files.get(path);
        let after = target.files.get(path);
        let old_visible = before.is_some() && included(true, path);
        let new_visible = after.is_some() && included(false, path);
        let excluded = !old_visible && !new_visible;
        if !excluded {
            let before = before.filter(|_| old_visible);
            let after = after.filter(|_| new_visible);
            files.push(DisplayFile {
                path: path.clone(),
                excluded,
                present_before: before.is_some(),
                present_after: after.is_some(),
                before: before.and_then(|file| file.text.clone()),
                after: after.and_then(|file| file.text.clone()),
                identity: format!("{} → {}", identity(before), identity(after)),
                image_before: before.and_then(image),
                image_after: after.and_then(image),
            });
        }
        if before
            .zip(after)
            .is_some_and(|(a, b)| a.hash == b.hash && a.mode == b.mode)
            && (old_visible == new_visible || !old_visible && !new_visible)
        {
            continue;
        }
        let mut add = |side, line: Option<usize>, text, target_anchor| {
            let refs = |model: &Workspace| {
                let mut location = path.as_str();
                while let Some(via) = model
                    .coverage
                    .get(location)
                    .and_then(|record| record.via.as_deref())
                {
                    location = via;
                }
                model
                    .references
                    .get(location)
                    .into_iter()
                    .flatten()
                    .filter(|reference| {
                        location != path
                            || line.is_none_or(|n| {
                                reference
                                    .range
                                    .as_ref()
                                    .is_none_or(|range| (range.start..=range.end).contains(&n))
                            })
                    })
                    .map(|reference| reference.object.clone())
                    .collect::<BTreeSet<_>>()
            };
            let mut objects = BTreeSet::new();
            if side != "target" && old_visible {
                if let Some(base) = &baseline_workspace {
                    objects.extend(refs(base));
                }
            }
            if side != "base" && new_visible {
                objects.extend(refs(&workspace));
            }
            if path.rsplit('/').next() == Some(workspace::OBJECT) {
                let object = path.rsplit_once('/').map_or(".", |(dir, _)| dir);
                objects.insert(object.to_owned());
            }
            let category = if (side == "base" && !old_visible)
                || (side == "target" && !new_visible)
                || excluded
            {
                "excluded"
            } else if path.starts_with("repo:/")
                || workspace
                    .schema
                    .as_ref()
                    .is_some_and(|schema| schema.documents.iter().any(|doc| &doc.path == path))
                || baseline_workspace
                    .as_ref()
                    .and_then(|ws| ws.schema.as_ref())
                    .is_some_and(|schema| schema.documents.iter().any(|doc| &doc.path == path))
                || !objects.is_empty()
                || matches!(path.as_str(), project::CONFIG | project::IGNORE)
            {
                "associated"
            } else {
                "unassociated"
            };
            let text = if category == "excluded" {
                "Excluded by workspace scope".into()
            } else {
                text
            };
            changes.push(Change {
                id: project::digest(format!("{path}\0{side}\0{line:?}").as_bytes()),
                path: path.clone(),
                side,
                line,
                text,
                target_anchor,
                category,
                objects: objects.into_iter().collect(),
            });
        };
        if excluded {
            add("metadata", None, String::new(), None);
            continue;
        }
        let a = before
            .map_or(Some(""), |file| file.text.as_deref())
            .filter(|_| old_visible || before.is_none());
        let b = after
            .map_or(Some(""), |file| file.text.as_deref())
            .filter(|_| new_visible || after.is_none());
        let mut emitted = false;
        if let (Some(a), Some(b)) = (a, b) {
            let mut next_target = 1;
            for change in TextDiff::from_lines(a, b).iter_all_changes() {
                let anchor = change.new_index().map_or(next_target, |index| index + 1);
                if change.new_index().is_some() {
                    next_target = anchor + 1;
                }
                let (side, line) = match change.tag() {
                    ChangeTag::Equal => continue,
                    ChangeTag::Insert => ("target", change.new_index().unwrap() + 1),
                    ChangeTag::Delete => ("base", change.old_index().unwrap() + 1),
                };
                add(
                    side,
                    Some(line),
                    change.value().trim_end_matches(['\r', '\n']).into(),
                    Some(anchor),
                );
                emitted = true;
            }
        }
        if !emitted || before.zip(after).is_some_and(|(a, b)| a.mode != b.mode) {
            add(
                "metadata",
                None,
                format!(
                    "{} → {}",
                    identity(before.filter(|_| old_visible)),
                    identity(after.filter(|_| new_visible))
                ),
                None,
            );
        }
    }
    let change_status = if base.is_none() {
        "not_run"
    } else if baseline_workspace
        .as_ref()
        .is_none_or(|past| past.schema.is_none())
        || workspace.schema.is_none()
        || changes
            .iter()
            .any(|change| change.category == "unassociated")
    {
        "unknown"
    } else {
        "passed"
    };
    workspace.checks.insert("changes", change_status);
    if let Some(old) = &mut baseline_workspace {
        old.checks.insert("changes", change_status);
    }
    let knowledge_changes =
        knowledge_changes(baseline_workspace.as_ref(), &workspace, &files, &changes);
    let mut item_matches = BTreeMap::new();
    if let Some(old) = &baseline_workspace {
        for (side, current, previous) in [("base", old, &workspace), ("target", &workspace, old)] {
            let per_object = current
                .objects
                .iter()
                .map(|(path, object)| {
                    let mut facts = BTreeMap::new();
                    let old = previous
                        .objects
                        .get(path)
                        .map_or(&[][..], |object| object.fields.as_slice());
                    item_comparisons(&object.fields, old, &mut Vec::new(), &mut facts);
                    (path.clone(), facts)
                })
                .collect();
            item_matches.insert(side, per_object);
        }
    }
    let diagnostics = workspace.diagnostics.clone();
    let title = workspace
        .schema
        .as_ref()
        .and_then(|schema| schema.title.clone())
        .unwrap_or_else(|| "Claristruct".into());
    let work_record = if include_record {
        target
            .files
            .get(project::RECORD)
            .and_then(|f| f.text.as_deref())
            .and_then(|text| crate::evidence::parse(text).ok())
            .and_then(|record| serde_json::to_value(record).ok())
    } else {
        None
    };
    Ok(Model {
        title,
        base: old.commit.clone(),
        target: target.commit.clone(),
        base_commit: None,
        target_commit: None,
        fingerprint: target.fingerprint(),
        base_fingerprint: base.map(Version::fingerprint),
        workspace_prefix: String::new(),
        workspace,
        baseline_workspace,
        files,
        changes,
        knowledge_changes,
        item_comparisons: item_matches,
        diagnostics,
        definitions,
        labels,
        base_definitions,
        base_labels,
        base_selection: String::new(),
        target_selection: String::new(),
        base_strategy: "",
        renames: vec![],
        work_record,
    })
}

fn image(file: &project::File) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if !file.mode.starts_with("100") {
        return None;
    }
    let mime = match file.path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpeg" | "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    };
    let bytes = file
        .binary
        .as_deref()
        .or_else(|| file.text.as_deref().map(str::as_bytes))?;
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn identity(file: Option<&project::File>) -> String {
    file.map(|file| {
        format!(
            "{} · {} · {} bytes",
            file.mode,
            file.hash,
            file.size.map_or("?".into(), |size| size.to_string())
        )
    })
    .unwrap_or_else(|| "absent".into())
}

pub fn text_diff(model: &Model, path: Option<&str>) -> String {
    let changed = model
        .changes
        .iter()
        .map(|item| item.path.as_str())
        .collect::<BTreeSet<_>>();
    let mut result = String::new();
    for file in model.files.iter().filter(|file| {
        changed.contains(file.path.as_str()) && path.is_none_or(|path| path == file.path)
    }) {
        let before = if file.present_before {
            format!("a/{}", file.path)
        } else {
            "/dev/null".into()
        };
        let after = if file.present_after {
            format!("b/{}", file.path)
        } else {
            "/dev/null".into()
        };
        let original = file
            .before
            .as_deref()
            .or((!file.present_before).then_some(""));
        let current = file
            .after
            .as_deref()
            .or((!file.present_after).then_some(""));
        if let (Some(a), Some(b)) = (original, current) {
            result.push_str(
                &TextDiff::from_lines(a, b)
                    .unified_diff()
                    .header(&before, &after)
                    .to_string(),
            );
        }
        if original == current || original.is_none() || current.is_none() {
            result.push_str(&format!("{:?}  {}\n", file.path, file.identity));
        }
    }
    result
}

fn knowledge_changes(
    base: Option<&crate::workspace::Workspace>,
    target: &crate::workspace::Workspace,
    files: &[DisplayFile],
    changes: &[Change],
) -> Vec<KnowledgeChange> {
    use crate::workspace::{Item, Kind, Value, values};
    let empty = crate::workspace::Workspace::default();
    let base = base.unwrap_or(&empty);
    let mut result = Vec::new();
    let changed_files = changes
        .iter()
        .filter(|item| item.category != "excluded")
        .map(|item| item.path.as_str())
        .collect::<BTreeSet<_>>();
    let add =
        |result: &mut Vec<_>, kind, key: &str, title: &str, before, after, modified, fields| {
            let status = match (before, after, modified) {
                (false, true, _) => "added",
                (true, false, _) => "removed",
                (true, true, true) => "modified",
                _ => return,
            };
            result.push(KnowledgeChange {
                kind,
                key: key.to_owned(),
                title: title.to_owned(),
                status,
                fields,
            });
        };
    let field_text = |field: &Value| {
        let mut data = serde_json::to_value(field).expect("Knowledge fields are serializable");
        without_ranges(&mut data);
        data
    };
    for path in base
        .objects
        .keys()
        .chain(target.objects.keys())
        .collect::<BTreeSet<_>>()
    {
        let before = base.objects.get(path);
        let after = target.objects.get(path);
        let by_name = |object: Option<&crate::workspace::Object>| {
            object
                .into_iter()
                .flat_map(|object| &object.fields)
                .filter(|field| field.kind != Kind::Next)
                .map(|field| (field.name.clone(), field_text(field)))
                .collect::<BTreeMap<_, _>>()
        };
        let left = by_name(before);
        let right = by_name(after);
        let fields = left
            .keys()
            .chain(right.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|name| left.get(*name) != right.get(*name))
            .cloned()
            .collect::<Vec<_>>();
        let linked_source_changed = changes.iter().any(|item| item.category != "excluded"
            && item.objects.contains(path) && item.path.rsplit('/').next() != Some(crate::workspace::OBJECT))
            || before.into_iter().chain(after).any(|object| values(&object.fields).any(|(field, item)| {
                matches!(item, Item::File { path, .. } if field.kind != Kind::Code && changed_files.contains(path.as_str()))
            }));
        add(
            &mut result,
            "object",
            path,
            &after.or(before).unwrap().title,
            before.is_some(),
            after.is_some(),
            !fields.is_empty() || linked_source_changed,
            fields,
        );
    }
    let old_schema = base.schema.as_ref();
    let new_schema = target.schema.as_ref();
    add(
        &mut result,
        "schema",
        "claristruct.toml",
        "工作区规范",
        old_schema.is_some(),
        new_schema.is_some(),
        changed_files.contains(project::CONFIG),
        vec![],
    );
    let documents = |workspace: &crate::workspace::Workspace| {
        workspace
            .schema
            .iter()
            .flat_map(|schema| &schema.documents)
            .map(|doc| (doc.path.clone(), doc.title.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let old_docs = documents(base);
    let new_docs = documents(target);
    for path in old_docs
        .keys()
        .chain(new_docs.keys())
        .collect::<BTreeSet<_>>()
    {
        let before = old_docs.get(path);
        let after = new_docs.get(path);
        let file = files.iter().find(|file| &file.path == path);
        add(
            &mut result,
            "document",
            path,
            after.or(before).unwrap(),
            before.is_some() && file.is_some_and(|file| file.present_before),
            after.is_some() && file.is_some_and(|file| file.present_after),
            before != after || changed_files.contains(path.as_str()),
            vec![],
        );
    }
    let old_external = old_schema
        .into_iter()
        .flat_map(|schema| &schema.external)
        .collect::<BTreeMap<_, _>>();
    let new_external = new_schema
        .into_iter()
        .flat_map(|schema| &schema.external)
        .collect::<BTreeMap<_, _>>();
    for id in old_external
        .keys()
        .chain(new_external.keys())
        .collect::<BTreeSet<_>>()
    {
        let before = old_external.get(id);
        let after = new_external.get(id);
        add(
            &mut result,
            "external",
            id,
            &after.or(before).unwrap().title,
            before.is_some(),
            after.is_some(),
            serde_json::to_value(before).ok() != serde_json::to_value(after).ok(),
            vec![],
        );
    }
    result
}

pub fn maintenance_context(model: &Model, current: &crate::workspace::Object) -> serde_json::Value {
    use serde_json::json;
    let workspace = &model.workspace;
    let summary = |object: &crate::workspace::Object| {
        json!({
            "path": object.path, "title": object.title, "interface": object.interface,
            "scope": workspace.coverage.iter().filter(|(_, value)| value.owner.as_deref() == Some(&object.path))
                .map(|(path, _)| path).collect::<Vec<_>>()
        })
    };
    let parent = current
        .parent
        .as_ref()
        .and_then(|path| workspace.objects.get(path))
        .map(&summary);
    let children = workspace
        .order
        .iter()
        .filter_map(|path| workspace.objects.get(path))
        .filter(|object| object.parent.as_deref() == Some(&current.path))
        .map(&summary)
        .collect::<Vec<_>>();
    let documents = workspace
        .schema
        .iter()
        .flat_map(|schema| &schema.documents)
        .filter_map(|doc| {
            let file = model.files.iter().find(|file| file.path == doc.path)?;
            Some(json!({"title":doc.title,"path":doc.path,"source":file.after.as_ref()?}))
        })
        .collect::<Vec<_>>();
    let diagnostics = workspace
        .diagnostics
        .iter()
        .filter(|item| {
            item.path == project::CONFIG
                || workspace
                    .coverage
                    .get(&item.path)
                    .is_some_and(|coverage| coverage.owner.as_deref() == Some(&current.path))
                || workspace
                    .references
                    .get(&item.path)
                    .is_some_and(|uses| uses.iter().any(|item| item.object == current.path))
        })
        .collect::<Vec<_>>();
    json!({
        "target": model.target, "base": model.base, "workspace": model.workspace_prefix,
        "schema": workspace.schema, "documents": documents, "checks": workspace.checks,
        "reading_height": workspace.reading_heights.get(&current.path), "input": model.target_selection,
        "scope": summary(current)["scope"], "parent": parent, "children": children,
        "diagnostics": diagnostics,
        "changes": model.changes.iter().filter(|change| change.category != "excluded" && change.objects.contains(&current.path)).collect::<Vec<_>>()
    })
}

#[cfg(test)]
mod compare_tests {
    use super::*;
    use crate::workspace::{Item, Kind, Value};

    fn text(value: &str) -> Item {
        Item::Text {
            text: value.to_owned(),
        }
    }

    fn record(value: &str) -> Item {
        Item::Record {
            fields: vec![Value {
                name: "description".into(),
                label: "description".into(),
                kind: Kind::Text,
                display: true,
                items: vec![text(value)],
            }],
        }
    }

    fn design(values: Vec<Item>) -> Vec<Value> {
        vec![Value {
            name: "design".into(),
            label: "design".into(),
            kind: Kind::Record,
            display: true,
            items: values,
        }]
    }

    #[test]
    fn matches_same_records_before_classifying_insertions_and_ambiguous_edits() {
        let base = design(vec![record("A"), record("A"), record("B")]);
        let target = design(vec![
            record("B"),
            record("inserted"),
            record("A"),
            record("A"),
        ]);
        let mut facts = BTreeMap::new();
        item_comparisons(&target, &base, &mut Vec::new(), &mut facts);
        assert_eq!(facts[r#"["design","0"]"#].counterpart, Some(2));
        assert_eq!(facts[r#"["design","1"]"#].status, "added");
        assert_eq!(facts[r#"["design","2","description","0"]"#].status, "equal");
        assert_eq!(facts[r#"["design","3"]"#].counterpart, Some(1));
        let ambiguous = design(vec![record("different"), record("B")]);
        let mut facts = BTreeMap::new();
        item_comparisons(&ambiguous, &base, &mut Vec::new(), &mut facts);
        assert_eq!(facts[r#"["design","0"]"#].status, "unknown");
        assert_eq!(facts[r#"["design","1"]"#].status, "equal");
    }
}
