# Louvre UI · 两次 AI 试用

这是一次小样本试用的原始代码。两个任务由同一位编程助手按顺序完成，未连接网络，未读取框架仓库。第二项沿用第一项的上下文。第一次检查前已保存初稿，之后没有修改源码。

## 自己试一次

[试题和记录表](evaluate.txt)按两次试用整理，未附实现。用空目录和新会话进行测试，只向助手提供相应题目与所需文档。先保存它的初稿，再按下文复查结果。

[历史上手文档](quickstart-v0.4.0.txt)是第一次试用时读取的完整文件。它保留了当时的命令和链接，链接指向的在线内容会更新。第二项用到的 Skill 也会随站点更新，包内没有存档旧版 Skill。

助手对从开始做题到首次打包的用时估计分别为 25 秒和 36 秒，含读文档和写代码。CLI 已经安装。后续的交互回放未计入用时。不同的模型、环境和任务可能有不同表现。

## 如何复查

需要桌面 CLI。原试用在 macOS 上使用 Louvre UI v0.4.0，解压并将 CLI 加入 PATH 后，在本文件所在目录逐条运行。新版可把命令名替换为 `louvre`。

```sh
louvre-ui check tickets/main.luau
louvre-ui inspect tickets/main.luau --json
louvre-ui build tickets/main.luau
louvre-ui run tickets/main.luau
```

关闭窗口后，运行第二项。

```sh
louvre-ui check reader
louvre-ui inspect reader --json
louvre-ui build reader
louvre-ui run reader
```

## A · 票价计算器

单文件。票价每张 15 元，至少 1 张。两个按钮加减票数，到下限禁用减号。可勾选导览，每单加 6 元。总价实时更新。

- 初始总价 15 元，减号禁用。
- 加一张，总价 30 元，减号可用。
- 勾选导览变为 36 元。减一张变为 21 元，减号再次禁用。取消勾选回到 15 元。

首次编写只提供当时的 llms-quickstart.txt（3,728 字节）。随后用 CLI 做初始校验、检查和打包。

## B · 自动翻页阅读器

用 louvre.toml 组织多文件项目。子组件有独立页码和开始、暂停按钮。每秒翻一页。运行时卸载组件需取消定时器，重新打开时保留页码并处于暂停状态。

- 初始第 1 页，暂停禁用。开始翻页，到第 2 页按暂停。页码保持不变，开始按钮恢复可用。
- 再开始，到下一页时直接卸载。重新打开应保留最后的页码，且暂停按钮禁用。

另提供当时的本地 Skill。助手查阅 SKILL.md 和 references 下的 guides/project、guides/lifecycle、guides/async、modules、components/button、modules/timer、reference/cli、reference/api 八篇 Markdown，部分仅检索相关段落。

## 重放交互

压缩包附带当时的事件和断言。请使用 v0.6.0 或更新版本的 CLI 执行 `inspect --replay`。v0.4.0 和 v0.5.0 请按上方步骤手动操作。在包含本文件的目录中执行以下命令。

```sh
louvre inspect tickets/main.luau --replay tickets-events.json --json
louvre inspect reader --replay reader-events.json --json
```

断言使用了这两份初稿的节点 ID。如果自行修改了节点顺序，先用 `inspect --json` 确认 ID。

## 结果与边界

初稿均通过 v0.4.0 的 check、inspect 和 build。随后另用开发环境的运行时回放了 12 步和 13 步事件与断言，包括按钮状态、总价、翻页和重新挂载。初始检查本身不验证后续点击。没有测量桌面像素还原、其他模型成功率或跨平台兼容性。在线文档会继续更新，今天下载的资料可能与试用时有差异。
