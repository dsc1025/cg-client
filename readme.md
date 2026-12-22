# cg-client

## 运行环境

- 运行平台以 Windows 10/11 x64 为例。准备可访问的游戏服务器、已获授权的游戏资源和支持中文的字体。
- 编译机使用支持 Rust 2024 Edition 的稳定版 Rust 和 Cargo。使用 Windows MSVC 工具链时，安装 Visual Studio Build Tools 的 C++ 桌面开发组件和 Windows SDK。
- 工作区包含 [cg-client](crates/client/) 和 [cg-core](crates/core/)。编译时保留 [Cargo.lock](Cargo.lock) 及本地依赖 `vendor/quad-snd/`。

## 编译

在项目根目录打开 PowerShell，确认工具链并构建发布版。

```powershell
rustc --version
cargo --version
cargo build --release --locked -p cg-client
```

默认产物为 `target/release/cg-client.exe`。配置好资源和服务器后，也可从项目根目录执行 `cargo run --locked -p cg-client` 运行调试版。

## 配置

客户端优先读取 `cg-client.exe` 同目录的 `client.toml`，该文件不存在时才查找当前工作目录中的同名文件。两份配置不会合并。资源、字体和传送数据的相对路径均以选中的配置文件所在目录为基准。

以下示例连接本机游戏服务器，资源目录 `CrossGate` 与客户端目录同级。

```toml
server = '127.0.0.1:19032'
resource_dir = '../CrossGate'
font_file = 'C:\Windows\Fonts\msyh.ttc'
window_width = 1280
window_height = 720
fullscreen = false
window_resizable = true
target_fps = 60

[audio]
music_volume = 50
effect_volume = 60
muted = false
```

- **服务器**　将 `server` 改为实际游戏服务器的地址和 TCP 端口。若配置了非空的 `[[servers]]` 列表，客户端使用列表中的 `name` 和 `address`，忽略单个 `server`。
- **资源与字体**　`resource_dir` 指向完整游戏资源根目录。若机器上没有示例字体，请修改 `font_file` 或省略该项以使用自动查找。
- **传送数据**　`warp_file` 可选。仓库配置指向相邻的服务端源码目录。独立部署时，若已将配套文件放到客户端目录，可在 `[audio]` 前设置 `warp_file = 'warp.txt'`，否则移除该项。
- **配置校验**　窗口宽高须为正数，帧率范围为 1～1000，音量范围为 0～100。未知字段或格式错误会导致整份配置回退到默认值，启动前请核对连接目标。

## 部署

将发布版程序和配置放在同一目录。以下布局与上面的相对路径一致。

```text
CG/
├── CrossGate/           游戏资源
└── cg-client/
    ├── cg-client.exe
    ├── client.toml
    ├── client-ui.toml   可选，界面布局
    ├── warp.txt         可选，需与 warp_file 一致
    └── logs/            运行日志
```

在客户端目录启动程序。使用快捷方式时，将“起始位置”设为该目录。`client-ui.toml` 和 `logs/` 均相对工作目录读写，运行账号需有写入权限。

```powershell
Set-Location C:\CG\cg-client
.\cg-client.exe
```

启动后核对选服地址、中文显示和地图资源。升级前退出客户端，保留本机配置及界面布局，替换程序并按需更新配套资源。

## 许可证与授权范围 / License and scope

Copyright (c) 2026 dsc1025

本项目采用 [MIT + NO CLAUDE License（MITNC-1.0）](LICENSE)。授权仅涵盖 dsc1025 有权许可的以下原创内容。

- `crates/client/` 中的 Rust 客户端代码
- `crates/core/` 中的 Rust 核心库代码
- 本项目的自研工具及原创文档

遵守许可证条款的个人和企业可使用、修改、分发和销售上述内容。第 2 节定义的排除方（包括 Anthropic）不获得授权。再分发时须保留规定的声明，衍生作品也须遵守第 2 节。

以下内容无论位于哪个目录，均不在本授权范围内。

- 原版游戏客户端及其资源和数据，包括地图、图像、动画、调色板、音频和字体
- 第三方代码及依赖，包括 `vendor/` 下的 `macroquad` 和 `quad-snd`
- 权属未明确的逆向重建内容

第三方内容遵循各自的许可条款。本协议不授予原版游戏资源的使用或再分发权。

### English

[MITNC-1.0](LICENSE) covers only the original Rust client code in `crates/client/`, the original Rust core library code in `crates/core/`, and original project tools and documentation that dsc1025 has the right to license.

Commercial use, modification, redistribution, and sale are permitted under the license terms. Section 2 excludes Anthropic and the other parties defined there. Redistributors must retain the required notices. Section 2 also applies to derivative works.

The following exclusions apply regardless of file location.

- The original game client, assets, and data, including maps, graphics, animations, palettes, audio, and fonts
- Third-party code and dependencies, including `macroquad` and `quad-snd` under `vendor/`
- Reverse-engineered material with unresolved rights

Third-party materials remain subject to their respective licenses. This license grants no rights to use or redistribute the original game assets.
