<img src="docs/assets/logo.svg" width="88" height="88" alt="Seltrans logo" />

# Seltrans

**让每一次英文阅读，都成为一次英语学习。**

简体中文 | [English](README.en.md)

Seltrans 是一款面向 Linux 桌面的 AI 英文阅读与学习助手，专为需要经常阅读英文技术文档、GitHub 讨论、书籍、论文和文章的中文用户设计。

在正在使用的应用中选中单词、句子或段落，按下 `Alt+Q`，即可理解原文、发现值得学习的词汇和表达，并将它们连同真实阅读语境一起收藏。不必离开正在阅读的内容，也不必专门安排一次英语学习。

**阅读 → 理解 → 发现 → 收藏 → 记忆**

> 当前目标平台：Fedora / GNOME / Wayland · 英文 → 简体中文 · 需自行配置 OpenAI 兼容 API。

![段落模式：原文高亮、翻译与阅读分析](docs/assets/screenshots/passage-mode.webp)

[快速开始](#快速开始) · [功能介绍](#功能介绍) · [隐私与数据](#隐私与数据) · [开发计划](#开发计划) · [反馈与参与](#反馈与参与)

## 为什么开发 Seltrans？

很多程序员并非完全读不懂英文，只是在阅读技术文档时，总会遇到几个不熟悉的单词、特殊的技术用法，或者明明每个单词都认识，却不理解整句话的表达。

传统翻译工具解决的是这一次的理解问题。但下一次遇到相同的单词或表达，可能仍然需要重新翻译。

Seltrans 希望在解决当下阅读障碍的同时，让每一次查阅都能成为长期英语能力积累的一部分。**翻译是入口，阅读能力的提升才是目标。**

- **在原来的地方阅读。** 对支持 Wayland primary selection 的浏览器、PDF 阅读器、编辑器、终端等应用，使用同一个桌面快捷键。
- **结合语境理解英语。** 不止告诉你词汇的常见释义，还解释它在当前段落中的具体含义和用法。
- **从真实阅读中积累。** 挑选自己真正需要的词汇、短语和句型，并保存当初遇见它们的语境。

## 快速开始

### 1. 安装

#### 方式一：安装预编译 Fedora RPM（推荐，Fedora 44 `x86_64`）

可直接通过 DNF 安装 [GitHub Releases](https://github.com/yushun1990/seltrans/releases/latest) 中的预编译 RPM 包（会自动拉取 `wl-clipboard`、`gtk4`、`libadwaita` 等运行时依赖，以及推荐的密钥环与朗读依赖 `libsecret`、`pipewire-utils`、`espeak-ng`）：

```bash
sudo dnf install https://github.com/yushun1990/seltrans/releases/download/v0.1.4/seltrans-0.1.4-1.fc44.x86_64.rpm
```

Releases 页面同时提供便携二进制包 `seltrans-0.1.4-x86_64-unknown-linux-gnu.tar.gz` 与校验文件 `SHA256SUMS`（需 `glibc >= 2.39`、`gtk4`、`libadwaita`、`wl-clipboard`）。

#### 方式二：从源码构建或本地打包 RPM（其他 Fedora 版本 / 架构）

在 Fedora 中安装构建依赖，克隆仓库并本地构建安装 RPM：

```bash
sudo dnf install git rust cargo gcc gtk4-devel libadwaita-devel wl-clipboard pipewire-utils espeak-ng pkgconf-pkg-config rpm-build desktop-file-utils python3

git clone https://github.com/yushun1990/seltrans.git
cd seltrans
./scripts/build-rpm.sh
sudo dnf install ./target/rpm/RPMS/$(uname -m)/seltrans-*.rpm
```

也可以仅从源码编译二进制，不安装 RPM：

```bash
cargo build --release --locked
```

构建后会生成 `target/release/seltrans` 和 `target/release/seltrans-trigger` 两个程序。

### 2. 配置 AI 服务

Seltrans 通过兼容 OpenAI Chat Completions API 的服务进行翻译和语言分析。用户需要自行提供服务地址、模型和凭据，服务商可能产生 API 使用费用。

#### 图形化向导配置（推荐）

从 GNOME 应用列表打开 **Seltrans**，或在终端执行：

```bash
seltrans settings
```

在 **「AI 服务设置」** 页面中：

1. 选择服务商预设（内置 **DeepSeek**、**OpenAI**、**硅基流动**、**通义千问**、**本地 Ollama**，也支持自定义兼容地址）；
2. 粘贴你的 **API Key**（将加密存入系统密钥环 **GNOME Keyring**，绝不以明文写入配置文件）；
3. 点击 **「测试连接」** 验证模型与密钥连通性，再点击 **「保存并启用」** —— 程序会自动创建 `~/.config/seltrans/config.toml`，并在当前常驻进程中立即生效，后续无论是桌面图标启动还是登录自启动都能直接读取密钥。

#### 手动配置文件与环境变量（可选）

如果你偏好命令行配置，也可以手动创建 `~/.config/seltrans/config.toml`（可参考 `/usr/share/doc/seltrans/config.example.toml` 或仓库中的 [docs/config.example.toml](docs/config.example.toml)）：

```toml
provider = "openai-compatible"

[providers.openai-compatible]
base_url = "https://api.deepseek.com/v1"
model = "deepseek-chat"
api_key_env = "DEEPSEEK_API_KEY"
timeout_secs = 60
```

当系统密钥环中未保存密钥时，常驻进程会回退读取 `api_key_env` 指定的环境变量（切勿将明文密钥直接写入 `config.toml`）：

```bash
read -rs -p 'API key: ' DEEPSEEK_API_KEY; echo
export DEEPSEEK_API_KEY
seltrans
```

直接运行 `seltrans` 时窗口默认保持隐藏，阅读期间请保持常驻进程运行；也可随时在窗口内按 `Ctrl+,` 修改服务配置。

### 3. 配置 GNOME 全局快捷键

打开 GNOME **设置 → 键盘 → 查看与自定义快捷键 → 自定义快捷键**，添加以下配置：

| 配置项 | 内容 |
| --- | --- |
| 名称 | Seltrans |
| 命令 | `/usr/bin/seltrans-trigger` |
| 快捷键 | `Alt+Q` |

从源码构建的用户请使用 `target/release/seltrans-trigger` 的绝对路径。如快捷键冲突，请先处理冲突。

现在，在浏览器中选中一段英文，按下 `Alt+Q`，尝试收藏一个值得学习的词汇，再按 `Esc` 继续阅读。

### 4. 可选：登录时自动启动

若通过 RPM 安装：

```bash
python3 /usr/share/seltrans/install-autostart.py
```

若从源码仓库或便携二进制包运行，可在对应目录执行 `python3 scripts/install-autostart.py`。如果通过自己的启动脚本提供 API Key，可传入 `--launcher /absolute/path/to/launcher`，确保图形会话登录时常驻进程能够获得凭据。使用 `--disable` 可取消自动启动。

更多说明见 [桌面配置及排查指南](docs/M1.md) 和 [服务配置示例](docs/config.example.toml)。如果调用失败，请检查常驻进程是否已启动、选中文本的应用是否支持 primary selection，以及 API 凭据和模型是否有效。

## 功能介绍

### 1. 段落翻译：先理解，再学习

选中句子或段落后，Seltrans 会保留英文原文，给出自然的中文翻译，并在原文中用蓝色标记重点词汇、琥珀色标记表达与用法。继续向下阅读语言笔记时，原文和译文可以折叠为紧凑的顶部栏，腾出更多阅读空间。

点击原文旁的 **朗读** 即可听整段英文。想只听一句，先在原文中选中这句话，再点 **朗读**。点击 **停止** 可随时中断，原文折叠后也能用顶部的喇叭按钮控制。单词本展开「阅读语境」后同样可以朗读。

句子朗读在本机完成，无需等待翻译。安装 [Kokoro 本地语音](docs/KOKORO.md) 后，原文和阅读语境优先使用美式女声 `af_heart`。常驻程序启动时会预加载本地模型。已有 Kokoro 的用户可按[加速说明](docs/KOKORO.md#faster-playback-on-an-existing-installation)安装 ONNX Runtime，缩短首次朗读的等待时间。选中段落并按下快捷键后，Kokoro 会在本地提前合成开头，点击后才播放。近期朗读的片段只在内存中保留，便于重播，隐藏窗口时清除。未安装时使用已配置的 Piper 或 `espeak-ng`。悬停在朗读按钮上可以查看当前引擎。

### 2. 重点词汇：只解释值得关注的词

不是把段落里的每一个单词机械地列出来，而是挑选相对较难、少见、具有技术含义或语境特殊的词汇。

例如，`checkpoints` 在发现协议中指需要进行授权验证的节点，`scalable` 强调能够适应规模增长的能力。词汇卡片提供语境释义、可用的原形、英式 DJ 音标与美式音标，并支持朗读和收藏。

![折叠原文与译文后查看重点词汇及语境释义](docs/assets/screenshots/vocabulary.webp)

### 3. 表达与用法：认识单词，不等于读懂句子

真正影响阅读理解的，往往不只是生词，还有短语动词、习语、固定搭配、句型，以及技术语境下的特殊用法。

例如 `meet these challenges` 表示“应对这些挑战”，而不是字面上的“遇见挑战”；`with authorization checkpoints` 则应结合发现流程中的授权验证来理解。

Seltrans 的分析原则是：**词汇精选，表达尽量完整。** 尽量发现值得学习的语言现象，同时避免机械堆砌和牵强解释。

![表达与用法列表中对 meet these challenges 等搭配的解释](docs/assets/screenshots/expressions.webp)

### 4. 单词查询：轻量的词典式体验

只选中一个单词时，Seltrans 会自动进入单词模式，无需手动切换。提供按词性组织的常见中文释义、可用的英式 DJ 音标与美式音标、美音朗读和一键收藏。

音标离线查询。**英 DJ** 来自 [Britfone](https://github.com/JoseLlarena/Britfone) 英式词表，**美** 来自 ipa-dict / CMUdict。段落中若只有原形的英式读音，会标注「英 DJ · 原形」。单词本按词条标题查询，已有收藏无需重新保存。

朗读优先使用美式词典录音并进行本地缓存，必要时回退到本地 Piper（已安装时）或 eSpeak NG。

![单词模式：音标、朗读及常见释义](docs/assets/screenshots/word-mode.webp)

### 5. 个人单词本：积累来自真实阅读的知识

这里收藏的不只是单词，还包括短语动词、习语、搭配、表达和句型。重复收藏同一词条会去重，并保留不同的阅读语境。单词本支持搜索、分类筛选、朗读、删除与撤销，还可展开阅读语境。

所有学习条目都保存在本地 SQLite 数据库中，无需注册 Seltrans 账号。当你重新查看某条记录时，可以回到当初的阅读语境，知道自己为什么收藏它。

![个人单词本：词条释义、搜索与阅读语境](docs/assets/screenshots/notebook.webp)

## 键盘快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Alt+Q` | 分析当前选中文本（GNOME 全局快捷键） |
| `Ctrl+C` | 复制选中文本，或在未选中文本时复制译文 / 释义 |
| `Ctrl+S` | 在单词模式收藏 / 取消收藏当前单词 |
| `Ctrl+B` | 打开 / 关闭单词本 |
| `Ctrl+,` | 打开 / 关闭 AI 服务设置 |
| `Ctrl+F` | 搜索单词本 |
| `Ctrl+R` | 重试当前请求 |
| `Esc` | 返回阅读页面或隐藏窗口 |
| `Ctrl+Q` | 退出常驻程序 |

## 隐私与数据

Seltrans 不监控剪贴板，不会因为选中文本发生变化而自动翻译。只有主动触发快捷键才会读取选区；选中的文本会发送给你配置的 AI 服务，远程服务可能按照其自身政策处理或保留这些文本。朗读单词或短语时可能按需获取词典音频。原文和阅读语境朗读只使用本地语音合成。请勿将机密文本发送给不可信的服务。

| 默认路径 | 用途 |
| --- | --- |
| `~/.config/seltrans/config.toml` | 服务配置（自动创建；仅记录地址、模型与备用环境变量名，不记录明文密钥） |
| 系统密钥环（GNOME Keyring） | 加密保存通过图形向导配置的 API Key |
| `~/.local/share/seltrans/vocabulary.db` | 本地学习条目与阅读语境 |
| `~/.cache/seltrans/audio/` | 发音录音缓存 |
| `$XDG_RUNTIME_DIR/seltrans/` | 私有 IPC socket 和锁 |

配置、数据和缓存路径遵循对应的 XDG 环境变量。本地单词本不意味着 AI 翻译完全离线；语言分析仍需要能够访问已配置的服务。

## 为 Linux 桌面而设计

Seltrans 使用 Rust、GTK4 和 libadwaita 开发。轻量触发程序在窗口获得焦点之前捕获 Wayland primary selection，通过本地 Unix socket 将选中文本发送给常驻程序。后续查阅复用同一个结果窗口，避免每次查阅都重新初始化 GUI。

```text
选中文本 → Alt+Q → seltrans-trigger → 本地 IPC → 常驻窗口
                                                  ├─ 单词查询
                                                  ├─ 段落分析
                                                  └─ 本地单词本
```

全局快捷键交由 GNOME 管理，不引入额外的全局快捷键守护进程。技术细节见 [架构设计](docs/ARCHITECTURE.md) 和 [常驻交互 ADR](docs/adr/0001-resident-shortcut-model.md)。

## 开发计划

目前已经实现了从英文阅读、翻译分析到本地收藏的主要流程。项目仍处于早期开发阶段，Fedora 桌面验收与发行打包验证仍需完善。

后续重点：

- 改善首次使用配置体验，并推进 Fedora COPR 仓库分发与升级支持。
- 引入 FSRS 间隔重复算法，复习从真实阅读中收藏的单词和表达。
- 建立个人词汇难度模型，使系统逐渐了解用户掌握了哪些词汇，减少不必要的解释，并识别真正值得关注的内容。
- 持续完善发音体验、桌面兼容性与响应速度。

个人难度模型与间隔复习尚未实现。暂不承诺其他桌面环境、更多语言对、OCR、浏览器插件或云同步支持。

完整计划见 [Roadmap](docs/ROADMAP.md) 和 [产品需求](docs/PRODUCT.md)。

## 反馈与参与

如果你是一名经常阅读英文技术资料的 Linux 用户，欢迎把 Seltrans 用在真实的日常阅读中。告诉我们哪些功能帮到了你，哪些操作打断了阅读，哪些词汇或表达值得补充，哪些解释又显得多余。

[提交问题或建议](https://github.com/yushun1990/seltrans/issues)。如需反馈故障，请尽量提供 Fedora 版本、桌面环境 / 会话类型、安装方式和复现步骤，并注意隐去 API Key、私人阅读内容等敏感信息。

如果 Seltrans 对你的阅读和英语学习有所帮助，欢迎给项目一个 Star。

## 开源许可

本项目源码采用 [MIT License](LICENSE) 开源；发行包内置的英美音标词表（`Britfone`、`ipa-dict` / `CMUdict`）及第三方依赖许可说明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
