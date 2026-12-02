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
        '[[fields]]\nname="code"\ntype="code"\nmultiple=true\n'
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
    (repo / ".claristructheight").unlink()
    draft.unlink()
    source = repo / "thing.py"
    source.write_text("class A:\n    def first(self):\n        return 1\n    def second(self):\n        return 2\n")
    (repo / "later.md").write_text("Deferred notes")
    defer.write_text("thing.py\nlater.md\n")
    header = 'title="Candidate"\n'
    knowledge.write_text(header)
    initial = commit("Researcher approved deferred files")
    execute("check")
    knowledge.write_text(header + 'code=["thing.py#symbol:A.first"]\n')
    partial = commit("Partial source coverage")
    work = execute("check", "--json")
    fixed = execute("check", "--target", partial, "--gate-base", initial, "--json")
    assert work.stdout == fixed.stdout
    assert "Deferred uncovered Python behavior" in fixed.stdout
    partial_source = json.loads(execute("read", "--target", partial, "--object", ".").stdout)
    assert "return 1" in partial_source["contents"][0]["source"]
    defer.write_text("later.md\n")
    premature = commit("Remove deferral before coverage")
    assert "Uncovered Python behavior" in execute("check", "--target", premature, "--gate-base", initial, expected=1).stdout
    defer.write_text("thing.py\nlater.md\n")
    knowledge.write_text(header + 'code=["thing.py#symbol:A.first","thing.py#symbol:A.second"]\narticle="later.md"\n')
    full = commit("Full coverage leaves obsolete deferrals")
    assert execute("check", "--target", full, "--gate-base", initial, expected=1).stdout.count("is completely covered") == 2
    defer.unlink()
    clean = commit("Remove all obsolete deferrals")
    execute("check", "--target", clean, "--gate-base", initial)
    (repo / "new.md").write_text("Unrelated")
    defer.write_text("new.md\n")
    replacement = commit("Replace deferred path")
    assert "trusted rules" in execute("check", "--target", replacement, "--gate-base", initial, expected=1).stderr
    defer.write_text("thing.py\nthing.py\n")
    duplicated = commit("Duplicate deferral")
    assert "Invalid deferred path" in execute("check", "--target", duplicated, "--gate-base", initial, expected=1).stderr
    defer.unlink()
    defer.symlink_to("thing.py")
    linked = commit("Replace list with symbolic link")
    assert "Invalid deferral list" in execute("check", "--target", linked, "--gate-base", initial, expected=1).stderr
    defer.unlink()
    defer.write_text("thing.py\n")
    knowledge.write_text(header + 'code=["thing.py#symbol:A.absent"]\n')
    assert "Unknown code range" in execute("check", expected=1).stdout
    knowledge.write_text(header + 'article="later.md"\n')
    (repo / "new.md").unlink()
    source.write_text("def !!!\n")
    output = execute("check", "--json", expected=2).stdout
    assert "syntax" in output and "completely covered" not in output
    print("disk capture, pinned check, height, deferral and exact-SHA gate passed")
