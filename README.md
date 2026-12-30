# TrayDock

把常用文件夹固定到 Windows 11 任务栏，悬停或单击图标就能打开多级菜单。支持竖向任务栏、拖动排序、23 款彩色图标和自定义图片。灵感来自 [SystemTrayMenu](https://github.com/Hofknecht/SystemTrayMenu)。

[下载 Windows x64 免安装版](https://github.com/cyx1874cyx/TrayDock/releases/latest) · [反馈问题](https://github.com/cyx1874cyx/TrayDock/issues)

![文件夹管理示例](docs/settings.png)

## 开始使用

1. 下载 ZIP 并完整解压到固定位置，双击 TrayDock.exe。无需另装 Node.js。
2. 点击收纳条的加号固定文件夹，或在设置中选择根目录，自动显示其一级子文件夹。
3. 在设置里拖动文件夹调整顺序，点击图标更换样式。二级菜单数量选“自动”时，空间足够就会全部展开。

![内置图标](docs/icons.png)

## 兼容性与数据

面向 Windows 11 x64。应用通过 Windows PowerShell 和 Win32 接口提取图标、管理任务栏窗口并监听鼠标点击以收起菜单。不同系统版本的任务栏行为可能不同，嵌入异常时可在设置中切换为悬浮模式。

发行包未做发行者代码签名。可用 PowerShell 的 Get-FileHash 命令与发布页提供的 SHA-256 文件对照。配置保存在用户目录下的 %APPDATA%\traydock-menu\traydock-config.json。删除应用前请先关闭开机自启并从托盘退出。

## 开发与打包

在 Windows x64 上安装 Node.js 和 npm，克隆仓库后执行

```powershell
npm ci
npm start
```

退出应用后运行 `npm run dist`，在 dist 目录获取 ZIP 和校验文件。重新打包前请先移走同名 ZIP。Electron 和 Chromium 的许可声明随包附带。
