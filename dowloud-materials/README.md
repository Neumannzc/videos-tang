# 视频下载器

在本目录运行 `./启动.sh` 打开下载器。服务运行时可直接访问[下载页](http://127.0.0.1:18766/)。

1. 粘贴一条作品页链接或含单条链接的分享文本。B 站也可直接填 BV 号、`BV114h96GEyq:2` 等分 P 编号。抖音支持精选页的 `modal_id`。
2. 点击「选择文件夹」或输入绝对路径，支持 `~/Videos`。缺少的目录会自动创建。默认保存到本项目的 `下载/`，网页会记住上次填写的目录。
3. 点击「开始下载」。可关闭网页，保持服务运行即可。完成后点击「打开文件夹」。重复提交同一作品会检查目标目录已有文件，换目录可以另存。

如果希望 B 站视频也有素材库的封面和评论，粘贴带 BV 号的完整链接，勾选「加入 B 站素材库」并选择或填写分类。此时按日期和分类保存到 `../bilibili-materials/视频/`，刷新素材库即可查看。普通文件夹下载不改素材库。

## 在聊天或终端中使用

把作品链接和保存目录一起发给助手即可。命令行无需启动网页服务，以下命令在本目录执行。

```bash
./下载.sh 'https://www.bilibili.com/video/BV114h96GEyq/?p=1' -o "$HOME/Videos/素材"
./下载.sh 'https://www.douyin.com/jingxuan?modal_id=7705625910497594662' -o "$HOME/Videos/素材"
```

每次处理一个作品，链接用引号包住。省略 `-o` 使用本项目的 `下载/`。B 站默认最高 1080p，命令行可用 `--height 720` 限制高度。输出为逐行 JSON，最后一行的 `status` 为 `done`、`existing` 或 `error`，成功时 `path` 给出实际文件位置。下载会在目标目录内暂存，完成合并及 ffprobe 校验后才交付文件。

## 平台和限制

参照本机 SoParse 0.5.0 的站点清单，支持识别 B 站、抖音、快手、小红书、微博、TikTok、Instagram、X / Twitter、Facebook、Reddit、Pinterest、Tumblr、YouTube、Vimeo 和 SoundCloud，另接入西瓜视频。SoundCloud 保存音频。

使用本机 yt-dlp、FFmpeg 和公开分享页解析，不调用 SoParse 的插件专用接口，不读取浏览器登录信息。请仅保存有权下载的公开作品。站点登录、验证、地区限制、短链失效和网页改版可能导致失败。请优先使用单个作品详情页。实测下载通过的平台为 B 站、抖音，其余平台用示例链接或模拟页面做了离线测试。

## 运行环境

独立虚拟环境位于 `.venv/`。本机已安装依赖。如需重建，在本目录执行以下命令。

```bash
uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python -r requirements.txt
.venv/bin/python -m unittest
```

需要 FFmpeg 和 ffprobe。YouTube 解析可使用 Node.js。网页依赖上级 `shared/` 的共用资源，系统选目录与打开目录使用 Zenity 和 xdg-open。只在选择 B 站分类入库时需要 B 站素材库的 Python 环境。服务只监听 127.0.0.1，下载完成后可在启动终端按 Ctrl+C 停止服务。
