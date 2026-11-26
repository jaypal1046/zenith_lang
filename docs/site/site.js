const copyStatus = document.getElementById("copy-status");

for (const block of document.querySelectorAll("pre[data-language]")) {
  const wrapper = document.createElement("div");
  wrapper.className = "code-box";

  const header = document.createElement("div");
  header.className = "code-head";
  const language = document.createElement("span");
  language.textContent = block.dataset.language;
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = "Copy";
  button.setAttribute("aria-label", "Copy " + block.dataset.language + " example");
  header.append(language, button);

  block.replaceWith(wrapper);
  wrapper.append(header, block);

  let reset;
  button.addEventListener("click", async () => {
    clearTimeout(reset);
    try {
      await navigator.clipboard.writeText(block.textContent);
      button.textContent = "Copied";
      copyStatus.textContent = "Example copied.";
    } catch {
      const range = document.createRange();
      range.selectNodeContents(block);
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      button.textContent = "Selected";
      copyStatus.textContent = "Example selected. Press Control+C or Command+C to copy.";
    }
    reset = setTimeout(() => {
      button.textContent = "Copy";
      copyStatus.textContent = "";
    }, 2500);
  });
}

const menu = document.querySelector(".docs-menu");
const smallScreen = window.matchMedia("(max-width: 52rem)");
for (const group of menu.querySelectorAll(".nav-group")) {
  group.open = Boolean(group.querySelector('[aria-current="page"]'));
}

function setMenuForWidth() {
  menu.open = !smallScreen.matches;
}
setMenuForWidth();
smallScreen.addEventListener("change", setMenuForWidth);

const demoToggle = document.getElementById("demo-toggle");
const demoMount = document.getElementById("demo-mount");
if (demoToggle) {
  demoToggle.hidden = false;
  demoToggle.addEventListener("click", () => {
    const starting = demoMount.hidden;
    demoMount.hidden = !starting;
    demoToggle.setAttribute("aria-expanded", String(starting));
    demoToggle.textContent = starting ? "Stop demo" : "Start demo";
    if (starting) {
      const frame = document.createElement("iframe");
      frame.title = "Zenith gameplay input demo";
      frame.src = "gameplay-input.html";
      frame.addEventListener("load", () => frame.focus(), { once: true });
      demoMount.append(frame);
    } else {
      demoMount.replaceChildren();
    }
  });
}

const search = document.querySelector(".doc-search");
const query = document.getElementById("doc-query");
const searchPanel = document.getElementById("search-panel");
const searchStatus = document.getElementById("search-status");
const searchResults = document.getElementById("search-results");

function searchWords(text) {
  return text.toLowerCase().match(/[a-z0-9]+/g)?.join(" ") ?? "";
}

const signatureQuery = document.getElementById("signature-query");
if (signatureQuery) {
  const rows = [...document.querySelectorAll(".signature-table tbody tr")].map(row => ({
    row, text: searchWords(row.textContent)
  }));
  const status = document.getElementById("signature-results");
  signatureQuery.closest(".signature-filter").hidden = false;

  function filterSignatures() {
    const terms = searchWords(signatureQuery.value).split(" ");
    let count = 0;
    for (const { row, text } of rows) {
      row.hidden = !terms.every(term => text.includes(term));
      if (!row.hidden) count++;
    }
    status.textContent = count === 1 ? "1 matching entry" : count + " matching entries";
  }

  signatureQuery.addEventListener("input", filterSignatures);
  filterSignatures();
}

function showResults() {
  const phrase = searchWords(query.value);
  searchResults.replaceChildren();
  searchPanel.hidden = phrase.length === 0;
  if (searchPanel.hidden) {
    searchStatus.textContent = "";
    return;
  }

  const terms = phrase.split(" ");
  const matches = [];
  for (const entry of window.zenithDocsIndex) {
    const title = searchWords(entry.title);
    const searchable = searchWords(entry.title + " " + entry.context + " " + entry.text);
    if (terms.every(term => searchable.includes(term))) {
      const score = terms.filter(term => title.includes(term)).length +
        (title === phrase ? 8 : title.includes(phrase) ? 4 : 0);
      matches.push({ entry, score });
    }
  }
  matches.sort((first, second) => second.score - first.score);
  const shown = matches.slice(0, 7);
  searchStatus.textContent = shown.length ? "Top results" : "No results found";
  for (const { entry } of shown) {
    const item = document.createElement("li");
    const link = document.createElement("a");
    link.href = entry.url;
    const name = document.createElement("strong");
    name.textContent = entry.title;
    const context = document.createElement("span");
    context.textContent = entry.context;
    link.append(name, context);
    item.append(link);
    searchResults.append(item);
  }
}

if (window.zenithDocsIndex) {
  search.hidden = false;
  query.addEventListener("input", showResults);
  query.addEventListener("focus", showResults);
  search.addEventListener("focusout", event => {
    if (!search.contains(event.relatedTarget)) searchPanel.hidden = true;
  });
  document.addEventListener("keydown", event => {
    if (event.key === "/" && !event.altKey && !event.ctrlKey && !event.metaKey &&
        !event.target.matches?.("input, textarea, select") && !event.target.isContentEditable) {
      event.preventDefault();
      query.focus();
    }
  });
  search.addEventListener("keydown", event => {
    if (event.key === "Escape") {
      query.focus();
      searchPanel.hidden = true;
      return;
    }
    if (searchPanel.hidden) return;
    const links = [...searchResults.querySelectorAll("a")];
    if (event.key === "Enter" && event.target === query) {
      links[0]?.click();
    }
    if ((event.key === "ArrowDown" || event.key === "ArrowUp") && links.length) {
      event.preventDefault();
      const current = links.indexOf(event.target);
      const next = event.key === "ArrowDown" ? Math.min(current + 1, links.length - 1) : current - 1;
      (links[next] ?? query).focus();
    }
  });
}

const redirects = {
  "#quickstart": "first-game.html",
  "#lifecycle": "scenes.html",
  "#showcase": "examples.html",
  "#browser-demo": "examples.html#browser-demo",
  "#targets": "platforms.html",
  "#verification": "cli.html#verify-the-sdk"
};
if (document.querySelector("[aria-current='page']")?.getAttribute("href") === "index.html" &&
    Object.hasOwn(redirects, location.hash)) {
  location.replace(redirects[location.hash]);
}
