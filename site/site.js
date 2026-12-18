// Nothing typed here leaves the browser.
"use strict";

// The visitor's system, as Rustyard names it; "" on phones and tablets.
const ua = navigator.userAgent;
const system = /Android|iPhone|iPad/.test(ua) ? "" : /Windows/.test(ua) ? "windows" : /Mac/.test(ua) ? "macos" : "linux";

const input = document.getElementById("q");
const data = document.getElementById("search-data");

const catalog = document.getElementById("grid") ? startCatalog() : null;

if (catalog && input && data?.dataset.glue) {
  // The app's own search (rustyard-core), compiled to WebAssembly.
  import(data.dataset.glue)
    .then(async (glue) => {
      await glue.default({ module_or_path: data.dataset.wasm });
      catalog.useSearch(new glue.Search(data.textContent));
    })
    .catch((e) => {
      console.error("search did not load:", e);
      input.disabled = true;
      input.value = "";
      input.placeholder = "Search needs WebAssembly, which this browser blocks";
    });
}

// Category, system and sort work from the cards' own data, so they need
// neither the search nor anything typed.
function startCatalog() {
  const grid = document.getElementById("grid");
  const count = document.getElementById("count");
  const none = document.getElementById("none");
  const shelves = [...document.querySelectorAll(".shelf")];
  const catChips = [...document.querySelectorAll(".filters [data-category]")];
  const osChips = [...document.querySelectorAll(".filters [data-os]")];
  const sort = document.getElementById("sort");
  const all = [...grid.children];
  const cards = new Map(all.map((el) => {
    const old = el.querySelector(".what s");
    return [el.dataset.id, { el, old, names: old.textContent, partial: old.classList.contains("partial") }];
  }));
  const params = new URL(location.href).searchParams;
  let category = params.get("category") ?? "";
  let os = "";
  let index = null;

  const order = {
    stars: (a, b) => Number(b.dataset.stars) - Number(a.dataset.stars),
    updated: (a, b) => (b.dataset.updated || "").localeCompare(a.dataset.updated || ""),
    name: (a, b) => a.dataset.name.localeCompare(b.dataset.name),
  };

  const press = (chips, key, value) => {
    for (const c of chips) c.setAttribute("aria-pressed", String(c.dataset[key] === value));
  };

  // Without the search: the page's own order, and each card as built.
  const hits = (query) => index
    ? JSON.parse(index.run(query, system))
    : all.map((el) => ({ id: el.dataset.id, category: el.dataset.category }));

  const show = () => {
    const query = input?.value ?? "";
    const shown = [];
    for (const h of hits(query)) {
      const card = cards.get(h.id);
      if (!card || (category && h.category !== category)) continue;
      if (os && !card.el.dataset.os.split(" ").includes(os)) continue;
      // Like the app: name what the search matched, and how closely.
      const partial = h.replaces ? h.replaces.relation === "partial" : card.partial;
      card.old.textContent = h.replaces ? h.replaces.name : card.names;
      card.old.classList.toggle("partial", partial);
      card.old.title = partial ? "Partial alternative: overlaps, but works differently." : "";
      shown.push(card.el);
    }
    if (order[sort?.value]) shown.sort(order[sort.value]);
    grid.replaceChildren(...shown);
    const n = shown.length;
    const typed = query.trim() !== "";
    count.textContent = typed
      ? `${n === 1 ? "1 result" : `${n} results`} for “${query.trim()}”`
      : n === 1 ? "1 application" : `${n} applications`;
    none.hidden = n > 0;
    for (const s of shelves) s.hidden = typed;
  };

  const remember = () => {
    const url = new URL(location.href);
    for (const [key, value] of [["q", input?.value ?? ""], ["category", category]]) {
      if (value) url.searchParams.set(key, value);
      else url.searchParams.delete(key);
    }
    history.replaceState(null, "", url);
  };

  const pick = (value) => {
    category = value;
    press(catChips, "category", category);
    remember();
    show();
  };

  input?.addEventListener("input", () => {
    remember();
    show();
  });
  input?.form.addEventListener("submit", (e) => {
    e.preventDefault();
    document.getElementById("apps").scrollIntoView({ behavior: "smooth" });
  });
  for (const chip of catChips) chip.addEventListener("click", () => pick(chip.dataset.category));
  for (const chip of osChips) {
    chip.addEventListener("click", () => {
      os = chip.dataset.os;
      press(osChips, "os", os);
      show();
    });
  }
  sort?.addEventListener("change", show);
  // The hero's category links filter in place instead of reloading, and
  // keyboard focus moves along to the filter they set.
  for (const link of document.querySelectorAll(".cats [data-category]")) {
    link.addEventListener("click", (e) => {
      e.preventDefault();
      pick(link.dataset.category);
      document.getElementById("apps").scrollIntoView({ behavior: "smooth" });
      catChips.find((c) => c.dataset.category === category)?.focus({ preventScroll: true });
    });
  }
  if (!catChips.some((c) => c.dataset.category === category)) category = "";
  press(catChips, "category", category);
  show();

  return {
    useSearch(search) {
      index = search;
      // Keep what the visitor typed while the search loaded.
      if (input) input.value ||= params.get("q") ?? "";
      // Also with nothing typed: apps for this system come first, as in the app.
      show();
    },
  };
}

// "Dec 10, 2026" as "8 days ago", in the visitor's own time.
const relative = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
for (const t of document.querySelectorAll("time[data-rel]")) {
  const days = Math.round((Date.parse(t.dateTime) - Date.now()) / 86_400_000);
  if (Number.isNaN(days) || days > 0) continue;
  t.title = t.textContent;
  t.textContent = days > -30 ? relative.format(days, "day")
    : days > -365 ? relative.format(Math.round(days / 30.4), "month")
    : relative.format(Math.round(days / 365), "year");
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
