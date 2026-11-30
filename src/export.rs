use crate::{
    frontend::Frontend,
    git::Snapshot,
    model::{Space, structure},
    reading::Baseline,
    version,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{fs, path::Path};

fn json(path: &Path, value: &impl Serialize) -> Result<()> {
    fs::create_dir_all(path.parent().context("No output parent")?)?;
    serde_json::to_writer(fs::File::create(path)?, value)?;
    Ok(())
}

pub fn build(
    target: Snapshot,
    base: Option<Snapshot>,
    scope: &str,
    output: &Path,
    frontend: &Frontend,
) -> Result<()> {
    ensure!(
        !output.exists(),
        "Build output already exists. Use a new directory"
    );
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    ensure!(
        !parent.starts_with(&target.root),
        "Build output must be outside the repository being read"
    );
    let target_visible = version::published(&target, scope)?;
    // A newly introduced directory can legitimately be absent from the old snapshot.
    let base_visible = base
        .as_ref()
        .map(|old| {
            version::published(old, scope).unwrap_or_else(|_| vec![false; old.entries.len()])
        })
        .unwrap_or_default();
    let record = base.map(|old| Baseline {
        format: 1,
        commit: old.commit,
    });
    let mut space = Space::open(target, Ok(record))?;
    ensure!(
        space.baseline_error.is_none(),
        "Cannot export baseline: {}",
        space.baseline_error.as_deref().unwrap_or("")
    );
    // Assets are immutable within a build and both commit IDs are already public in its manifest.
    space.token = format!(
        "{}-{}",
        space.target.commit,
        space.base.as_ref().map_or("target", |old| &old.commit)
    );
    // An unpublished rename endpoint becomes a plain addition or deletion.
    space.changes.retain_mut(|change| {
        let old = change.old.filter(|&id| base_visible[id]);
        let new = change.new.filter(|&id| target_visible[id]);
        if change.kind == "moved" {
            match (old, new) {
                (None, Some(_)) => {
                    change.kind = "added";
                    change.old = None;
                }
                (Some(_), None) => {
                    change.kind = "deleted";
                    change.new = None;
                }
                _ => {}
            }
        }
        (old.is_some() || new.is_some()) && change.old == old && change.new == new
    });
    let temporary = tempfile::tempdir_in(&parent)?;
    let root = temporary.path();
    frontend.copy_to(root)?;
    let manifest = space.manifest(None, Some((&target_visible, &base_visible)));
    let api = root.join("api");
    json(&api.join("snapshot.json"), &manifest)?;
    let resources = api.join("session").join(&space.token);
    for (side, mask) in [("target", &target_visible), ("base", &base_visible)] {
        let Some(snapshot) = space.version(side) else {
            continue;
        };
        for entry in snapshot
            .entries
            .iter()
            .filter(|entry| mask[entry.id] && matches!(entry.kind, "symlink" | "file"))
        {
            let bytes = match snapshot.read(entry) {
                Ok(bytes) => bytes,
                Err(error) => {
                    json(
                        &resources.join(format!("{side}/blob/{}/error.json", entry.id)),
                        &error.to_string(),
                    )?;
                    continue;
                }
            };
            let blob = resources.join(format!("{side}/blob/{}/content.bin", entry.id));
            fs::create_dir_all(blob.parent().unwrap())?;
            fs::write(blob, bytes)?;
            if entry.kind == "file" && entry.name.ends_with(".py") {
                let index = match structure(snapshot, entry) {
                    Ok(mut index) => {
                        for import in &mut index.imports {
                            import.targets.retain(|t| mask[t.file]);
                        }
                        Ok(index)
                    }
                    Err(error) => Err(error.to_string()),
                };
                json(
                    &resources.join(format!("{side}/structure/{}/index.json", entry.id)),
                    &index,
                )?;
            }
        }
    }
    if let Some(old) = &space.base {
        for (id, change) in &manifest.changes {
            json(
                &resources.join(format!("diff/{id}/patch.json")),
                &version::patch(old, &space.target, change)?,
            )?;
        }
    }
    let temporary = temporary.keep();
    if let Err(error) = fs::rename(&temporary, output) {
        let _ = fs::remove_dir_all(&temporary);
        return Err(error.into());
    }
    println!(
        "Built {} @ {} in {}",
        space.target.project,
        space.target.commit,
        output.display()
    );
    Ok(())
}
