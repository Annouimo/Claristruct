#!/usr/bin/env python3
"""Make an isolated PIC review checkout. Never write to the input repository."""
import argparse
from pathlib import Path
import subprocess

BASE = "c4ff41a08a996b140e131190b313508b04611a46"
TARGET = "706ed1b2d616d074146ad3e925bb39bdb7388a3b"
PIC = "projects/1d-pic"


def git(path, *args):
    return subprocess.check_output(["git", "-C", path, *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    output = args.output.resolve()
    if output.exists() or output.is_relative_to(source):
        parser.error("use a new output directory outside the source checkout")
    for version in (BASE, TARGET):
        git(source, "cat-file", "-e", f"{version}^{{commit}}")
    subprocess.run(["git", "clone", "--no-local", "--no-checkout", str(source), str(output)], check=True)
    git(output, "fetch", "--no-tags", "origin", TARGET)
    git(output, "switch", "--detach", TARGET)
    (output / "claristruct.toml").write_text(
        f'title = "1D PIC · 无场匀速运动"\ndocuments = ["{PIC}/docs/free-drift.md", "{PIC}/DESIGN.md"]\n',
        encoding="utf-8",
    )
    root = output / PIC
    changes = {
        "src/pic1d/kernels/drift.py": [
            ("    x += v[:, 0] * dt", "    # @label position-update\n    x += v[:, 0] * dt"),
        ],
        "src/pic1d/domain/particles.py": [
            ("        if x.ndim != 1", "        # @begin validation\n        if x.ndim != 1"),
            ("\n        self.x = x", "\n        # @end validation\n        self.x = x"),
        ],
        "src/pic1d/analysis/result.py": [
            ("class Result:", "# @label result-interface\nclass Result:"),
        ],
    }
    for relative, edits in changes.items():
        file = root / relative
        text = file.read_text(encoding="utf-8")
        for before, after in edits:
            if text.count(before) != 1:
                raise ValueError(f"Unexpected source for {relative}: {before!r}")
            text = text.replace(before, after)
        file.write_text(text, encoding="utf-8")

    lecture = root / "docs/free-drift.md"
    text = lecture.read_text(encoding="utf-8")
    text = text.replace("x_new = x + vx * dt", r"$x_{\mathrm{new}} = x + v_x \Delta t$")
    text = text.replace("速度保持不变。", "速度保持不变。见[位置更新](../src/pic1d/kernels/drift.py#position-update)。")
    text = text.replace("再写入对象属性。", "再写入对象属性。见[输入校验](../src/pic1d/domain/particles.py#validation)。")
    text = text.replace("直接调用内核", "直接调用[位置更新内核](../src/pic1d/kernels/drift.py#position-update)")
    text = text.replace("等名称访问数组；", "等名称访问数组，见[结果接口](../src/pic1d/analysis/result.py#result-interface)；")
    text = text.replace("形状、权重及原地更新。", "形状、权重及原地更新。复核[形状与权重约束](../src/pic1d/domain/particles.py#validation)。")
    lecture.write_text(text, encoding="utf-8")
    git(output, "add", "--all")
    git(output, "-c", "user.name=Claristruct fixture", "-c", "user.email=fixture@example.invalid", "commit", "-m", "Add local Claristruct lecture references to fixed PIC snapshot")
    print(f"base={BASE}\noriginal={TARGET}\nadapted={git(output, 'rev-parse', 'HEAD')}")


if __name__ == "__main__":
    main()
