use crate::{
    knowledge::Diagnostic,
    project::{self, RECORD},
    review::{self, Model},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
pub struct Log {
    #[serde(default = "project::schema_one")]
    schema: u32,
    pub base: Option<String>,
    pub calls: Vec<Call>,
    pub check: Option<Check>,
    pub self_check: Option<Submission>,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            schema: 1,
            base: None,
            calls: vec![],
            check: None,
            self_check: None,
        }
    }
}

pub fn parse(text: &str) -> Result<Log> {
    let record: Log = serde_json::from_str(text)
        .context("Invalid AI work record. Preserve it and repair before recording")?;
    ensure!(
        record.schema == 1,
        "Unsupported AI work record schema. Use a compatible Claristruct version"
    );
    Ok(record)
}

#[derive(Serialize, Deserialize)]
pub struct Call {
    tool: String,
    unix_seconds: u64,
    scope: String,
    fingerprint: String,
    tool_version: String,
}

#[derive(Serialize, Deserialize)]
pub struct Check {
    #[serde(default)]
    tool_version: Option<String>,
    fingerprint: String,
    diagnostics: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
pub struct Submission {
    #[serde(default)]
    tool_version: Option<String>,
    pub fingerprint: String,
    pub task_set: String,
    pub responses: BTreeMap<String, Answer>,
}

#[derive(Serialize, Deserialize)]
pub struct Answer {
    pub response: String,
    #[serde(default)]
    pub handoff: bool,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Serialize)]
pub struct Task {
    id: String,
    question: String,
    pub path: String,
    pub focus: Option<usize>,
}

#[derive(Serialize)]
pub struct Tasks {
    fingerprint: String,
    task_set: String,
    tasks: Vec<Task>,
}

pub fn tasks(model: &Model) -> Tasks {
    let mut tasks = Vec::new();
    for diagnostic in model.diagnostics.iter().filter(|d| d.level == "design") {
        tasks.push(Task {
            id: project::digest(serde_json::to_string(diagnostic).unwrap().as_bytes()),
            question: diagnostic.detail.clone(),
            path: diagnostic.path.clone(),
            focus: diagnostic.focus,
        });
    }
    let mut changed = BTreeMap::<&str, (usize, usize, usize)>::new();
    for item in model.obligations.iter().filter(|item| item.path != RECORD) {
        let statistics = changed.entry(&item.path).or_default();
        if item.side == "base" {
            statistics.1 += 1;
        } else if item.level == "key" {
            statistics.0 += 1;
        } else {
            statistics.2 += 1;
        }
    }
    if !changed.is_empty() {
        let scope = changed.keys().copied().collect::<Vec<_>>().join(", ");
        let facts = changed.iter().map(|(path,(key,removed,ordinary))|
            format!("{path}: {key} lecture-linked changes, {removed} removed lines, {ordinary} other obligations"))
            .collect::<Vec<_>>().join("; ");
        tasks.push(Task {id:"changed-design".into(),question:format!("{facts}. Which ordinary changes affect a documented decision or contract? Explain why their ownership and verification remain appropriate."),path:scope,focus:None});
    }
    let task_set = project::digest(
        &serde_json::to_vec(&(
            env!("CARGO_PKG_VERSION"),
            &model.base,
            &model.fingerprint,
            &tasks,
        ))
        .unwrap(),
    );
    Tasks {
        fingerprint: model.fingerprint.clone(),
        task_set,
        tasks,
    }
}

pub fn record(
    root: &Path,
    model: &Model,
    tool: &str,
    scope: &str,
    mut submission: Option<Submission>,
) -> Result<()> {
    if let Some(value) = &mut submission {
        let expected = tasks(model);
        ensure!(
            value.fingerprint == expected.fingerprint && value.task_set == expected.task_set,
            "Self-check submission has expired or targets another snapshot"
        );
        ensure!(
            value.responses.len() == expected.tasks.len()
                && expected.tasks.iter().all(|task| value
                    .responses
                    .get(&task.id)
                    .is_some_and(|answer| !answer.response.trim().is_empty())),
            "Respond to every task and identify unresolved items"
        );
        value.tool_version = Some(env!("CARGO_PKG_VERSION").into());
        for task in expected.tasks {
            value.responses.get_mut(&task.id).unwrap().path =
                (task.id != "changed-design").then_some(task.path);
        }
    }
    let _lock = review::lock(root)?;
    let path = project::safe_path(root, RECORD)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let mut log: Log = if project::regular(&path)? {
        parse(&fs::read_to_string(&path)?)?
    } else {
        Log::default()
    };
    if log.base != model.base {
        log = Log {
            base: model.base.clone(),
            ..Log::default()
        };
    }
    log.calls.push(Call {
        tool: tool.into(),
        unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        scope: scope.into(),
        fingerprint: model.fingerprint.clone(),
        tool_version: env!("CARGO_PKG_VERSION").into(),
    });
    if tool == "check" {
        log.check = Some(Check {
            tool_version: Some(env!("CARGO_PKG_VERSION").into()),
            fingerprint: model.fingerprint.clone(),
            diagnostics: serde_json::to_value(
                &model
                    .diagnostics
                    .iter()
                    .filter(|d| d.path != RECORD)
                    .collect::<Vec<&Diagnostic>>(),
            )?,
        });
    }
    if submission.is_some() {
        log.self_check = submission;
    }
    project::atomic_json(&path, &log)
}
