# TrayDock

把常用文件夹固定到 Windows 11 任务栏，悬停或单击图标就能打开多级菜单。支持竖向/横向任务栏、拖动排序、23 款彩色图标、自定义图片、类 macOS 图标波浪放大动画和 Win11 原生 Acrylic 真毛玻璃背景。灵感来自 [SystemTrayMenu](https://github.com/Hofknecht/SystemTrayMenu)。

[下载 Windows x64 单文件版 (v2.1)](https://github.com/cyx1874cyx/TrayDock/releases/latest) · [反馈问题](https://github.com/cyx1874cyx/TrayDock/issues)

![文件夹管理示例](docs/settings.png)

## v2.0 原生性能架构

v2.0 将常驻的任务栏收纳条（Dock）、悬浮二级菜单（Flyout）与 Windows Shell 底座全面重构为 **纯 Rust + Win32 + Direct2D/DirectWrite 原生单进程**，仅在打开“偏好设置”时按需加载 Windows 11 系统自带的 WebView2（关闭即释放）：

| 指标 | v1.0 (Electron + PowerShell) | v2.0 (Rust 原生单文件) |
|---|---:|---:|
| 常驻进程数 | 7 个 | **1 个** |
| 专用内存占用 | ~150 MB | **~9.5 MB** |
| 空闲 CPU 占用 | ~4.0% 单核 | **0.0%**（纯事件驱动） |
| 发行包体积 | 284 MB 解压 / 115 MB ZIP | **3.0 MB 单文件 exe** |

## 开始使用

1. 下载 `TrayDock.exe` 到固定位置并双击运行（无需安装 Node.js 或解压大体积依赖）。
2. 点击收纳条的加号固定文件夹，或在设置中选择根目录，自动显示其一级子文件夹。
3. 支持双向文件拖拽整理：
   - **拖入归档**：把桌面或资源管理器中的文件拖到任务栏对应文件夹图标上松手，直接移动到该文件夹（支持 `Ctrl+Z` 撤销）。
   - **长按排序**：展开二级菜单后长按图标上下拖动即可自定义目录内排列顺序并自动保存。
   - **拖出移动**：将二级菜单内的图标横向拖出胶囊外，可直接拖放到桌面、资源管理器窗口或任务栏其他分类图标。
4. 在设置里拖动文件夹调整顺序、点击图标更换样式，并可按需开启 **Win11 原生 Acrylic 真毛玻璃**、**类 macOS 工具栏波浪放大**、调整**图标间距**与**满宽点击热区**。

![内置图标](docs/icons.png)

## 兼容性与数据

面向 Windows 11 x64（设置页依赖系统内置的 Microsoft Edge WebView2 Runtime）。应用直接调用 Windows Win32/COM/DWM 接口提取图标、管理任务栏窗口与监听鼠标点击。不同系统版本的任务栏行为可能不同，嵌入异常时可在设置中切换为悬浮模式。

发行程序未做发行者代码签名。可用 PowerShell 的 `Get-FileHash` 命令与发布页提供的 SHA-256 文件对照。配置与 v1.0 完全兼容，保存在 `%APPDATA%\traydock-menu\traydock-config.json`。删除应用前请先关闭开机自启并从托盘退出。

## 从源码构建

### 构建 v2.0 Rust 原生单文件版（推荐）

在 Windows x64 上安装 Rust 工具链与 Visual Studio Build Tools 后执行：

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build-rust.ps1
```

产物将输出至 `dist/rust-native/TrayDock.exe` 及其 `.sha256` 校验文件。

### 运行旧版 Electron 原型（保留在 `src/`）

```powershell
npm ci
npm start
```
