// Memory: search over your past Claude Code sessions, on this computer. Off by default. The text is read and
// indexed here by Coucou Brain (brain/, a Node program run on demand by src-tauri/src/memory.rs); nothing is
// sent anywhere. The graph, the Mochis and the cloud are the Mac's.

import { h, clear } from "../../views/dom";
import { t } from "../../i18n/i18n";
import { Bridge, type MemoryHit, type MemoryStatus } from "../../core/bridge";
import type { HubContext } from "../shell";
import { emptyState } from "../hero";
import { button, card, row, toggle } from "../ui";
import { hitDate, resumeCommand } from "./memory-logic";

export async function memoryPage(page: HTMLElement, ctx: HubContext) {
  page.append(ctx.hero("memory", t("Memory"), t("Search your past Claude Code sessions, on this computer.")));
  const body = h("div", { style: "display:flex;flex-direction:column;gap:14px" });
  page.append(body);
  let status: MemoryStatus | null = await Bridge.memoryStatus();
  let leaving = false;
  let poll: number | undefined;
  ctx.onLeave = () => {
    leaving = true;
    if (poll !== undefined) window.clearTimeout(poll);
  };

  let query = "";
  let hits: MemoryHit[] = [];
  let total = 0;
  let searched = false;
  let error: string | null = null;
  let busy = false;

  async function run(more: boolean) {
    const q = query.trim();
    if (q.length < 3 || busy) return;
    busy = true;
    const offset = more ? hits.length : 0;
    const res = await Bridge.memorySearch(q, offset);
    busy = false;
    searched = true;
    error = res?.error ?? (res ? null : "failed");
    // No index after all (deleted, or never built): back to the page that offers to build it.
    if (error === "index_missing") status = await Bridge.memoryStatus();
    if (res && !res.error) {
      hits = more ? [...hits, ...res.results] : res.results;
      total = res.total;
    } else if (!more) {
      hits = [];
      total = 0;
    }
    draw();
  }

  function watchIndexing() {
    if (leaving) return;
    poll = window.setTimeout(async () => {
      status = await Bridge.memoryStatus();
      if (leaving) return;
      draw();
      if (status?.indexing) watchIndexing();
    }, 2000);
  }

  function resultRow(hit: MemoryHit): HTMLElement {
    const resume = resumeCommand(hit);
    let copy: HTMLButtonElement | null = null;
    if (resume) {
      const copyButton = button(t("Copy"), () => {
        void navigator.clipboard?.writeText(resume);
        copyButton.textContent = t("Copied");
      }, "", true);
      copy = copyButton;
    }
    const el = row(hit.title || hit.id, hit.snippet, copy);
    el.append(h("div", { class: "hub-note", text: [hitDate(hit.date), hit.project].filter(Boolean).join(" · ") }));
    return el;
  }

  function draw() {
    clear(body);
    if (!status) {
      body.append(emptyState(t("Memory runs in the Coucou app."), "sleeping"));
      return;
    }
    const s = status;
    if (error && error !== "index_missing") body.append(h("div", { class: "hub-note", text: error }));
    body.append(card(
      row(
        t("Turn on Memory"),
        t("Off by default. Turning it on lets Coucou read your Claude Code sessions and index their text on this computer. Nothing is sent anywhere."),
        toggle(s.enabled, (next) => {
          void (async () => {
            try {
              status = await Bridge.memorySetEnabled(next);
            } catch (err) {
              error = String(err);
            }
            draw();
          })();
        }),
      ),
    ));
    if (!s.enabled) return;
    if (!s.installed) {
      body.append(card(
        h("div", { class: "hub-note", text: t("Memory needs Coucou Brain. In a terminal, run: npm install -g coucou-brain (Node.js 20 to 24 required).") }),
        h("code", { text: "npm install -g coucou-brain" }),
      ));
      return;
    }
    if (!s.indexed || s.indexing) {
      const start = button(s.indexing ? t("Indexing…") : t("Index my sessions"), () => {
        void (async () => {
          try {
            status = await Bridge.memoryIndex();
          } catch (err) {
            error = String(err);
          }
          draw();
          if (status?.indexing) watchIndexing();
        })();
      }, "primary");
      start.disabled = s.indexing;
      body.append(card(
        row(t("Not indexed yet. Index your sessions, then search."), null, start),
      ));
      if (s.indexing) watchIndexing();
      if (!s.indexed) return;
    }
    const field = h("input", { class: "hub-input", placeholder: t("Search…"), value: query }) as HTMLInputElement;
    field.addEventListener("input", () => (query = field.value));
    field.addEventListener("keydown", (e) => e.key === "Enter" && void run(false));
    field.style.flex = "1";
    body.append(h("div", { style: "display:flex;gap:8px" }, field, button(t("Search"), () => void run(false), "primary")));
    if (!searched) return;
    if (hits.length === 0) {
      body.append(emptyState(t("No results"), "sleeping"));
      return;
    }
    const list = card();
    for (const hit of hits) list.append(resultRow(hit));
    body.append(h("div", { class: "hub-note", text: t("{0} results", { 0: total }) }), list);
    if (hits.length < total) body.append(button(t("Load more"), () => void run(true), "", true));
  }
  draw();
}
