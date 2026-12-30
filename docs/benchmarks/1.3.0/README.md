# 棠剪 1.3.0 验收索引

2026 年 12 月 30 日 · Ubuntu 26.04 amd64

[工作报告](../../../output/review/1.3.0/README.md)　·　[八段样片与界面演示](../../../output/review/1.3.0/index.html)　·　[安装包清单](../../../release/SHA256SUMS)　·　[复测环境与构建方法](../../原生版构建与复测.md)

本版以两个安装包和三个组件的 SHA-256 识别构建。源码、解包桌面与断网客机在本版发布验收时共执行 105 步。每步的名字、耗时和退出码见相应 JSON 中的 `steps`。一部分步骤内含多项断言，另一些步骤使用不同入口重复相同的业务场景。

## 离线核验

在项目根目录执行下列命令。核验器使用 Python、dpkg-deb、FFmpeg 和 ffprobe，在临时目录复核媒体。请保持 Python 断言开启。

```bash
python3 -B tests/native/verify_release.py
(cd release && sha256sum -c SHA256SUMS)
sha256sum --quiet -c docs/benchmarks/1.3.0/files.sha256
```

[本版清单](files.sha256)覆盖验收数据、样片、复测脚本和报告。[独立重建](rebuild.json)单列 144 个构建输入。[发行文件](packages.json)含安装包、二进制、体积与标识。重建用了空目录、重新安装的前端依赖和全新 Cargo 目标目录，复用本机工具链和锁定的离线资源。所得五个发行文件与验收版本逐字节相同。验证器核对数据、文件和关键媒体，复跑回归需另行执行下方命令。

[清理后独立重建](clean-build.json)记录当前的 144 项构建输入。相比原始记录，变更仅涉及 npm 测试命令和模型构建缓存路径。两次空目录重建的五个发行文件逐字节一致。下表中的旧版对照结果是发布时的记录，复核这些数据无需历史安装包。

## 结果定位

| 想复核的内容 | 记录和判断方法 |
| --- | --- |
| 源码、故障注入、旧版对照 | [47 步](source.json)。`counts` 记录 Rust、编辑器、预览、对话及历史测试数。`checks` 下的 `review`、`review_quality`、`transcript`、`exchange`、`quickcut`、`previews` 对应六组新业务测试。 |
| 桌面与解包版 | [52 步](installed.json)。按 `source-` 和 `installed-` 找到同一组检查。两万条含评论的素材、项目成员和历史筛选在 `catalog_pages`，七种帧率在 `frame_step`。另含五组新界面操作。 |
| 旧有桌面功能 | [源码操作](source-ui.jsonl) · [解包版操作](installed-ui.jsonl) · [源码倍速](source-rates.jsonl) · [解包版倍速](installed-rates.jsonl) · [60 次换速](installed-switches.jsonl) · [源码多窗口](source-lifetime.jsonl) · [解包版多窗口](installed-lifetime.jsonl)。 |
| 安装、升级、恢复 | [客机 6 步](ubuntu.json)。三次建盘、三次断网启动，初始状态依次为干净系统、0.10.0 和 1.0.1。每次均查 X11 与 Wayland、模型、卸载和重装。[旧版升级](upgrades.jsonl)另核对 1.0.0 的个人模型与 1.0.1 原工作区中的审片和交付。 |
| 黑场、音画与故障 | [合成对照](quality.jsonl) · [音画同步](timeline.jsonl) · [分段](splits.jsonl) · [可见性](visibility.jsonl) · [协议与确认](fault-decisions.jsonl) · [旧批准失效](fault-story.jsonl) · [中断与冲突](fault-crash.jsonl)。质检构造样片的预期范围见 [review_quality.py](../../../tests/native/review_quality.py)。 |
| 交付与互通 | [十条原片](delivery.jsonl) · [遮挡与选句](../../../output/acceptance/1.3.0/clips/samples.json) · [逐轨与渲染](interchange.json) · [可移动交接示例](../../../output/acceptance/1.3.0/剪辑交接示例.zip)。本例 Kdenlive 25.12.3 导入 OTIO 会丢失 4 处入点。直接打开配套工程、另存重开、异地解压三次图形界面渲染均为 130 帧，成片字节一致。 |
| 模型与可编辑样例 | [本机模型六轮](local-runs.jsonl) · [汇总](local-agent.json) · [桌面审批](trial/desktop.json) · [《沿途》](journey.json) · [导入版工程](<../../../output/acceptance/1.3.0/沿途 · 可编辑工程.zip>)。本机对话用 Qwen3-1.7B，另行准备。《沿途》用模拟对话、实际图文与语音推理，保留原始转写和校订结果。 |
| 人工核验 | [图文与转写](boards.jsonl) · [评审包摘要](forms.json) · [交互复测](forms.jsonl)。[五组匿名审片](../../../output/acceptance/1.3.0/匿名审片.zip)比较 0.10.0 和 1.3.0。[二十组标注](../../../output/acceptance/1.3.0/分镜标注.zip)采集独立判断。表单测试未产生真人意见。向评审者只提供相应 ZIP，保留版本对应表供收卷后核对。 |
| 报告和性能 | [离线播放与下载检查](viewer.json)记录页面与四页简报摘要，含 8 段视频、7 张截图、15 份下载文件和 5 种宽度。[交替计时](paired.jsonl)逐轮列出编码器、渲染路径、成片和耗时，末行给出中位数。 |

### 起播与试剪

[起播汇总](startup/summary.json)来自两个完整版，按旧、新、新、旧的顺序，分四组各播放三次。每版每种环境有六次记录，合计 48 次。均在私有 Xvfb 和无实体设备的音频服务中运行。等到首帧显示并静置约 350 毫秒后点击播放。连续画面取读屏时连续三次递增的非零帧号中第一帧的时间，另记媒体时钟首次超过 50 毫秒的时刻。数据里的 `native` 表示使用棠剪桌面，`version` 区分两个版本。

- [空闲 PulseAudio](startup/idle.jsonl) · [另有静音流的 PulseAudio](startup/active.jsonl) · [PipeWire](startup/pipewire.jsonl) 三组均不接入监听，以免接收程序改变输出环境。
- [活跃 PulseAudio 加监听](startup/monitor.jsonl)仅连接私有的 `tang.monitor` 虚拟输出。测试片 6 秒，25 fps，每整秒开始有一个约 25 毫秒的测试音。记录收到脉冲时的时间和采样位置，只保留数字。该时间含录制缓冲，与硬件声学延迟不同。
- [试剪表复测](trials.json)校验[试剪记录](../../../output/review/1.3.0/试剪记录.html)的下载样本、计时、缺项与零值、手工编辑、备份恢复和五种宽度。[核验器](../../../tests/native/verify_update.py)还会分别解码表内的 150 帧和六声测试音，对照起播样本与交付的文件摘要。真人结果为零。

## 重跑与解释

先按[开发说明](../../原生版构建与复测.md)准备构建、回归及客机环境。完整套件会构建程序，在隔离桌面、临时工作区和一次性虚拟机中操作。结果请另存，保留原验收目录。

```bash
export TANG_PACKAGES_DIR="$PWD/release"
export TANG_RESULTS=$(mktemp -d "$PWD/.build/native/retest.XXXXXX")
npm run test:all
```


当前测试只运行 1.3.0。旧版对比和跨版本安装过程无法在此目录重新执行。工作区格式兼容性由[导入测试](../../../tests/native/upgrade.py)单独验证。
