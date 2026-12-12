# Echo 官网

Astro 静态站点，部署到 GitHub Pages（`https://mystic-stars.github.io/echo/`，见 `.github/workflows/site.yml`）。

```powershell
pnpm install
pnpm dev      # http://localhost:4321/echo/
pnpm build    # 输出到 dist/
```

- 中文在 `/`，英文在 `/en/`；文案只写在 `src/i18n/zh.ts` / `en.ts`（英文字典的类型由中文推导，缺 key 会报错）。
- 设计 token 在 `src/styles/tokens.css`，与程序的 `crates/echo-ui/ui/theme.slint` 一一对应；组件里不写字面色值。
- 真实截图和周报卡片由 `scripts/site-shots.ps1` 用演示数据生成（`src/assets/shots/`、`src/assets/reports/`）。
- 官网专用的波波插画在 `src/assets/bobo/`，prompt 在 `design/prompts/site-*.txt`；其余插画直接读 `design/illustrations-src/`。
- 页面不发任何网络请求、不接统计、不用第三方字体或 CDN。
- 下载链接、版本号和安装包大小在**构建时**从 GitHub Releases 的 latest 读取（`src/lib/site.ts`）；还没有发布或离线时退回到发布页和 `Cargo.toml` 的版本。设 `ECHO_SITE_OFFLINE=1` 可跳过请求。每次发版后 release 工作流会自动重新部署官网。
- 地址后加 `?still` 会跳过所有入场动画，方便截图检查。
