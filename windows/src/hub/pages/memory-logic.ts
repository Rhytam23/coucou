// What the Memory page shows of a hit, without the page's DOM (tests/memory.test.mjs).

/** "2026-12-03" as the list shows it; anything else is shown as it came. */
export function hitDate(date: string): string {
  return /^\d{4}-\d{2}-\d{2}/.test(date) ? date.slice(0, 10) : date;
}

/** What copies to resume a Claude Code session; null for a conversation that is not one. */
export function resumeCommand(hit: { id: string; source: string }): string | null {
  return hit.source === "code" && /^[A-Za-z0-9_-]{1,80}$/.test(hit.id) ? `claude --resume ${hit.id}` : null;
}
