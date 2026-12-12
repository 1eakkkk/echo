// @ts-check
import { defineConfig } from "astro/config";

// 部署到 GitHub Pages：https://mystic-stars.github.io/echo/
export default defineConfig({
  site: "https://mystic-stars.github.io",
  base: "/echo",
  trailingSlash: "ignore",
  devToolbar: { enabled: false },
  build: { inlineStylesheets: "auto" },
  vite: {
    // 图标、插画和截图来自仓库根目录（assets/、design/），允许读取上一级目录
    server: { fs: { allow: [".."] } },
  },
});
