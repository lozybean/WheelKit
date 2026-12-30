<p align="center"><img src="assets/WheelKit.svg" width="96" alt="WheelKit 图标"></p>

# WheelKit

用鼠标滚轮控制滚动方向和距离，按住中键拖动切换桌面、打开调度中心或启动台。触控板沿用 macOS 的滚动方向。

**macOS 13+** · Apple Silicon 与 Intel · Rust · 原生 AppKit · Core Graphics

## 快速上手

1. 打开 DMG，把 `WheelKit.app` 拖入右侧「应用程序」，再从「应用程序」打开。安装镜像只显示这两个图标。已有 Swift 1.5.0 版且想比较性能时，先保留旧版，参看[独立性能对测](#独立性能对测)。
2. 点「去授权」，在「系统设置 → 隐私与安全性 → 辅助功能」中允许 WheelKit。回到窗口，确认状态为「已启用」。如果系统提示要重新打开应用，请按提示操作。
3. 在「鼠标设置」中调整滚动和手势。关闭窗口后仍在后台运行。菜单栏可暂停、继续、退出或重新打开设置。隐藏图标后，从「应用程序」再次打开 WheelKit 即可找回窗口。

登录自启使用系统登录项，开启后在登录时直接进入后台。暂停只对当前会话生效。

## 操作与默认设置

| 操作 | 行为 |
| --- | --- |
| 垂直滚轮 | 默认相对系统反转，固定每次 5 行，可调 1～8 行 |
| 关闭固定距离 | 保留系统加速和精细增量，可独立反转方向 |
| 横向滚动 | 保持横轴数据 |
| 触控板、连续和惯性滚动 | 原样通过 |
| 中键轻点 | 在松开时送出普通中键点击，保留修饰键和连击次数 |
| 中键左拖 / 右拖 | 切换到左侧 / 右侧桌面 |
| 中键上拖 | 打开调度中心 |
| 中键下拖 | 打开启动台，移除启动台的系统改用「应用程序」 |

沿主轴移动 24 点时触发手势，一次按住最多触发一次。切换桌面依赖系统的 Control + 左右方向键，需有相邻桌面。遇到无法切换的情况，请检查「键盘 → 键盘快捷键 → 调度中心」。需要按住中键平移画布时，可关闭中键手势。

### 方向诊断

在至少一项滚轮设置已启用时，进入「方向诊断」，点「采样 15 秒」。同向滚动几格，停两秒，再同向滚动。可提前结束。

- 上排是 WheelKit 收到的 Quartz 事件方向，下排是处理后的方向。开启反转时，两排应逐个相反。
- 若同向滚动时上排已经变向，可检查鼠标编码器、驱动或其他滚轮工具。诊断页会统计可能改写滚轮的过滤器，数量无法说明它们是否真的修改了事件。
- 诊断只在内存保留最近 16 个方向、总次数及变向次数。离开诊断页、关闭设置或暂停都会结束采样。

Quartz 的事件标记决定滚轮分类。高精度鼠标如果被驱动模拟为触控板，也会原样通过。驱动合并多格时，固定距离按收到的事件次数计算。诊断不会读取硬件原始 HID 数据。

## 在 Mac 上构建

使用 Rust 1.85 或更高版本、Cargo 和 Xcode 命令行工具，并按[签名与授权](#签名与授权)准备好签名身份。在项目根目录执行下面的命令，输出写入独立的 `dist/build.*/` 目录，不改动已安装的应用。

```sh
cargo test --locked
scripts/build.sh
```

生成 Apple Silicon 和 Intel 通用应用及 ZIP 包时，先安装两个 Rust 目标。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
scripts/build.sh universal
```

生成独立应用的拖拽安装镜像还需要 [dmgr](https://crates.io/crates/dmgr-cli)。该工具只在打包时使用。DMG 内只有应用、指向「应用程序」的链接和 Finder 的图标及布局资源。构建时不会编译对测工具。

```sh
cargo install --locked dmgr-cli --version 0.1.1
scripts/build.sh dmg
```

| 脚本 | 用途 |
| --- | --- |
| [build.sh](scripts/build.sh) | 编译、组装应用、签名并生成 ZIP，可选通用 DMG |
| [sign.sh](scripts/sign.sh) | 固定 2.0.1 的证书和签名要求，签署与校验后续版本 |
| [package-dmg.sh](scripts/package-dmg.sh) | 仅用已签名的应用制作 HFS+ / UDZO 安装镜像，按版本命名挂载卷并校验文件系统 |
| [package-signing.sh](scripts/package-signing.sh) | 从原始 2.0.1 r2 镜像生成独立的本机签名工具 ZIP |
| [compare.sh](scripts/compare.sh) | 在 Mac 上使用两份独立的应用测量 CPU、内存和系统事件延迟 |
| [package-comparison.sh](scripts/package-comparison.sh) | 将对测工具打包为可选的独立 ZIP |

### 签名与授权

**后续版本沿用 WheelKit 2.0.1 的签名身份。** 应用标识为 `local.wheelkit.mouse`。每次构建都会重新签署新二进制，核对每个架构的证书和 macOS 指定签名要求。应用内容变化时，代码哈希也会变化。

首次使用时按本机情况选择一种方式。

- 已安装用证书签名的 2.0.1 时，构建脚本会优先读取 `/Applications/WheelKit.app`。如需指定另一个 2.0.1 副本，执行 `scripts/sign.sh --pin "/路径/WheelKit.app"`。这个操作只读取和校验签名。
- 只有临时签名的 2.0.1 时，解压 `WheelKit-Sign-2.0.1.zip` 并双击「固定签名.command」。工具已带原始 r2 镜像，会用钥匙串中唯一的 `WheelKit Local Code Signing` 身份签署应用副本，保存签名基准，再签署 DMG 并挂载验签。输出在 `~/Downloads/WheelKit-2.0.1.*/WheelKit-2.0.1-signed.dmg`。不会覆盖原应用或更改钥匙串信任设置。
- 从 2.0.1 源码首次构建时也会在成功签名和验签后保存基准。其他版本无法自行建立新基准。

基准保存在当前用户的 `~/Library/Application Support/WheelKit/signing-2.0.1`，跨项目目录和版本生效。内容是钥匙串身份选择用的 SHA-1、证书 SHA-256 指纹与指定签名要求。私钥始终留在钥匙串中。证书缺失、指纹或签名要求变化时会停止，不能通过 `WHEELKIT_SIGN_IDENTITY` 更换证书或切换到临时签名。换机时需要原来的签名身份，并用已签名的 2.0.1 重新建立基准。

```sh
scripts/sign.sh --verify /Applications/WheelKit.app
```

以上命令只检查应用是否符合已保存的签名基准。所有校验都在构建或运行独立工具时完成，WheelKit 常驻时不访问签名记录。本地签名不含 Apple 公证，Gatekeeper 和辅助功能授权由 macOS 决定。

## 独立性能对测

Rust 2.0.1 沿用 Swift 1.5.0 的应用标识 `local.wheelkit.mouse` 和偏好键 `reverse`、`fixed`、`lines`、`gestures`、`showMenuBarIcon`。日常安装无需对测。下面两种方式任选其一，均需要保留 Swift 1.5.0。

**使用独立对测 ZIP**

1. 保留 `/Applications/WheelKit.app` 中的 Swift 1.5.0，挂载 Rust 2.0.1 的 DMG，先不要覆盖旧版。
2. 解压配套的 `WheelKit-Compare-1.5.0-2.0.1.zip`，双击「对比性能.command」。工具按文件校验配套版本，沿用同一套 2.0.1 签名规则签署下载目录中的测试副本，核对两种架构的签名要求。它不会修改已安装的应用和镜像，也不会导出私钥。
3. 允许 WheelKit 和运行工具的终端使用辅助功能。在约 3 分钟的测试期间请勿滚动鼠标或触控板。结果保存在 `~/Downloads/WheelKit-Compare.*/`，完成后会在 Finder 中显示报告。终端的辅助功能权限可在测试后撤销。

若应用路径不同，可以在解压目录下用环境变量 `WHEELKIT_SWIFT_APP` 与 `WHEELKIT_RUST_APP` 分别指定两个应用路径后执行 `bash ./对比性能.command`。

**从源码运行**

在 Mac 上使用两份已签名、已授权的应用。更换下面第二个路径为构建输出中的实际路径。此模式下脚本会校验 Rust 应用与本机签名基准一致，不更改签名，结果写入项目内的 `dist/compare.*/`。

```sh
scripts/compare.sh /Applications/WheelKit.app /path/to/build/WheelKit.app
```

另行构建对测 ZIP 时，先安装两个 Rust 目标，参数须指向制作 DMG 所用的同一份应用。

```sh
cargo build --release --locked --example compare --target aarch64-apple-darwin --target x86_64-apple-darwin
lipo -create target/{aarch64,x86_64}-apple-darwin/release/examples/compare -output dist/WheelKitBench
codesign --force --sign - --identifier local.wheelkit.compare --timestamp=none dist/WheelKitBench
scripts/package-comparison.sh /path/to/build/WheelKit.app dist/WheelKitBench
```

对测会临时退出已运行的旧版，结束后尝试恢复。发现其他滚轮过滤器、外部滚动干扰、事件异常或版本不匹配时会停止。结果包含 `对比报告.md`、`events.csv`、`resources.csv`、`测试环境.txt` 和 `运行日志.txt`。

### 如何解读数据

对测程序独立于主应用，轮流启动 Swift、Rust、Rust、Swift 四个完整进程。每轮启用反转、固定 5 行和手势。预热后先静置 15 秒，再以 60 Hz 发送 12 组各 20 次的短滚动，每组前停 600 ms。最后以 80 Hz 为目标发送 720 次连续滚动。每版计入 1,920 次事件。

| 指标 | 口径 |
| --- | --- |
| 空闲与滚动 CPU | 进程用户态与内核态 CPU 时间除以实际经过时间，单个逻辑核心为 100% |
| 内存 | 分阶段采样进程物理占用与 RSS，分别报告中位数，单位 MiB |
| 首格 P50 | 各组第一格的延迟中位数，每版 24 个样本 |
| 连续滚动 P50 / P95 | 取两轮连续滚动共 1,440 个样本，采用最近秩分位数 |

延迟从带标记的模拟滚轮事件进入 HID 监听点起算，直到通过会话末端监听。它包括系统调度和过滤器处理，不包含鼠标硬件、显示刷新或目标应用渲染。请结合分轮波动判断差异。

## 性能设计与测试

常驻时为单进程。输入线程阻塞等待事件，按需订阅滚轮和其他鼠标按键事件。暂停或关闭所有输入功能时释放监听和输入线程。触控板和惯性滚动在读取配置前就会放行。离散滚轮事件只需一次原子读取，原地修改纵轴。未开启诊断时无需锁、磁盘访问或界面刷新。诊断采样使用非阻塞锁，不等待界面线程。每次只看当前事件，固定行数时优先读取整行方向。没有持续轮询权限或常驻定时器。首次打开诊断页时才创建该页控件。改变滚动行数时只更新偏好、滚轮配置与数字显示。

| 命令 | 检查范围 |
| --- | --- |
| `cargo test --locked --release` | 规则和手势、10 万轮核心分配检查，Mac 上还会检查 Quartz 事件字段与掩码 |
| `python3 tests/signing.py` | 模拟钥匙串及 codesign，检查签名固定、换证拒绝和跨架构一致性 |
| `cargo test --locked --example compare` | 对测工作负载、统计与无效结果拒绝逻辑 |
| `cargo bench --locked --bench input` | 模拟事件下的 Rust 核心计算耗时，不含系统事件分发 |
| `cargo test --release --locked --bin wheelkit quartz_cost -- --ignored --nocapture` | 在 Mac 上直接读写内存中的 CGEvent，不向桌面发送输入 |
| `bash scripts/measure.sh` | 在 Mac 上分别测量当前 WheelKit 静置和持续滚动时的 CPU 与 RSS |

## 项目结构

- [src/lib.rs](src/lib.rs) 实现手势状态机、偏好与固定容量诊断记录。
- [src/scroll.rs](src/scroll.rs) 实现滚轮过滤、原子配置和分次采样。
- [src/macos/input.rs](src/macos/input.rs) 管理事件监听、点击补发和系统动作。
- [src/macos/mod.rs](src/macos/mod.rs) 管理生命周期、权限、偏好、菜单栏和登录项。
- [src/macos/panel.rs](src/macos/panel.rs) 实现原生设置与诊断窗口。
- [examples/compare](examples/compare) 包含独立对测程序、计时和报告逻辑。
- [assets](assets) 和 [packaging](packaging) 包含应用图标、应用信息和安装镜像背景。
- [tests](tests) 和 [benches](benches) 包含回归测试和性能基准。

主应用不监听键盘、不写入滚轮轨迹、不发送网络请求。独立对测工具只记录模拟事件和被测进程的统计数据，所有报告留在本机。请勿向仓库提交私钥、签名身份配置或个人测试结果。
