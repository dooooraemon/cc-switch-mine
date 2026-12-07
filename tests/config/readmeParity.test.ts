import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// 本分支的文档策略：以简体中文主文档为准，不再维护多份同构 README。
// 这里拦住两类问题：主文档缺关键入口；其它语言的 README 没有指回主文档（读者被带到半旧页面）。
const ROOT = path.resolve(__dirname, "../..");

const MAIN = "README.md";
const OTHER_READMES = [
  "README_ZH.md",
  "README_ZH-TW.md",
  "README_JA.md",
  "README_KO.md",
  "README_TR.md",
  "README_RU.md",
  "README_DE.md",
] as const;

const read = (file: string) => readFileSync(path.join(ROOT, file), "utf8");

describe("README 主文档", () => {
  const text = read(MAIN);

  it("has the core entry points", () => {
    expect(text).toContain("(CHANGELOG.md)");
    expect(text).toContain("(LICENSE)");
    expect(text).toMatch(/releases\/latest/);
  });

  it("documents the isolated data directory and bundle form", () => {
    expect(text).toContain("~/.cc-switch-mine/");
    expect(text).toContain("Windows x64 MSI");
  });
});

describe.each(OTHER_READMES)("%s", (file) => {
  it("exists", () => {
    expect(existsSync(path.join(ROOT, file))).toBe(true);
  });

  const text = existsSync(path.join(ROOT, file)) ? read(file) : "";

  it("links back to the main README", () => {
    // 每份非主文档都必须把读者引回简体中文主文档。
    expect(text).toContain("README.md");
  });

  it("does not claim to be a second maintained copy", () => {
    // 文档策略明确：多语言页面不再逐份维护内容，只作为指路页。
    expect(text.length).toBeLessThan(4000);
  });
});
