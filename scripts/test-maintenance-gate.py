"""Exercise check's disk and exact-commit approval paths on an isolated repo."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(prefix="claristruct-maintenance-") as temporary:
    root = Path(temporary)
    repo = root / "repo"
    repo.mkdir()

    def git(*args):
        return subprocess.check_output(
            ["git", "-C", repo, *args], text=True
        ).strip()

    def execute(*args, expected=0):
        result = subprocess.run(
            [binary, args[0], "--project", repo, *args[1:]],
            text=True, capture_output=True,
        )
        assert result.returncode == expected, (args, result.stdout, result.stderr)
        return result

    def commit(subject):
        git("add", "-A")
        git("commit", "-qm", subject)
        return git("rev-parse", "HEAD")

    git("init", "-q")
    git("config", "user.name", "Gate fixture")
    git("config", "user.email", "fixture@example.invalid")
    (repo / "claristruct.toml").write_text(
        '[[fields]]\nname="title"\ntype="title"\nrequired=true\n'
        '[[fields]]\nname="article"\ntype="document"\n'
    )
    knowledge = repo / "knowledge.toml"
    knowledge.write_text('title="Trusted"\n')
    execute("check")
    trusted = commit("Trusted base")
    knowledge.write_text('title="Staged"\n')
    git("add", "knowledge.toml")
    knowledge.write_text('title="After staging"\narticle="draft.md"\n')
    draft = repo / "draft.md"
    draft.write_text(("Broad reading example with English and 中文. " * 12 + "\n\n") * 30)
    disk = json.loads(execute("read", "--object", ".", "--context").stdout)
    assert disk["object"]["title"] == "After staging"
    assert disk["context"]["target"] is None
    assert "reading_height" in execute("check", "--json", expected=1).stdout
    assert json.loads(execute("check", "--target", trusted, "--json").stdout) == []
    long_commit = commit("Candidate too tall")
    execute("check", "--target", long_commit, "--gate-base", trusted, expected=1)
    draft.write_text("A short and coherent explanation.\n")
    accepted = commit("Coherent candidate")
    execute("check", "--target", accepted, "--gate-base", trusted)
    execute("check", "--target", "HEAD", "--gate-base", trusted, expected=1)
    (repo / "later.md").write_text("Explicitly deferred")
    defer = repo / ".claristructdefer"
    defer.write_text("later.md\n")
    assert "1 file(s) explicitly deferred" in execute("check").stderr
    changed_policy = commit("Candidate changed deferral policy")
    assert "trusted rules" in execute("check", "--target", changed_policy, "--gate-base", trusted,
                                      expected=1).stderr
    (repo / "later.md").unlink()
    assert "Invalid, missing" in execute("check", expected=1).stdout
    defer.unlink()
    draft.write_text(("This content needs a real exception. " * 15 + "\n\n") * 30)
    (repo / ".claristructheight").write_text('"." = "Approved for fixture"\n')
    assert "recorded exception" in execute("check", "--json").stdout
    print("disk capture, pinned check, height, deferral and exact-SHA gate passed")
