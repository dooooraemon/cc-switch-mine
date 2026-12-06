import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import zh from "@/i18n/locales/zh.json";

function flattenStrings(
  value: unknown,
  path: string[] = [],
  result = new Map<string, string>(),
): Map<string, string> {
  if (typeof value === "string") {
    result.set(path.join("."), value);
  } else if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value)) {
      flattenStrings(child, [...path, key], result);
    }
  }
  return result;
}

const reference = flattenStrings(zh);

describe("zh locale integrity", () => {
  // These placeholders are intentionally empty.
  const intentionallyEmpty = new Set([
    "providerForm.modelPlaceholder",
    "providerForm.smallModelPlaceholder",
    "providerForm.haikuModelPlaceholder",
  ]);
  it("keeps every Chinese string non-empty", () => {
    expect(
      [...reference]
        .filter(([key, value]) => !value.trim() && !intentionallyEmpty.has(key))
        .map(([key]) => key),
    ).toEqual([]);
  });
});

// A key the code passes to t() but zh.json lacks renders as the raw key.
describe("translation keys used in code", () => {
  const src = path.resolve(__dirname, "../../src");
  const KEY = `["'\`]([\\w-]+(?:\\.[\\w-]+)+)["'\`]`;
  const keyPatterns = [
    // t("a.b"), i18n.t("a.b")
    new RegExp(`(?<![\\w.])(?:i18n\\.)?t\\(\\s*${KEY}`, "g"),
    // t(cond ? "a.b" : "a.c")
    new RegExp(`(?<![\\w.])t\\([^()]*?\\?\\s*${KEY}\\s*:\\s*${KEY}`, "g"),
    // <Trans i18nKey="a.b" />
    new RegExp(`i18nKey=${KEY}`, "g"),
  ];
  // The session reader passes its scoped translator (keys under
  // sessionManager.reader) to helpers as `t`.
  const readerDir = path.join("components", "sessions", "reader");
  const exists = (key: string) =>
    reference.has(key) ||
    reference.has(`${key}_one`) ||
    reference.has(`${key}_other`);

  it("defines every literal key passed to t() or i18nKey in zh.json", () => {
    const missing: string[] = [];
    let checked = 0;
    const files = readdirSync(src, { recursive: true, encoding: "utf8" });
    for (const file of files.filter((f) => /\.tsx?$/.test(f))) {
      const text = readFileSync(path.join(src, file), "utf8");
      const keys = keyPatterns.flatMap((pattern) =>
        [...text.matchAll(pattern)].flatMap((match) => match.slice(1)),
      );
      for (const key of keys.filter(Boolean)) {
        checked += 1;
        const scoped = file.startsWith(readerDir)
          ? `sessionManager.reader.${key}`
          : undefined;
        if (!exists(key) && !(scoped && exists(scoped))) {
          missing.push(`${file}: ${key}`);
        }
      }
    }
    expect(checked).toBeGreaterThan(1000);
    expect(missing).toEqual([]);
  });
});

// Verify UI text stays in locale files rather than hardcoded CJK in JSX.
describe("UI text in JSX", () => {
  const src = path.resolve(__dirname, "../../src");
  const cjk = /[\u3040-\u30ff\u3400-\u9fff\uac00-\ud7af]/;

  // <p>文本</p>, title="文本", {"文本"}
  const jsxString = (node: ts.Node): string | undefined => {
    if (ts.isJsxText(node)) return node.text;
    if (ts.isJsxAttribute(node) && node.initializer) {
      if (ts.isStringLiteral(node.initializer)) return node.initializer.text;
    }
    if (ts.isJsxExpression(node) && node.expression) {
      if (ts.isStringLiteralLike(node.expression)) return node.expression.text;
    }
    return undefined;
  };

  it("has no CJK text in JSX", () => {
    const found: string[] = [];
    const files = readdirSync(src, { recursive: true, encoding: "utf8" });
    for (const file of files.filter((f) => f.endsWith(".tsx"))) {
      const source = ts.createSourceFile(
        file,
        readFileSync(path.join(src, file), "utf8"),
        ts.ScriptTarget.Latest,
        true,
        ts.ScriptKind.TSX,
      );
      const visit = (node: ts.Node) => {
        const text = jsxString(node);
        if (text !== undefined && cjk.test(text)) {
          const { line } = source.getLineAndCharacterOfPosition(
            node.getStart(source),
          );
          found.push(`${file}:${line + 1}: ${text.trim()}`);
        }
        node.forEachChild(visit);
      };
      visit(source);
    }
    expect(found).toEqual([]);
  });
});
