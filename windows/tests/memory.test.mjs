// The Memory page's small rules (the page itself is drawn in the Coucou window).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const { hitDate, resumeCommand } = await import("../src/hub/pages/memory-logic.ts");
const read = (path) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), "utf8");

test("a date is shown as the day, anything else as it came", () => {
  assert.equal(hitDate("2026-12-03"), "2026-12-03");
  assert.equal(hitDate("2026-12-03T10:00:00Z"), "2026-12-03");
  assert.equal(hitDate("yesterday"), "yesterday");
  assert.equal(hitDate(""), "");
});

test("only a Claude Code session can be resumed, and only by a plain id", () => {
  assert.equal(resumeCommand({ id: "7f3a-9b2c", source: "code" }), "claude --resume 7f3a-9b2c");
  assert.equal(resumeCommand({ id: "7f3a", source: "claude" }), null);
  for (const id of ["", "a b", "x; rm -rf /", "$(id)", "a\nb", "a".repeat(81)]) {
    assert.equal(resumeCommand({ id, source: "code" }), null, JSON.stringify(id));
  }
});

test("the Memory page is a Notch page, drawn by the hub, and the bridge reaches the Rust commands", () => {
  assert.match(read("../src/hub/shell.ts"), /id: "memory", icon: "search"/);
  assert.match(read("../src/hub/pages.ts"), /memory: memoryPage/);
  const bridge = read("../src/core/bridge.ts");
  for (const command of ["memory_status", "memory_set_enabled", "memory_index", "memory_search", "phone_memory_status", "phone_memory_set_enabled"]) {
    assert.match(bridge, new RegExp(`"${command}"`));
  }
  const lib = read("../src-tauri/src/lib.rs");
  for (const command of ["memory::memory_status", "memory::memory_set_enabled", "memory::memory_index", "memory::memory_search", "phone_link::phone_memory_status", "phone_link::phone_memory_set_enabled"]) {
    assert.ok(lib.includes(command), command);
  }
});

test("Memory and the phone's search are off until the user turns them on", () => {
  const settings = read("../src-tauri/src/settings.rs");
  assert.match(settings, /memory_enabled: false/);
  assert.match(settings, /phone_memory: false/);
  // Only the Rust side turns them on: a save from a webview cannot.
  const lib = read("../src-tauri/src/lib.rs");
  assert.match(lib, /settings\.memory_enabled = current\.memory_enabled/);
  assert.match(lib, /settings\.phone_memory = current\.phone_memory/);
});
