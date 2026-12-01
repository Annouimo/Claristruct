use crate::{
    knowledge::Diagnostic,
    project::{self, RECORD},
    review::{self, Model},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default, Serialize, Deserialize)]
pub struct Log {
    pub base: Option<String>,
    pub calls: Vec<Call>,
    pub check: Option<Check>,
    pub self_check: Option<Submission>,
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
    fingerprint: String,
    diagnostics: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
pub struct Submission {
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
    let files = model
        .obligations
        .iter()
        .map(|item| item.path.as_str())
        .filter(|p| *p != RECORD)
        .collect::<BTreeSet<_>>();
    if !files.is_empty() {
        let scope = files.into_iter().collect::<Vec<_>>().join(", ");
        tasks.push(Task { id:"changed-design".into(),question:"Do the changed files place decisions, contracts and validation in clear ownership boundaries? Identify essential implementation that lacks lecture coverage. Record unresolved decisions explicitly.".into(),path:scope,focus:None });
    }
    let task_set =
        project::digest(&serde_json::to_vec(&(&model.base, &model.fingerprint, &tasks)).unwrap());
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
        for task in expected.tasks {
            value.responses.get_mut(&task.id).unwrap().path =
                (task.id != "changed-design").then_some(task.path);
        }
    }
    let _lock = review::lock(root)?;
    let path = project::safe_path(root, RECORD)?;
    fs::create_dir_all(path.parent().unwrap())?;
    let mut log: Log = if project::regular(&path)? {
        serde_json::from_slice(&fs::read(&path)?)
            .context("Invalid work record. Preserve it and repair before recording")?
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
