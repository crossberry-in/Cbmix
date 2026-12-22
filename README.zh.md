# Cbmix

Cbmix 是一个支持多种模型提供方的 AI Agent 工作区，基于开源项目 [DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) 构建。DeepSeek 只是支持的模型提供方之一；打开浏览器界面不再要求 DeepSeek 登录或 API Key。启动后可在**设置 → 模型**中配置提供方。

## 从源码运行

要求：Node.js `^24.22.3` 或 `>=26.13.1`，以及 pnpm `11.28.5`。

```sh
pnpm install
pnpm run build
pnpm start:web
```

Web 界面默认在 `http://127.0.0.1:3080` 启动。界面打开后，可在“模型”设置中选择并配置提供方。

## 安装

原生桌面版发布目标：Linux x86_64（AppImage）、macOS arm64/x86_64（DMG）和 Windows x86_64（EXE）。Electron 安装包内含 Node 运行时，因此**无需另外安装 Node.js**。这些安装包未签名：macOS 首次启动可能需要右键选择“打开”，Windows SmartScreen 可能显示警告。安装脚本支持 Linux 和 macOS；Windows 用户可从 [GitHub Releases](https://github.com/crossberry-in/Cbmix/releases) 下载并运行 EXE。

Linux 和 macOS 用户可运行：

```sh
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
```

安装脚本会先征求确认，为当前桌面选择原生安装包并验证 SHA-256。它优先选择最新稳定版；若尚无稳定版，则回退到最新已发布的预发布版。

Android/Termux 暂无 Cbmix 原生桌面安装包。可从源码运行浏览器版 Web UI，但需要兼容的 Node.js `^24.22.3` 或 `>=26.13.1`、npm、网络连接，以及足够的内存和存储空间。Termux 也可能受平台原生依赖限制：

```sh
pkg update && pkg install nodejs-lts
node --version # 需符合上述版本要求
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
cbmix-web --no-open
```

然后在设备浏览器打开 `http://127.0.0.1:3080`。如需固定版本，可将 release tag 传给已下载的脚本，例如 `./install.sh --mode web --tag cbmix-v版本号`。推送匹配 `cbmix-v*` 的 release tag 后，GitHub Actions 会构建桌面安装包。

## 上游与许可证

Cbmix 是 DeepSeek Harness 的重新品牌化分支。保留上游源码和第三方声明；详见 [LICENSE](LICENSE) 与 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
