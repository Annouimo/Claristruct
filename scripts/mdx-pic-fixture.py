"""Create a local MDX acceptance checkout from the existing pinned PIC fixture."""
import pathlib
import subprocess
import sys

source, destination = sys.argv[1:]
subprocess.run([sys.executable, str(pathlib.Path(__file__).with_name("pic-fixture.py")),
                source, destination], check=True)
root = pathlib.Path(destination).resolve()
lab = root / "projects/1d-pic"
topic = lab / "topics/position"
shared = lab / "topics/shared"
topic.mkdir(parents=True)
shared.mkdir()
(topic / "index.mdx").write_text("""---
title: 粒子位置与离散网格
---

import Diagram from './Diagram.astro'
import { label } from '../shared/data.mjs'

export const dimension = '1D'

# 粒子位置与离散网格

这是研究设计示意。网格和电荷沉积尚未实现。自由漂移的实际位置更新见[源码](../../src/pic1d/kernels/drift.py#position-update)。

**{dimension}** 粒子在自由漂移中满足 $x_{n+1}=x_n+v_x\\Delta t$。

<Diagram name={label}>
  <strong>离散网格示意</strong>
</Diagram>

<details>
  <summary>推导边界</summary>
  <p>粒子位置不等于网格电荷密度。</p>
</details>

| 对象 | 当前状态 |
| --- | --- |
| 自由漂移 | 已实现 |
| 电荷沉积 | 研究设计 |
""", encoding="utf-8")
(topic / "Diagram.astro").write_text("""---
import image from '../shared/grid.svg'
const { name } = Astro.props
---
<figure>
  <img src={image.src} alt="网格示意图" />
  <figcaption>{name} · <slot /></figcaption>
  <button type="button" data-toggle>显示坐标</button>
  <output hidden>示意坐标：x = 1</output>
</figure>
<script>
  for (const button of document.querySelectorAll('[data-toggle]')) {
    button.addEventListener('click', () => {
      const output = button.parentElement.querySelector('output')
      output.hidden = !output.hidden
    })
  }
</script>
""", encoding="utf-8")
(shared / "grid.svg").write_text("""<svg xmlns="http://www.w3.org/2000/svg" width="240" height="64" viewBox="0 0 240 64"><path d="M10 32h220 M60 14v36 M120 14v36 M180 14v36" stroke="#1b365d"/><circle cx="105" cy="32" r="5" fill="#1b365d"/></svg>""", encoding="utf-8")
(shared / "data.mjs").write_text("export const label = '基准网格';\n", encoding="utf-8")
config = root / "claristruct.toml"
config.write_text(config.read_text().replace("documents = [", 'documents = ["projects/1d-pic/topics/position/index.mdx", '), encoding="utf-8")

def commit(message):
    subprocess.run(["git", "-C", root, "add", "--all"], check=True)
    subprocess.run(["git", "-C", root, "-c", "user.name=Claristruct",
                    "-c", "user.email=fixture@example.invalid", "commit", "-qm", message], check=True)

commit("Add an illustrative MDX knowledge topic")
(shared / "data.mjs").write_text("export const label = '目标网格';\n", encoding="utf-8")
commit("Update only the shared component input")
