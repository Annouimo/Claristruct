"""Add only acceptance metadata and an illustrative interactive entry to isolated Git checkouts."""
import json
import pathlib
import subprocess
import sys

mode, source, destination = sys.argv[1:]
root = pathlib.Path(destination).resolve()
if root.exists():
    raise SystemExit("Choose a new destination directory")
source = pathlib.Path(source).resolve()


def git(path, *args):
    return subprocess.check_output(["git", "-C", path, *args], text=True).strip()


def write(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


def field(value):
    # JSON string/array syntax here is also valid TOML.
    return json.dumps(value, ensure_ascii=False)


def commit(message):
    git(root, "add", "--all")
    git(root, "-c", "user.name=Claristruct Fixture", "-c",
        "user.email=fixture@example.invalid", "commit", "-qm", message)
    return git(root, "rev-parse", "HEAD")


schema = """[[fields]]
name = "name"
type = "title"
required = true

[[fields]]
name = "summary"
type = "interface"

[[fields]]
name = "uses"
type = "import"
multiple = true

[[fields]]
name = "lessons"
type = "document"
multiple = true

[[fields]]
name = "experiment"
type = "interactive"
label = "交互说明"

[[fields]]
name = "assets"
type = "resource"
multiple = true

[[fields]]
name = "evidence"
type = "record"
label = "实现与验证"
fields = [
  { name = "claim", type = "text" },
  { name = "implementation", type = "code", multiple = true },
  { name = "verification", type = "code", multiple = true },
]

[[fields]]
name = "after"
type = "next"
"""


def pic_config():
    workspace = root / "projects/1d-pic"
    write(workspace / "claristruct.toml", '''title = "1D PIC · 自由漂移"

[external.numpy]
title = "NumPy"
scope = "数值数组"

[external.pytest]
title = "pytest"
scope = "项目测试运行器"

[external.knowledge]
title = "知识与方法"
scope = "此夹具记录组织与验证原则的适用范围"
source = "https://github.com/Annouimo/knowledge"

''' + schema)
    root_code = [path for path in git(root, "ls-files", "projects/1d-pic").splitlines()
                 if path.endswith(".py") and not any(f"/src/pic1d/{kind}/" in path for kind in ("domain", "kernels"))]
    tests = [path.removeprefix("projects/1d-pic/") for path in root_code if "/tests/" in path]
    implementation = [path.removeprefix("projects/1d-pic/") for path in root_code if "/tests/" not in path]
    resources = [path for path in ('.gitignore', 'pyproject.toml', 'uv.lock') if (workspace / path).is_file()]
    lessons = [path for path in ('docs/free-drift.md', 'DESIGN.md', 'README.md') if (workspace / path).is_file()]
    write(workspace / "knowledge.toml", f'''name = "自由漂移研究"
summary = "阅读现有自由漂移讲义、实现与测试。"
uses = ["src/pic1d/domain", "src/pic1d/kernels", "external:numpy", "external:pytest", "external:knowledge"]
lessons = {field(lessons)}
assets = {field(resources)}
experiment = "reading-example.mdx"

[evidence]
claim = "入口、配置、记录、结果和现有测试共同说明工作流。"
implementation = {field(implementation)}
verification = {field(tests)}
''')
    write(workspace / "src/pic1d/domain/knowledge.toml", '''name = "粒子状态"
summary = "粒子容器维护位置、速度和权重，并调用位置更新内核。"
uses = ["/src/pic1d/kernels", "external:numpy"]
after = "../kernels"

[evidence]
implementation = ["__init__.py", "particles.py"]
''')
    write(workspace / "src/pic1d/kernels/knowledge.toml", '''name = "位置更新"
summary = "自由漂移按速度和时间步长更新位置。"
uses = ["external:numpy"]

[evidence]
implementation = ["__init__.py", "drift.py#symbol:drift"]
''')
    write(workspace / "reading-example.mdx", '''# 位置更新的阅读示意

下式是自由漂移的解析位置更新。此示意不运行 PIC 模型。

$$x_{n+1}=x_n+v_x\\Delta t$$

<details>
  <summary>查看工作区说明</summary>
  <p>实际实现和测试保留在原项目文件中。</p>
</details>
''')
    write(workspace / ".claristructignore", "__pycache__/\n.pytest_cache/\n.venv/\n")


if mode == "pic":
    base = "c4ff41a08a996b140e131190b313508b04611a46"
    target = "706ed1b2d616d074146ad3e925bb39bdb7388a3b"
    subprocess.run(["git", "init", "-q", str(root)], check=True)
    git(root, "fetch", "-q", str(source), base, target)
    pairs = []
    for revision in (base, target):
        git(root, "switch", "-q", "--detach", revision)
        pic_config()
        # The baseline predates the Result API. Keep metadata limited to files it has.
        pairs.append(commit("Describe existing PIC snapshot for workspace acceptance"))
    print(json.dumps({"base": pairs[0], "target": pairs[1], "project": str(root / "projects/1d-pic")}))
elif mode == "principles":
    revision = "e05f3a9a4093ee245d0cf2aca881f74387ccd2ad"
    subprocess.run(["git", "clone", "-q", "--no-checkout", str(source), str(root)], check=True)
    git(root, "switch", "-q", "--detach", revision)
    write(root / "claristruct.toml", 'title = "知识与方法"\n\n' + schema)
    write(root / "knowledge.toml", '''name = "知识与方法"
summary = "工作区索引。主题正文保留原文件。"
lessons = ["README.md", "产品与实践.md", "人与 AI 的协作.md", "复杂度与架构设计.md", "学习与研究.md"]
''')
    write(root / "topics/ownership/knowledge.toml", '''name = "知识组织与维护"
summary = "明确归属、作用域和唯一权威来源。"
lessons = ["/知识组织与维护.md"]
after = "../verification"
''')
    write(root / "topics/verification/knowledge.toml", '''name = "规格与验证"
summary = "从实际检验出发，明确证据和信任边界。"
lessons = ["/规格与验证.md"]
''')
    print(json.dumps({"base": revision, "target": commit("Add workspace descriptors around original principles"), "project": str(root)}))
else:
    raise SystemExit("Use pic or principles")
