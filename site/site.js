// Nothing typed here leaves the browser.
"use strict";

// The visitor's system, as Rustyard names it; "" on phones and tablets.
const ua = navigator.userAgent;
const system = /Android|iPhone|iPad/.test(ua) ? "" : /Windows/.test(ua) ? "windows" : /Mac/.test(ua) ? "macos" : "linux";

const input = document.getElementById("q");
const data = document.getElementById("search-data");

if (input && data?.dataset.glue) {
  // The app's own search (rustyard-core), compiled to WebAssembly.
  import(data.dataset.glue)
    .then(async (glue) => {
      await glue.default({ module_or_path: data.dataset.wasm });
      startSearch(new glue.Search(data.textContent));
    })
    .catch((e) => {
      console.error("search did not load:", e);
      input.disabled = true;
      input.value = "";
      input.placeholder = "Search needs WebAssembly, which this browser blocks";
    });
}

function startSearch(index) {
  const grid = document.getElementById("grid");
  const count = document.getElementById("count");
  const none = document.getElementById("none");
  const swaps = document.getElementById("swaps");
  const chips = [...document.querySelectorAll(".chips button")];
  const cards = new Map([...grid.children].map((el) => {
    const old = el.querySelector(".what s");
    return [el.dataset.id, { el, old, names: old.textContent }];
  }));
  let category = "";

  const show = () => {
    const query = input.value;
    const shown = [];
    for (const h of JSON.parse(index.run(query, system))) {
      const card = cards.get(h.id);
      if (!card || (category && h.category !== category)) continue;
      // Like the app: name what the search matched, and how closely.
      card.old.textContent = h.replaces ? h.replaces.name : card.names;
      card.old.classList.toggle("partial", h.replaces?.relation === "partial");
      card.old.title = h.replaces?.relation === "partial" ? "Partial alternative: overlaps, but works differently." : "";
      shown.push(card.el);
    }
    grid.replaceChildren(...shown);
    const n = shown.length;
    const typed = query.trim() !== "";
    count.textContent = typed
      ? `${n === 1 ? "1 result" : `${n} results`} for “${query.trim()}”`
      : n === 1 ? "1 application" : `${n} applications`;
    none.hidden = n > 0;
    if (swaps) swaps.hidden = typed;
  };

  input.addEventListener("input", () => {
    const url = new URL(location.href);
    if (input.value) url.searchParams.set("q", input.value);
    else url.searchParams.delete("q");
    history.replaceState(null, "", url);
    show();
  });
  input.form.addEventListener("submit", (e) => e.preventDefault());
  for (const chip of chips) {
    chip.addEventListener("click", () => {
      category = chip.dataset.category;
      for (const c of chips) c.setAttribute("aria-pressed", String(c === chip));
      show();
    });
  }
  // Keep what the visitor typed while the search loaded.
  input.value ||= new URL(location.href).searchParams.get("q") ?? "";
  // Also with nothing typed: apps for this system come first, as in the app.
  show();
}

const showDownloadForThisComputer = async () => {
  const box = document.querySelector(".downloads");
  const all = [...document.querySelectorAll(".downloads [data-os]")];
  if (!all.length) return;
  // Macs do not say which kind they are, and most sold since 2020 are ARM.
  let arch = system === "macos" ? "arm" : "x86";
  try {
    const info = await navigator.userAgentData.getHighEntropyValues(["architecture"]);
    if (info.architecture) arch = info.architecture;
  } catch {
    // Not offered by this browser: keep the usual one.
  }
  const here = all.filter((a) => a.dataset.os === system);
  const mine = here.find((a) => a.dataset.arch === arch) ?? here[0];
  const others = document.createElement("p");
  others.className = "others";
  others.append(mine ? "Other computers: " : "Download for: ");
  for (const a of all) {
    if (a === mine) continue;
    a.className = "";
    a.textContent = a.textContent.replace("Download for ", "");
    others.append(a, " ");
  }
  if (mine) {
    mine.classList.add("big");
    box.replaceChildren(mine);
  } else {
    box.replaceChildren();
    const missing = document.getElementById("unavailable");
    if (missing) {
      missing.hidden = false;
      if (!system) missing.textContent = "Open this page on your computer to download.";
    }
  }
  if (others.querySelector("a")) box.after(others);
  const steps = [...document.querySelectorAll(".steps [data-os]")];
  if (steps.some((s) => s.dataset.os === system)) {
    for (const s of steps) s.hidden = s.dataset.os !== system;
  }
};
showDownloadForThisComputer();

const thanks = document.getElementById("thanks");
if (thanks) {
  document.querySelector("main").addEventListener("click", (e) => {
    const link = e.target.closest(".downloads a, .others a");
    // Without a direct file the link opens a list to choose from instead.
    if (link?.href.includes("/releases/download/")) thanks.hidden = false;
  });
}
