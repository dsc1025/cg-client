# CG-CLIENT 居家接续交接

## 到家后发给 Codex

> 请读 handoff.md 和当前 AGENTS.md，自动只读比对开发环境、Skills 和项目进度。一次列出差异与补齐方案，等我确认后仅执行获准项，再自动复核。不要编译、启动、测试或部署项目。

交接时本文件未提交，请确保家中能读取它和自有游戏资源。公共 Rust Skills 由 Codex 在用户确认后从固定版本下载，无需手动复制技能目录或凭据。

## Codex 自动交接流程

### 第一阶段 · 只读比对

由 Codex 在家中仓库根目录完成。用户无需逐项勾选。只查询本地文件及已安装工具，不联网、不写入、不触发自动安装、不切换分支。缺少某项时继续检查其余部分。

1. **项目进度**　原机 main 和本地 origin/main 同为 `3c97fdf9d0377972a1a2dac0ca56b17797920110`，创建本文件前工作区干净。用 `git --no-optional-locks status -sb`、`git rev-parse HEAD` 和提交记录比对。基线对象存在时，用 `git merge-base --is-ancestor 3c97fdf HEAD` 和反向检查区分领先、落后与分叉。比较源码、配置和项目技能相对基线的差异，单列未提交改动。基线缺失时报告历史待核实。核对文末 M6 功能入口及验收状态，保留更新进度，不因进度.md 过时而重复开发。
2. **Skills**　核对仓库内 cg-client-rust 和会话发现状态。按下文运行只读检查，列出缺失、内容差异及本地策略差异。先报告拟下载的固定版本和拟写入路径，等待用户确认。
3. **工具链**　用 Get-Command、rustup toolchain list、rustup override list 和已装组件、目标查询，比对下表。仅对本地已安装的版本查询 rustc -vV、cargo -Vv、rustfmt 和 Clippy 版本。用 vswhere、VC 默认版本文件、cl.exe 与 link.exe 文件属性、Windows Kits 目录核对原生工具。核对 PATH、RUST_LOG、Cargo 配置和工具链覆盖，不输出凭据。
4. **依赖与资源**　读取 Cargo.toml、Cargo.lock 和本地缓存，按包名、版本、checksum 比较。区分缓存缺失和校验失败。用 Get-FileHash 核对锁文件、字体、warp.txt 和 cg.exe。按下文的加载顺序检查配置、资源路径及服务地址。不能从单个文件推断全部资源一致。
5. **等待确认**　一次列出编号差异表，包含原机基线、家中实值、影响、拟执行命令、来源、写入路径和风险。另列一致项摘要与无法验证项。无差异即停止，否则询问用户批准哪些编号，等明确答复后再操作。

### 第二阶段 · 按批准范围补齐并复核

- 只执行本次获准的编号。项目落后时经授权获取指定来源，确认分支、工作区与历史安全后仅快进到批准的提交。分叉、冲突或可能覆盖本地修改时暂停该项。不要删除额外技能、强制重置或回退较新进度。
- 按下文从公共仓库补齐获准技能，自有资源使用用户提供的副本。优先并行安装指定工具链，按锁文件获取依赖。缺少原始文件、指定版本不可用或需要额外权限时报告，不擅自替换版本。用户批准前不执行下方安装及下载命令。
- 自动重做第一阶段检查，报告已补齐、仍有差异、未授权和无法验证的项目。若技能需要重启 Codex 才能发现，重启前标为待验证。仅在已核实范围内确认一致。到此停止，编译、运行、测试和部署仍由用户负责。

## 技能一致性

### 来源与版本

- 项目技能 `.agents/skills/cg-client-rust/` 随项目 Git 同步，保留仓库的 `allow_implicit_invocation: true`。Rust 工作先读 rust-router，再按需读取 coding-guidelines 和相关模块。
- 公共源 [actionbook/rust-skills](https://github.com/actionbook/rust-skills/tree/5c40d3ad785193231b7d0dbfb8e1eb447e5edd94/skills)，固定提交 `5c40d3ad785193231b7d0dbfb8e1eb447e5edd94`。使用[固定版本 ZIP 下载地址](https://github.com/actionbook/rust-skills/archive/5c40d3ad785193231b7d0dbfb8e1eb447e5edd94.zip)，不跟随 main 或 latest。
- 原机已核对上游 38 个目录、116 个文件，另有 33 个本地策略文件。目录清单即下方指纹表。安装位置为当前用户的 `~/.codex/skills/<模块名>/`。空目录 cg-server-rust-standards 不属于本项目。

### 第一阶段只读检查

Codex 在 PowerShell 中运行以下代码。每行指纹覆盖模块内所有文件的相对路径和内容，包括本地策略。预期输出 38 行，缺行或无输出均不能视为一致，读取失败标记待核实。其他项目的技能不参与比较。

```powershell
$root = Join-Path $HOME '.codex/skills'
function Get-CgSkillFingerprint($dir) {
    $rows = @(Get-ChildItem -LiteralPath $dir -File -Recurse -Force -ErrorAction Stop | ForEach-Object {
        $path = $_.FullName.Substring($dir.Length + 1).Replace('\','/')
        "$path $((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256 -ErrorAction Stop).Hash)"
    })
    $bytes = [Text.Encoding]::UTF8.GetBytes((($rows | Sort-Object -Culture en-US) -join "`n"))
    $sha = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($sha.ComputeHash($bytes)).Replace('-','') }
    finally { $sha.Dispose() }
}
$baseline = @'
coding-guidelines 767CDC498B127C10F60386279EC844434A6092BAF8D3B6B91A49DC9EA68F4979
domain-cli 84109A2208B3F9853E5F03AF53B4AD39BAEF1A6F76AD127336AE8856DAC9B72C
domain-cloud-native BAA2AC22B4A6D1C1C174390629207D6CD48C65185A46A3E06B54F2AD4F94B1B4
domain-embedded EA0CD12E4F748BA342A750CB24F397E76A85A208ACE63C30A89A766AC60ED872
domain-fintech 245145B027384330F0F7632A0C101EFA6309CC4B05C3021DDE6F4CFF9979D4EC
domain-iot 2AF42F890DB4C61C92F9C7CEC0266D6723AE854158A889D00424B28C0BF0AA86
domain-ml CB36845060284F0C8CFDD04EBB5C80CE2CF727B71135D8A49CF043D94EBE5489
domain-web EB5BC39407B57E37C27FA24542249CE99236364001BEAEEBC7966B70AF7FF139
m01-ownership B2368F2368DC2EE9582BF06B4327C0E8F69BAEE9BF85ECDA05550C38B84F176A
m02-resource 71A4747FF438BF9F2D27B0CF263D4FFB848ACA24F37C3AFB8FC8185F1CBB7047
m03-mutability 9817785F228503DC01F4875A0F62F7A73BC5423121A2A471CB8C3FC43B296921
m04-zero-cost 0FBD032C9493E67223978F0FFC613A42A4E6CA3BFCFD18DAAB7DEA9884CE657B
m05-type-driven 0284829EC32CA403600431A3B46C17D316B29E91DD82788BCFACA29EB47B1AA3
m06-error-handling 6792DAF858E8E05F69B4FE74980FAC1A2186DE7AE7933C089E332B59EE69CDCC
m07-concurrency 417CAD9E46EA2EF6A76223FAD520CF487B623D7C6AA99DDE079ADD3597BB83B5
m09-domain 4FE8DCF05E48153D0302F2D037D1BCDC52C9C2A59F98823D95527EEFF2449B9E
m10-performance C1538E1BD5C1175095908F29DE59C539B39639CF3F1C7625C88F4FF8A8627E72
m11-ecosystem 4B9B0C454BE14931D36B1D3AEC51451F4B1A69771342CD2861521040E4B9C63C
m12-lifecycle E34D3D1589F5700C1FA391E52B46960FFC5597BDD7E510504C4B3FD9720238F6
m13-domain-error 7C574E0F55611EF171E9F76D1E3CB35165C1A55C9E8A3A8594C1BB2AF5F972A5
m14-mental-model A9C4049ADEC6F59F36FBA76ED01BC983D87B72F68256FD8AF15EA93798D7C42D
m15-anti-pattern 91D253E5E40E43C1029516CC8C3820BA14834B4D80B4E997E6E580F4BA6AE7E0
rust-call-graph 0DEF675506FF7F59149CB027C3BFE669984EEB4C3A917D6D52CB1A3835411EB4
rust-code-navigator C316BC06C8663E1B0C76EE8B164403834B584291A497CF84D98CD9E15C77E7D2
rust-daily 5F1130269CD995E73298E2553D5E808E9B57A82D3157153706A22DB5D3502D04
rust-deps-visualizer 0B05E52488862A2806D0D4361CB7B71E5377C7A756FB251BB95E08C3EE4BE593
rust-learner E72431001814E8F185E22B0DC3BC191B71DEEEE719454FCD4C62300FE3DE8439
rust-refactor-helper 5060420F7EF55C4A94B4B0E336351F0D2C550B971CBC0667F452C30D5BB3C607
rust-router 7FD8D52AD78786B9AF38FA3BAF6552875E1B9ACC5C00B65066A775F8760FD660
rust-skill-creator 39C1AB2DEEF584DAEC1D5E75ABAC807431A920832D07D888CD6C6EAB06F3926A
rust-symbol-analyzer A60A6025C809E66076D6D2F60D7D2B96092621A24DAA00AD66ED6BE0A46AD8F1
rust-trait-explorer 81BE4AED36A7B2AECBD57BDFBA4C9C3B1A2D7C0C83B6560987E59695C51CDA22
unsafe-checker B21467E38193B2C5536AEA267EEE89C5DE7112BDF1E447264522C67784D50AD5
core-actionbook 4848FF590FA5157F032A82BBCC9819096E06126F07E1C41F49F4D5BC0641C0D9
core-agent-browser 9D9D3C198EE0B1ED67F221AFC9689F9534B280D9D063C1DC19B417C26F6769D0
core-dynamic-skills 07A5F1EA47B289FD9553A70B2B778D127D7B9F8E9B5EAE46B679274798B49989
core-fix-skill-docs 528A3B277D43D3948C6E859E0D0C9E2D9362E979668F265A8C5BC5EC47BA1375
meta-cognition-parallel 149EA6B43C83F0C33FE04857965961446B4A92CEA09DF30C38E28D49723B50D7
'@ -split '\r?\n'
foreach ($entry in $baseline) {
    $name, $expected = $entry -split ' ', 2
    $dir = Join-Path $root $name
    if (!(Test-Path -LiteralPath $dir -PathType Container)) { "$name 缺失"; continue }
    try {
        $actual = Get-CgSkillFingerprint $dir
        if ($actual -ne $expected) { "$name 差异 $actual" } else { "$name 一致" }
    } catch { "$name 待核实 $($_.Exception.Message)" }
}
```

### 第二阶段获批后由 Codex 补齐

1. 仅在用户批准下载后将固定 ZIP 下载到独立临时目录，解压后只取归档顶层目录下的 skills。不要运行归档内脚本。若仅缺本地策略，可按批准范围直接补齐，无需下载。
2. 对清单中除 `core-actionbook`、`core-agent-browser`、`core-dynamic-skills`、`core-fix-skill-docs`、`meta-cognition-parallel` 以外的 33 个模块，在暂存目录中补上 `agents/openai.yaml`。其余五个模块保持上游原样。配置使用 UTF-8 无 BOM、LF 换行，末尾一个换行，内容如下。

```yaml
policy:
  allow_implicit_invocation: false
```

3. 策略文件 SHA-256 为 `A1499D95ABD8447558C535FE5554ADCC3C9B988A0A39264A6283D430EFFE1E94`。将上方检查代码中的 $root 临时指向暂存的 skills 目录，核对目标模块指纹。校验失败时停止该模块，不安装。
4. 将通过核验且获准的缺失模块或文件按原相对路径补到用户技能目录。若有同名内容冲突，先列出具体差异，未经明确授权不得覆盖，不删除额外文件。恢复 $root 为用户技能目录并重跑检查，报告 38 个模块的匹配数、差异与发现状态。

## Rust 开发环境与依赖复现

以下为原机查询和文件检查所得基线，供 Codex 自动比对。

### 编译环境

| 项目 | 本机记录 |
|---|---|
| 系统 | Windows 11 Professional x64，10.0.26200 |
| Visual Studio | Community 2026，18.13.12514.329，安装目录 C:\Program Files\Microsoft Visual Studio\18\Community |
| 原生工具 | 安装“使用 C++ 的桌面开发”中的 MSVC x64/x86 工具及 Windows SDK。默认工具集 14.52.37025，Hostx64/x64 下 cl.exe 19.52.37032.0、link.exe 14.52.37032.0。另装有 14.44.35207、14.16.27023，未发现项目要求这两个旧版本。|
| Windows SDK | Windows Kits 10 的 Lib 目录为 10.0.26100.0。客户端使用 Kernel32、Psapi、Advapi32 等系统库。普通 PowerShell 未从 PATH 找到 cl、link，可在 VS 的 x64 Native Tools 命令行核对。未跟踪实际构建所选链接器。|
| rustup | 1.29.3 (edbc831ce 2026-11-02)，默认 stable-x86_64-pc-windows-msvc，无目录覆盖，仅安装 x86_64-pc-windows-msvc 目标 |
| rustc | 1.100.1 (20ddd0171 2026-11-25)，LLVM 23.1.5 |
| Cargo | 1.100.1 (3acc79c0c 2026-11-05)，libgit2 1.9.6，libcurl 8.21.0-DEV，Schannel |
| 已安装组件 | cargo、rustc、rust-std、rust-docs、rustfmt 1.11.0-stable、clippy 0.1.100，均为上述 MSVC 主机。cargo install --list 为空。|
| 环境 | PATH 包含 %USERPROFILE%\.cargo\bin，rustup 位于 %USERPROFILE%\.rustup。当前终端 RUST_LOG=warn，未见其他 Rust/Cargo 环境覆盖。用户目录、仓库及其祖先目录未发现 .cargo/config 或 config.toml。|

### 获批后的工具链和依赖命令

仅供 Codex 在第二阶段按批准范围选用。先核对锁文件。安装和 fetch 均可能联网，已有组件无需重复安装。不要执行 cargo update。

```powershell
rustup -V
rustup show
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile default
$tc = '1.100.1-x86_64-pc-windows-msvc'
rustup component list --installed --toolchain $tc
rustup target list --installed --toolchain $tc
rustc "+$tc" -vV
cargo "+$tc" -Vv
Get-FileHash Cargo.lock -Algorithm SHA256
cargo "+$tc" fetch --locked
cargo "+$tc" tree --locked -p cg-client --target x86_64-pc-windows-msvc
```

### 用户自行编译和启动

下列命令不属于自动恢复。用户另行执行时在同一终端沿用上面的 $tc，按需设置 `$env:RUST_LOG = 'warn'`。

```powershell
cargo "+$tc" build --locked -p cg-client
cargo "+$tc" run --locked -p cg-client
# 发布构建按需执行
cargo "+$tc" build --release --locked -p cg-client
```

### Cargo 依赖基线

根 Cargo.toml 使用 edition 2024、resolver 3。工作区 cg-client 0.1.0（默认成员）通过 ../core 引用 cg-core 0.1.0，后者无外部依赖。包版本与 Git 业务提交版本分别维护。

- 直接依赖为 chrono 0.4.46（关闭默认特性，启用 clock）、hound 3.5.1、log 0.4.35（serde）、fontdue 0.9.5、macroquad 0.4.16、serde 1.0.230（derive）、toml 0.9.12+spec-1.1.0。
- 非 wasm32 另用 quad-snd 0.2.8，wasm32 启用 macroquad/audio。当前 Windows 环境未安装 wasm 目标。仓库虽有 vendor/macroquad 和 vendor/quad-snd，但当前清单和锁文件选用 crates.io 版本。不要改成本地补丁。
- Cargo.lock 已跟踪，原机 LF 文件 SHA-256 为 `CBA6ACEF28FB42AB0C1DD834A7619840EE92DB96306C190A95B1125723A62F51`。若不同，先检查 Git 提交和行尾。完整依赖关系、来源及包校验值以同一提交的锁文件为准。
- 共 94 个包，含 2 个工作区成员和 92 个 crates.io 包。原机缓存中 64 个 .crate 的 SHA-256 与锁文件一致，28 个未找到缓存，未发现已检查包校验失败。清单含其他平台的条件依赖。家中首次同步需准备联网获取缺失包或另备完整离线源，不能只复制 vendor 或 target。

完整外部包清单（含传递及条件依赖，按 Cargo.lock 顺序逐列配对阅读）：

```text
adler2 2.0.1                                  allocator-api2 0.2.22
android_system_properties 0.1.7               audir-sles 0.1.0
audrey 0.3.0                                  autocfg 1.5.2
bitflags 1.3.2                                bumpalo 3.20.4
bytemuck 1.25.2                               byteorder 1.5.1
cc 1.14.0                                     cfg-if 1.0.5
chrono 0.4.46                                 color_quant 1.1.0
core-foundation-sys 0.8.7                     core_maths 0.1.1
crc32fast 1.5.6                               dasp_frame 0.11.0
dasp_sample 0.11.0                            equivalent 1.0.3
fdeflate 0.3.7                                find-msvc-tools 0.1.18
flate2 1.1.11                                 foldhash 0.1.5
fontdue 0.9.5                                 futures-core 0.3.34
futures-task 0.3.34                           futures-util 0.3.34
glam 0.27.0                                   hashbrown 0.15.5
hashbrown 0.17.2                              hound 3.5.1
iana-time-zone 0.1.65                         iana-time-zone-haiku 0.1.2
image 0.24.9                                  indexmap 2.15.0
js-sys 0.3.107                                lewton 0.9.4
libc 0.2.191                                  libm 0.2.16
log 0.4.35                                    macroquad 0.4.16
macroquad_macro 0.1.8                         malloc_buf 0.0.6
maybe-uninit 2.0.0                            miniquad 0.4.11
miniz_oxide 0.8.9                             miniz_oxide 0.9.1
ndk-sys 0.2.2                                 num-traits 0.2.19
objc-rs 0.2.8                                 ogg 0.7.1
pin-project-lite 0.2.19                       png 0.17.16
proc-macro2 1.0.107                           quad-alsa-sys 0.3.2
quad-rand 0.2.3                               quad-snd 0.2.8
quote 1.0.47                                  rustversion 1.0.23
serde 1.0.230                                 serde_core 1.0.230
serde_derive 1.0.230                          serde_spanned 1.1.3
shlex 2.0.1                                   simd-adler32 0.3.10
slab 0.4.12                                   smallvec 0.6.14
syn 2.0.119                                   syn 3.0.10
toml 0.9.12+spec-1.1.0                        toml_datetime 0.7.5+spec-1.1.0
toml_parser 1.1.7+spec-1.1.0                  toml_writer 1.2.0+spec-1.1.0
ttf-parser 0.25.1                             unicode-ident 1.0.27
wasm-bindgen 0.2.130                          wasm-bindgen-macro 0.2.130
wasm-bindgen-macro-support 0.2.130            wasm-bindgen-shared 0.2.130
winapi 0.3.9                                  winapi-i686-pc-windows-gnu 0.4.0
winapi-x86_64-pc-windows-gnu 0.4.0            windows-core 0.62.2
windows-implement 0.60.2                      windows-interface 0.59.3
windows-link 0.2.1                            windows-result 0.4.1
windows-strings 0.5.1                         winnow 0.7.15
winnow 1.0.5                                  zlib-rs 0.6.9
```

### 运行资源与配置

- Git 已跟踪 client.toml、client-ui.toml。程序优先读取 exe 同目录的 client.toml，否则读取当前工作目录的 client.toml。相对路径以实际配置文件所在目录解析。原机 target/debug 与 target/release 下未发现覆盖配置。建议从仓库根目录启动。
- 保持 cg-client、CrossGate、cg-server 为同级目录。另行同步自己已有的 CrossGate 游戏资源（包括 bin、data、map、音频等），以及 cg-server/data/warp.txt。无需复制旧客户端日志、账号凭据或本机 target。资源根为 ../CrossGate，传送配置为 ../cg-server/data/warp.txt。
- 字体 C:\Windows\Fonts\msyh.ttc。家中核对微软雅黑是否已安装。窗口 1280×720、可调整、非全屏、60 FPS、show_stats=true、log_level=INFO。音乐音量 30、音效 60、未静音，标题与世界 BGM 为 217 和 200。
- 当前服务端 127.0.0.1:19032 指向运行客户端的那台电脑。在家需确认本机是否有服务或另行指定可访问地址。未验证连接。
- 原机 SHA-256 对照，仅覆盖下列文件，不代表全量游戏资源已一致。

```text
msyh.ttc   D79C55E68B1131EEA0CC1C47BE4F572D964F28C682E143DB2AD09C1E4CB07A3F
warp.txt   A92C8FEBA997B2DF9DAEB60EDC7301601B23F8DEEF4B5E3E3ED79FE515BB491D
cg.exe     04F3DCFDC79EB2F9B91BF780651934680295CF47B3435EF246CF5BAE466098A6
```

## M6 实际进度

以当前源码、Git 和用户实测为准。进度.md 仍写下一步 M5、M6 待开发，未同步近期开发。最近业务提交为 `2643a6d 0.12.3 背包物品合并`，之前为 `fad2e4c 0.11.1 宠物散步`。不要自动管理版本号。

- 人物状态、统一确认加点、前后排、称号、技能、背包、人物装备（V）、宠物状态与装备、图鉴已有实现。用户已确认散步不跳帧，其他玩家可见。其余功能勿一概标记验收通过。
- 下表功能已写入客户端，尚无本轮编译和联测结论。路径相对 crates/client/src/scene/。

| 项目 | 实现及复测重点 |
|---|---|
| M6.6 宠物换位 | pets.rs，Ukuy。拖到空位和互换，检查选中、装备、出战及散步。单击已选宠物切换状态，拖动不能误触。 |
| M6.7 技能排序 | skills.rs 的 Noeb 交换人物技能显示顺序，pets.rs 的 HJQp 交换宠物实际技能栏。复测跨页、空栏、战斗选择和重登保存。 |
| M6.8 拆分与合并 | bag.rs，普通拖动整组，Shift 拖到空格拆分，拖到同 ID 已鉴定可堆叠物品指定数量合并。yi 的第三参数为数量。测试取消、数量边界、格位更新、部分合并和总数守恒。 |
| M6.9 宠物技能详情 | pets.rs 和 world/battle.rs，OBee 提供说明、MP 和栏位。核对概况与技能页悬停、MP 不足和战斗技能。 |

**优先核对 M6.8 满堆行为。** 旧版 cg.exe 的 0x4EC400 分支仅对空目标打开数量窗口，指定数量合并为客户端扩展。上次检查 cg-server/src/item_pool.c 的 cg_item_pool_move_backpack 时，任一组已满可能触发整组交换，目标空间不足则可能只合并一部分。背包回包没有堆叠上限，客户端已提示风险。先由用户用低价值道具复测，再与服务端项目核对，不自行改服务端。

## 暂缓与工作边界

- NPC 业务等 CG-SERVER 完成后再联调。人物技能学习、遗忘及宠物 Techshop / TechshopEX 不算验收完成。messages.rs 与 messages/techshop.rs 已接入 BZ 24–26、42–44 和 xD，从 0 开始提交索引。待核对 sequence、扩展限制字段、空栏、扣费、覆盖和重登保存。
- 原机路径为 C:\Work\CG\cg-client，旧版参考为同级 CrossGate\cg.exe，服务端源码为同级 cg-server。家中路径可不同，先确认资源存在。
- 用户负责编译、运行、测试、部署和服务端操作。仅按授权修改源码，保留现有改动、编码和换行。未经明确要求不改文档、不加调试代码、不操作数据库或远端。修改后静态复查，简报文件、风险和手测项。
