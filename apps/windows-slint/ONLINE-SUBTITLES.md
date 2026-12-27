# Windows 在线字幕

播放开始后进入「字幕 → 轨道」，选源后回车或点击搜索。滚动查看候选，点击一行即可加载、展开文件列表或进入下载页。重新搜索可回到首层。临时字幕不回写服务器。晚于换集完成的下载将被丢弃。

默认搜索使用剧名、Emby 原名和文件名中识别出的片名，最多三个。编辑搜索框后以输入为准，可用竖线分隔，例如 `示例剧集 02|예시드라마|Example Series`。优先显示相符季集，仍需核对版本和语言。搜索仅向所选字幕服务提交关键词，不提交视频链接或 Emby 账号。

| 来源 | 使用方法 |
| --- | --- |
| 迅雷字幕库 | 直接选文件加载。 |
| SubHD | 点击一行，打开 WebView2 下载窗口。在官网完成下载和必要的验证，窗口完成下载后会自动关闭并加载。支持 SRT、ASS、SSA、VTT 和 ZIP、RAR、7z。多集包优先匹配当前集数和简中标记，未匹配时可手动导入。 |
| Subtitle Cat | 先选版本，再选语言。原站偶尔返回无关首页，未匹配时可打开网页核对。 |
| Subvault | 英语剧名加 S01E02，点击剧名展开英文字幕。未指定季集时默认第一季第一集。 |
| AJATT | 日语字幕。使用罗马字片名和集数。先选篇章，再选文件。 |
| Assrt | 在 https://assrt.net/user/token 获取个人 API Token，填入面板的密码框。仅保存在当前播放窗口内存。先选版本，再选其中的字幕文件。每个播放器进程每分钟最多请求五次，其他设备共享额度时仍可能限流。 |

## Windows 构建

在 apps/windows-slint 下使用 Rust MSVC、.NET 8 SDK 或更高版本。运行时需要 .NET 8 Windows Desktop 或更高版本以及 Edge WebView2 Runtime。将当前版本 lpcore.dll 和 libmpv-2.dll 放在播放器旁边。

```powershell
cargo rustc --release --locked --bin linplayer-win -- -C codegen-units=16 -C opt-level=2
dotnet publish SubHDView/SubHDView.csproj -c Release --self-contained false -o target/release/SubHDView
cargo test --locked --example check_subtitles
cargo run --locked --example check_subtitles
```

最后一条为联网测试。打包时包含 SubHDView 子目录，不要包含 userdata。网页下载限 32 MiB，单个字幕限 5 MiB。解压时只将选中的字幕流写入固定临时文件，不使用压缩包路径。
### 迅雷字幕库的剧集匹配

播放 Emby 剧集时，保留搜索框中的剧名并点击搜索即可。播放器会自动结合季集号、原名和视频文件名提取的别名检索。明确写有其他季或集的结果会被过滤，同版简中字幕优先。没有明确匹配时，无法确定季集的候选会标注“季集待核对”。不同剪辑版本仍可能需要调整时间轴。

### 语种筛选

搜索后可按语种筛选，切换时无需再次联网。简中和繁中包含对应的双语结果，日语、英语和韩语用于筛选单语字幕。双语依据来源标签或文件名识别，未识别的语种归入其他。需要展开的结果可先在全部中打开，再筛选具体文件。迅雷同名文件优先采用标注时长接近视频的版本。来源标注可能有误，请以实际播放为准。
