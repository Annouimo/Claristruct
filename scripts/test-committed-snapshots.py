"""Exercise read and independent static publishing with the selected Git."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve()


def git(repo, *args):
    return subprocess.check_output(["git", "-C", repo, *args], text=True).strip()


def cli(repo, command, *args, expected=0):
    output = subprocess.run([binary, command, "--project", repo, *args], text=True, capture_output=True)
    assert output.returncode == expected, (args, output.stdout, output.stderr)
    return output.stdout if expected == 0 else output.stderr


with tempfile.TemporaryDirectory(prefix="claristruct-snapshots-") as temp:
    root = Path(temp)
    repo = root / "repo"
    repo.mkdir()
    git(repo, "init", "-q", "-b", "main")
    git(repo, "config", "user.email", "fixture@example.invalid")
    git(repo, "config", "user.name", "Fixture")
    note = repo / "README.md"
    note.write_text("# Original\n")
    (repo / ".claristructignore").write_text("excluded.txt\n")
    (repo / "excluded.txt").write_text("PRIVATE_SENTINEL")
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", "Original")
    first = git(repo, "rev-parse", "HEAD")
    assert cli(repo, "check", "--json").strip() == "[]"
    old_site = root / "first"
    cli(repo, "build", "--scope", ".", "--base", "empty", "--output", old_site)
    note.write_text("# Staged\n")
    git(repo, "add", "README.md")
    note.write_text("UNCOMMITTED_SENTINEL")
    assert cli(repo, "read", "--path", "README.md") == "# Original\n"
    assert cli(repo, "read", "--path", "README.md", "--target", first) == "# Original\n"
    assert "committed scope" in cli(repo, "read", "--path", "excluded.txt", expected=1)
    dirty_site = root / "dirty"
    cli(repo, "build", "--scope", ".", "--base", "empty", "--output", dirty_site)
    assert all(path.read_bytes() == (dirty_site / path.relative_to(old_site)).read_bytes()
               for path in old_site.rglob("*") if path.is_file())
    note.write_text("# Committed edition\n")
    git(repo, "add", "README.md")
    git(repo, "commit", "-qm", "Edition")
    second = git(repo, "rev-parse", "HEAD")
    site = root / "comparison"
    cli(repo, "build", "--scope", ".", "--base", first, "--target", second, "--output", site)
    manifest = json.loads((site / "api/reader.json").read_text())
    assert manifest["model"]["target"] == second
    assert manifest["model"]["workspace"]["schema"] is None
    entry = next(file for file in manifest["model"]["files"] if file["path"] == "README.md")
    assert "before" not in entry and entry["changed"]
    payload = json.loads((site / "api/files" / (entry["key"] + ".json")).read_text())
    assert payload["file"]["before"] == "# Original\n"
    assert payload["file"]["after"] == "# Committed edition\n"
    assert "+# Committed edition" in payload["patch"]
    assert not any(b"PRIVATE_SENTINEL" in path.read_bytes() for path in (site / "api").rglob("*.json"))
    env = {**os.environ, "GIT_ALLOW_PROTOCOL": "file"}
    for depth in ([], ["--depth=1"]):
        clone = root / ("shallow" if depth else "complete")
        subprocess.run(["git", "clone", "-q", *depth, repo.as_uri(), clone], env=env, check=True)
        assert cli(clone, "read", "--path", "README.md") == "# Committed edition\n"
        if depth:
            assert "fetch the requested history" in cli(clone, "read", "--base", first, expected=1)
    print(git(repo, "--version") + " · plain repository, pinned reads, static scope and lazy comparisons")
