// Search, tag filter and enlarged pictures of the published website. Everything else works without
// this file.
(() => {
  "use strict";

  const MOST_RESULTS = 15;

  /** Creates an element. Texts are never read as HTML. */
  function create(tag, properties = {}, ...children) {
    const element = Object.assign(document.createElement(tag), properties);
    element.append(...children);
    return element;
  }

  for (const element of document.querySelectorAll("[data-without-js]")) element.hidden = true;
  for (const element of document.querySelectorAll("[data-with-js]")) element.hidden = false;

  setUpSearch();
  setUpFilter();
  setUpViewer();

  function setUpSearch() {
    const input = document.getElementById("search");
    const found = document.getElementById("found");
    if (!input || !found) return;
    const root = input.dataset.root;
    let index;
    let options = [];
    let active = -1;

    function loadIndex() {
      index ??= fetch(`${root}assets/search-index.json`)
        .then((response) => {
          if (!response.ok) throw new Error(`Status ${response.status}`);
          return response.json();
        })
        .catch((error) => {
          // Tries again when more is typed
          index = undefined;
          throw error;
        });
      return index;
    }

    function close() {
      found.hidden = true;
      input.setAttribute("aria-expanded", "false");
      activate(-1);
    }

    function activate(position) {
      options[active]?.setAttribute("aria-selected", "false");
      active = position;
      const option = options[active];
      if (option) {
        option.setAttribute("aria-selected", "true");
        option.scrollIntoView({ block: "nearest" });
        input.setAttribute("aria-activedescendant", option.id);
      } else {
        input.removeAttribute("aria-activedescendant");
      }
    }

    function view(entry, position) {
      const cover = create("span", { className: "cv" });
      if (entry.image) {
        cover.append(create("img", { src: root + entry.image, alt: "", loading: "lazy" }));
      } else {
        const none = create("span", { className: "none" });
        none.dataset.letter = ([...entry.title][0] ?? "?").toUpperCase();
        cover.append(none);
      }
      const detail = [entry.kind, entry.subtitle].filter(Boolean).join(" · ");
      const link = create(
        "a",
        { id: `found-${position}`, href: root + entry.url, tabIndex: -1 },
        cover,
        create("span", {}, create("b", {}, entry.title), " ", create("small", {}, detail))
      );
      link.setAttribute("role", "option");
      link.setAttribute("aria-selected", "false");
      // A photo or wish on the open page is only another place on it
      link.addEventListener("click", close);
      return link;
    }

    const message = (text) => {
      const element = create("p", {}, text);
      element.setAttribute("role", "status");
      return element;
    };

    async function search() {
      const typed = () => input.value.trim().toLowerCase();
      if (!typed()) return close();
      let entries;
      try {
        entries = await loadIndex();
      } catch {
        entries = undefined;
      }
      // More may have been typed, or the field left, while the index was loading
      const term = typed();
      if (!term || document.activeElement !== input) return close();
      const contains = (text) => text.toLowerCase().includes(term);
      const inTitle = entries?.filter((entry) => contains(entry.title));
      const elsewhere = entries?.filter(
        (entry) => !contains(entry.title) && [entry.subtitle, ...entry.tags].some(contains)
      );
      const matches = entries && [...inTitle, ...elsewhere];
      activate(-1);
      options = (matches ?? []).slice(0, MOST_RESULTS).map(view);
      const list = create("div", { id: "found-list" }, ...options);
      list.setAttribute("role", "listbox");
      list.setAttribute("aria-label", "Search results");
      found.replaceChildren(list);
      if (!matches) {
        found.append(message("The search could not be loaded. Type again to retry."));
      } else if (matches.length === 0) {
        found.append(message(`Nothing found for “${input.value.trim()}”.`));
      } else if (matches.length > options.length) {
        found.append(message(`These are the first ${options.length} of ${matches.length} results.`));
      }
      found.hidden = false;
      found.scrollTop = 0;
      input.setAttribute("aria-expanded", "true");
    }

    input.addEventListener("input", search);
    input.addEventListener("focus", search);
    input.addEventListener("keydown", (event) => {
      if (event.isComposing) return;
      if (event.key === "Escape") {
        if (found.hidden) input.value = "";
        else close();
        event.preventDefault();
      } else if (found.hidden || options.length === 0) {
        return;
      } else if (event.key === "ArrowDown") {
        activate((active + 1) % options.length);
        event.preventDefault();
      } else if (event.key === "ArrowUp") {
        activate((active <= 0 ? options.length : active) - 1);
        event.preventDefault();
      } else if (event.key === "Enter") {
        options[Math.max(active, 0)].click();
        event.preventDefault();
      }
    });
    // Keeps the field focused, so that the list is still open when the click arrives
    found.addEventListener("mousedown", (event) => event.preventDefault());
    input.addEventListener("blur", close);
  }

  function setUpFilter() {
    const filter = document.querySelector("[data-filter]");
    if (!filter) return;
    const items = [...document.querySelectorAll("[data-tags]")];
    const tags = new Map(items.map((item) => [item, JSON.parse(item.dataset.tags)]));
    filter.addEventListener("click", (event) => {
      const chosen = event.target.closest("button");
      if (!chosen) return;
      for (const button of filter.querySelectorAll("button")) {
        button.setAttribute("aria-pressed", String(button === chosen));
      }
      const tag = chosen.dataset.tag;
      for (const item of items) {
        item.hidden = tag !== undefined && !tags.get(item).includes(tag);
      }
    });
  }

  function setUpViewer() {
    const pictures = [...document.querySelectorAll("a[data-view]")];
    if (pictures.length === 0) return;
    let shown = 0;
    let swipeStart;

    const title = create("h2", { id: "viewer-title" });
    const image = create("img", { draggable: false });
    const about = create("p", { className: "viewer-about" });
    const place = create("span", {});
    place.setAttribute("aria-live", "polite");
    const button = (text, className, onclick) =>
      create("button", { type: "button", className, onclick }, text);
    const closeButton = button("×", "btn close", () => viewer.close());
    closeButton.setAttribute("aria-label", "Close");
    const nav = create(
      "div",
      { className: "viewer-nav", hidden: pictures.length < 2 },
      button("Previous", "btn", () => step(-1)),
      place,
      button("Next", "btn", () => step(1))
    );
    const viewer = create(
      "dialog",
      { className: "viewer" },
      create("div", {}, title, closeButton, image, about, nav)
    );
    viewer.setAttribute("aria-labelledby", "viewer-title");
    document.body.append(viewer);

    function show(position) {
      shown = position;
      const { title: name, about: text } = pictures[shown].dataset;
      title.textContent = name;
      image.src = pictures[shown].href;
      image.alt = name;
      about.textContent = text ?? "";
      about.hidden = !text;
      place.textContent = `${shown + 1} of ${pictures.length}`;
    }

    const step = (by) => show((shown + by + pictures.length) % pictures.length);

    pictures.forEach((picture, position) =>
      picture.addEventListener("click", (event) => {
        // Opens the file in another tab as usual
        if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        show(position);
        viewer.showModal();
      })
    );
    viewer.addEventListener("click", (event) => {
      if (event.target === viewer) viewer.close();
    });
    viewer.addEventListener("close", () => image.removeAttribute("src"));
    // On the document, because a click on the picture takes the focus out of the viewer
    document.addEventListener("keydown", (event) => {
      if (!viewer.open) return;
      if (event.key === "ArrowLeft") step(-1);
      else if (event.key === "ArrowRight") step(1);
      else return;
      event.preventDefault();
    });
    image.addEventListener("pointerdown", (event) => {
      swipeStart = event.isPrimary ? event.clientX : undefined;
    });
    image.addEventListener("pointercancel", () => {
      swipeStart = undefined;
    });
    image.addEventListener("pointerup", (event) => {
      const distance = event.clientX - (swipeStart ?? event.clientX);
      swipeStart = undefined;
      if (Math.abs(distance) > 50) step(distance > 0 ? -1 : 1);
    });
  }
})();
