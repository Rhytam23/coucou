import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import fs from "node:fs";

export function expandHome(p: string): string {
  if (p.startsWith("~/") || p.startsWith("~\\")) return path.join(os.homedir(), p.slice(2));
  if (p === "~") return os.homedir();
  return p;
}

export function sha256File(filePath: string): string {
  const data = fs.readFileSync(filePath);
  return crypto.createHash("sha256").update(data).digest("hex");
}

export function toSlug(name: string): string {
  return name
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "") // strip accents
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}

/** Decode a Claude projects dir name back to its filesystem path.
 *  e.g. "-Users-alice-Developer-myproject" → "/Users/alice/Developer/myproject"
 *  This is a heuristic: Claude encodes path separators as "-", so ambiguity
 *  exists when folder names contain dashes. We try to find the longest
 *  existing prefix. Falls back to the last segment.
 */
export function decodeClaudeProjectPath(encoded: string): string | null {
  // Windows: "C:\Users\me\code" is stored as "C--Users-me-code".
  if (isWindowsProjectDir(encoded)) return decodeWindowsProjectPath(encoded);
  // Strip leading "-" and replace with "/"
  const candidate = ("/" + encoded.slice(1)).replace(/-/g, "/");

  // Walk from full path down to find something that exists
  let p = candidate;
  while (p.length > 1) {
    if (fs.existsSync(p)) return p;
    const parent = path.dirname(p);
    if (parent === p) break;
    p = parent;
  }
  return null;
}

/** A Claude Code projects folder name for a Windows path: the drive letter, then "--" ("C--Users-me-code"). */
export function isWindowsProjectDir(encoded: string): boolean {
  return /^[A-Za-z]--/.test(encoded);
}

/** What Claude Code makes of one folder name: every character that is not a letter or a digit becomes "-". */
function encodeSegment(name: string): string {
  return name.replace(/[^A-Za-z0-9]/g, "-");
}

function listDirNames(dir: string): string[] {
  try {
    return fs.readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name);
  } catch {
    return [];
  }
}

/**
 * "C--Users-me-my-app" → "C:\Users\me\my-app". Every separator, dash, dot and space became "-", so the
 * name is read the other way: at each level, the longest run of pieces that is the encoded name of a
 * folder that exists there. Returns the deepest folder found (the drive itself at the least), null
 * when the drive is not there. `listDirs` is the folder reader (replaced in tests).
 */
export function decodeWindowsProjectPath(encoded: string, listDirs: (dir: string) => string[] = listDirNames): string | null {
  if (!isWindowsProjectDir(encoded)) return null;
  const w = path.win32;
  let current = `${encoded[0]!.toUpperCase()}:\\`;
  const pieces = encoded.slice(3).split("-");
  let i = 0;
  while (i < pieces.length) {
    const children = listDirs(current);
    if (children.length === 0) break;
    let matched = false;
    for (let j = pieces.length; j > i; j--) {
      const wanted = pieces.slice(i, j).join("-");
      const hit = children.find((c) => encodeSegment(c) === wanted) ?? children.find((c) => encodeSegment(c).toLowerCase() === wanted.toLowerCase());
      if (hit) {
        current = w.join(current, hit);
        i = j;
        matched = true;
        break;
      }
    }
    if (!matched) break;
  }
  return listDirs(current.slice(0, 3)).length > 0 || i > 0 ? current : null;
}

/** Extract the last meaningful segment from a Claude projects dir name.
 *  "-Users-alice-Developer-myproject" → "myproject"
 *  "-Users-alice-Documents-Projects-myapp" → "myapp" (best-effort)
 */
export function projectNameFromClaudePath(encoded: string): string {
  // Try to decode and use actual folder name
  const decoded = decodeClaudeProjectPath(encoded);
  if (decoded) return path.basename(decoded);

  // Fallback: strip common prefixes and take last 1-2 segments
  const withoutUser = encoded.replace(/^-Users-[^-]+-/, "-").replace(/^[A-Za-z]--Users-[^-]+-/, "-");
  const parts = withoutUser.replace(/^-/, "").split("-").filter(Boolean);
  if (parts.length === 0) return "unknown";

  // Try to find where home dirs end (Developer, Documents, Desktop, etc.)
  const homeSegments = new Set(["Developer", "Documents", "Desktop", "Downloads", "Library"]);
  let start = 0;
  for (let i = 0; i < parts.length; i++) {
    if (homeSegments.has(parts[i]!)) {
      start = i + 1;
      break;
    }
  }

  // Skip "Projets" if present
  if (parts[start] === "Projets") start++;

  return parts.slice(start).join("-") || parts[parts.length - 1] || "unknown";
}

/** Estimate token count from text (1 token ≈ 4 chars) */
export function estimateTokens(text: string): number {
  return Math.ceil(text.length / 4);
}

/** Format a date as YYYY-MM-DD */
export function formatDate(d: Date): string {
  return d.toISOString().slice(0, 10);
}

/** Today as YYYY-MM-DD */
export function today(): string {
  return formatDate(new Date());
}

/** Slugify a session ID: take first 8 chars of UUID */
export function shortId(uuid: string): string {
  return uuid.replace(/-/g, "").slice(0, 8);
}
