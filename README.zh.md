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

Linux x86_64 桌面版使用原生 AppImage。在 Android/Termux、Linux ARM、macOS 及没有匹配原生安装包的平台上，安装脚本会改为从源码安装浏览器版 Web UI。源码模式需要 Node.js `^24.22.3` 或 `>=26.13.1`、npm、网络连接，以及足够的内存和存储空间来构建工作区；它不是 Electron 桌面应用，某些平台可能受原生依赖限制。

Termux 用户先安装 Node.js，再运行安装脚本：

```sh
pkg update && pkg install nodejs-lts
node --version
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
cbmix-web --no-open
```

然后在设备浏览器中打开 `http://127.0.0.1:3080`。Web 模式优先使用最新稳定版；若尚无稳定版，则回退到最新已发布的预发布版。如需固定版本（包括预发布版），下载脚本后运行，例如 `./install.sh --mode web --tag cbmix-v版本号`。

安装脚本会先征求确认。Linux AppImage 下载会先校验 SHA-256，并且无需 `sudo`；源码安装则从所选 GitHub release tag 编译。GitHub Actions 会在推送匹配 `cbmix-v*` 的版本 tag 后构建 release。目前原生桌面构建仅面向 Linux x86_64；Web 源码模式不代表其他系统已有原生桌面安装包。

## 上游与许可证

Cbmix 是 DeepSeek Harness 的重新品牌化分支。保留上游源码和第三方声明；详见 [LICENSE](LICENSE) 与 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
