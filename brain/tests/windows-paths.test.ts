import { describe, expect, it } from "vitest";
import os from "node:os";
import path from "node:path";
import {
  decodeClaudeProjectPath,
  decodeWindowsProjectPath,
  expandHome,
  isWindowsProjectDir,
  projectNameFromClaudePath,
} from "../src/utils.js";
import { isInsideDir } from "../src/collect.js";

// A fake disk: folder → its sub-folders. Windows paths use backslashes, as Claude Code's own.
const disk: Record<string, string[]> = {
  "C:\\": ["Users", "Windows"],
  "C:\\Users": ["me", "Public"],
  "C:\\Users\\me": ["code", "My Docs"],
  "C:\\Users\\me\\code": ["my-app", "coucou", "site.v2"],
};
const ls = (dir: string) => disk[dir] ?? [];

describe("Windows project folders", () => {
  it("recognises the drive letter and the double dash", () => {
    expect(isWindowsProjectDir("C--Users-me-code")).toBe(true);
    expect(isWindowsProjectDir("d--work")).toBe(true);
    expect(isWindowsProjectDir("-Users-me-code")).toBe(false);
    expect(isWindowsProjectDir("C-Users")).toBe(false);
  });

  it("reads a name whose folders have dashes, dots and spaces", () => {
    expect(decodeWindowsProjectPath("C--Users-me-code-my-app", ls)).toBe("C:\\Users\\me\\code\\my-app");
    expect(decodeWindowsProjectPath("C--Users-me-code-site-v2", ls)).toBe("C:\\Users\\me\\code\\site.v2");
    expect(decodeWindowsProjectPath("C--Users-me-My-Docs", ls)).toBe("C:\\Users\\me\\My Docs");
    expect(decodeWindowsProjectPath("c--Users-me-code-coucou", ls)).toBe("C:\\Users\\me\\code\\coucou");
  });

  it("stops at the deepest folder that exists", () => {
    expect(decodeWindowsProjectPath("C--Users-me-code-gone-deleted", ls)).toBe("C:\\Users\\me\\code");
    expect(decodeWindowsProjectPath("C--nothing", ls)).toBe("C:\\");
  });

  it("is null for a drive that is not there, and for a Mac name", () => {
    expect(decodeWindowsProjectPath("Z--x", () => [])).toBeNull();
    expect(decodeWindowsProjectPath("-Users-me-code", ls)).toBeNull();
  });

  it("leaves the Mac decoding to the existing code", () => {
    expect(decodeClaudeProjectPath("-definitely-not-a-folder-here")).toBeNull();
  });

  it("names a project whose folder is gone", () => {
    expect(projectNameFromClaudePath("-Users-alice-Developer-myproject")).toBe("myproject");
    expect(projectNameFromClaudePath("Q--Users-alice-Developer-myproject")).toBe("myproject");
  });
});

describe("paths", () => {
  it("~ works with both separators", () => {
    expect(expandHome("~/CoucouBrain")).toBe(path.join(os.homedir(), "CoucouBrain"));
    expect(expandHome("~\\CoucouBrain")).toBe(path.join(os.homedir(), "CoucouBrain"));
    expect(expandHome("~")).toBe(os.homedir());
    expect(expandHome("/abs/path")).toBe("/abs/path");
  });

  it("a folder is inside the brain's own only when it really is", () => {
    const root = path.join(os.tmpdir(), "CoucouBrain");
    expect(isInsideDir(root, root)).toBe(true);
    expect(isInsideDir(path.join(root, ".state", "digestion"), root)).toBe(true);
    expect(isInsideDir(root + "2", root)).toBe(false);
    expect(isInsideDir(path.join(os.tmpdir(), "other"), root)).toBe(false);
  });
});
