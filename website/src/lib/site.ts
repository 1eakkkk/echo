import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const REPO = "https://github.com/Mystic-Stars/echo";
export const RELEASES = `${REPO}/releases`;
export const DOWNLOAD = `${REPO}/releases/latest`;
export const ISSUES = `${REPO}/issues`;

/** 版本号取自根目录 Cargo.toml 的 [workspace.package] version，和程序保持一致。 */
export const VERSION = (() => {
  try {
    const toml = readFileSync(fileURLToPath(new URL("../../../Cargo.toml", import.meta.url)), "utf8");
    return toml.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? "0.1.0";
  } catch {
    return "0.1.0";
  }
})();

/** 站内链接加上 base（/echo）。 */
export function url(path: string): string {
  const base = import.meta.env.BASE_URL.replace(/\/$/, "");
  return `${base}${path.startsWith("/") ? path : `/${path}`}`;
}

export const ACCENTS = ["apricot", "mint", "sky", "berry", "amber", "graphite"] as const;
export type Accent = (typeof ACCENTS)[number];
