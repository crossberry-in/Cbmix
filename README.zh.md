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

## 在 Linux 安装

Linux x86_64 用户可以无需 `sudo` 安装最新稳定版 AppImage：

```sh
curl -fsSL https://raw.githubusercontent.com/crossberry-in/Cbmix/main/install.sh | bash
```

安装脚本会先征求确认、校验 release 的 SHA-256，并将程序安装到 `~/.local`。如需安装指定版本（包括预发布版），先下载脚本，再运行 `./install.sh --tag cbmix-v版本号`。GitHub Actions 会在推送匹配 `cbmix-v*` 的版本 tag 后构建 release。

## 上游与许可证

Cbmix 是 DeepSeek Harness 的重新品牌化分支。保留上游源码和第三方声明；详见 [LICENSE](LICENSE) 与 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
