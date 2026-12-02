"""Exercise the CLI with the actual Git binary on PATH."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve()
examples = Path(__file__).resolve().parents[1] / "examples/workspaces/python"


def git(path, *args):
    return subprocess.check_output(["git", "-C", path, *args], text=True).strip()


def cli(repo, command, *args, expected=0):
    result = subprocess.run([binary, command, "--project", repo, *args],
                            text=True, capture_output=True)
    assert result.returncode == expected, (command, args, result.returncode, result.stderr)
    return result.stdout if expected == 0 else result.stderr


with tempfile.TemporaryDirectory(prefix="claristruct-snapshots-") as directory:
    outside = Path(directory)
    repo = outside / "repo"
    project = repo / "study"
    shutil.copytree(examples, project)
    git(repo, "init", "-q", "-b", "main")
    git(repo, "config", "user.email", "fixture@example.invalid")
    git(repo, "config", "user.name", "Claristruct")
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", "Original knowledge")
    head = git(repo, "rev-parse", "HEAD")
    read_args = ("--base", "empty", "--object", "layers/drift", "--json")
    snapshot = cli(project, "read", *read_args)
    assert "位置更新" in snapshot
    check = cli(project, "check", "--base", "empty", "--json")
    assert json.loads(check) == []
    original_site = outside / "original"
    cli(project, "build", "--base", "empty", "--scope", ".", "--output", original_site)

    doc = project / "layers/drift/explanation.md"
    code = project / "layers/drift/step.py"
    config = project / "claristruct.toml"
    original_doc, original_config = doc.read_bytes(), config.read_bytes()
    doc.write_text("Uncommitted notes", encoding="utf-8")
    git(repo, "add", "study/layers/drift/explanation.md")
    config.write_text("this is not a valid schema", encoding="utf-8")
    (project / ".claristructignore").write_text("*\n", encoding="utf-8")
    (repo / "claristruct.toml").write_text("uncommitted ancestor", encoding="utf-8")
    code.unlink()
    untracked = project / "layers/drift/extra"
    untracked.mkdir()
    (untracked / "knowledge.toml").write_text('name = "Untracked object"', encoding="utf-8")

    assert cli(project, "read", *read_args, "--target", head) == snapshot
    assert cli(project, "check", "--base", "empty", "--json", "--target", head) == check
    local = json.loads(cli(project, "read", "--base", "empty", "--json"))
    assert local["input"] == "working-directory" and local["target"] is None
    assert json.loads(check) != local["diagnostics"]
    cli(project, "check", "--json", expected=1)
    dirty_site = outside / "dirty"
    cli(project, "build", "--base", "empty", "--scope", ".", "--output", dirty_site)
    for path in original_site.rglob("*"):
        if path.is_file():
            assert path.read_bytes() == (dirty_site / path.relative_to(original_site)).read_bytes(), path
    assert "Commit changes first" in cli(project, "read", "--worktree", expected=2)
    assert "Commit changes first" in cli(project, "read", "--target", "worktree", expected=1)
    assert "only valid for --base" in cli(project, "read", "--target", "empty", expected=1)

    # Commit one actual content change, then compare by HEAD and by the fixed SHA.
    config.write_bytes(original_config)
    git(repo, "restore", "--", "study/.claristructignore")
    (repo / "claristruct.toml").unlink()
    shutil.rmtree(untracked)
    git(repo, "restore", "--", "study/layers/drift/step.py")
    doc.write_bytes(original_doc + b"\nSecond committed edition.\n")
    git(repo, "add", "study/layers/drift/explanation.md")
    git(repo, "commit", "-qm", "Second edition")
    second = git(repo, "rev-parse", "HEAD")
    assert "Second committed edition" in cli(project, "read", *read_args)
    assert cli(project, "read", "--base", head, "--changes", "--json") == cli(
        project, "read", "--base", head, "--target", second, "--changes", "--json")
    assert cli(project, "read", *read_args, "--target", head) == snapshot

    # A historical directory can be absent from disk and its committed schema
    # must still win over a conflicting untracked configuration.
    shutil.rmtree(project)
    assert cli(project, "read", *read_args, "--target", head) == snapshot

    env = {**os.environ, "GIT_ALLOW_PROTOCOL": "file"}
    for depth in ([], ["--depth=1"]):
        clone = outside / ("shallow" if depth else "complete")
        subprocess.run(["git", "clone", "-q", *depth, repo.as_uri(), clone], env=env, check=True)
        assert "Second committed edition" in cli(clone / "study", "read", *read_args)
        if depth:
            assert "fetch the requested history" in cli(
                clone / "study", "read", "--base", head, expected=1)
    print(git(repo, "--version") + " · committed CLI, matching static data, complete and shallow clone")
