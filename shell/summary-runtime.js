(() => {
  const TYPE = "flecten-summary";
  const VERSION = 1;
  const SVG = "http://www.w3.org/2000/svg";
  const root = document.getElementById("summary-root");
  if (!root) return;
  const VOID = new Set("area br col embed hr img input link meta param source track wbr".split(" "));
  const RAW = new Set(
    "script style textarea title xmp iframe noembed noframes noscript".split(" "),
  );
  const SKIP = new Set("base link meta".split(" "));
  const ANIMATE = new Set(
    "p h1 h2 h3 h4 h5 h6 li td th pre blockquote figcaption dd dt img".split(" "),
  );
  const decoder = document.createElement("textarea");
  const reduced =
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  let stack = [{ el: root, name: "#root" }];
  let svgDepth = 0;
  let contentSent = false;
  let lastHeight = -1;
  let scheduled = false;
  let reportRaf = 0;
  let reportTimer = 0;
  let finished = false;
  let touched = false;
  const scriptTypes = new WeakMap();
  const interactions = createSummaryInteractions(root);

  const post = (message) => {
    parent.postMessage(Object.assign({ type: TYPE, version: VERSION }, message), "*");
  };
  const decode = (value) => {
    decoder.innerHTML = value;
    return decoder.value;
  };
  const current = () => stack[stack.length - 1].el;
  const report = () => {
    if (scheduled) return;
    scheduled = true;
    const measure = () => {
      scheduled = false;
      if (reportRaf) {
        cancelAnimationFrame(reportRaf);
        reportRaf = 0;
      }
      if (reportTimer) {
        clearTimeout(reportTimer);
        reportTimer = 0;
      }
      const rectHeight =
        root.childNodes.length === 0
          ? 0
          : Math.max(
              document.body.getBoundingClientRect().height,
              root.getBoundingClientRect().height,
            );
      const height = Math.ceil(
        rectHeight > 0 || root.childNodes.length === 0
          ? rectHeight
          : document.documentElement.scrollHeight,
      );
      if (height === lastHeight) return;
      lastHeight = height;
      post({ kind: "height", height });
    };
    reportRaf = requestAnimationFrame(measure);
    reportTimer = setTimeout(measure, 16);
  };
  const reveal = (element) => {
    if (reduced || typeof element.animate !== "function") return;
    if (!ANIMATE.has(element.localName) || element.namespaceURI === SVG) return;
    const compact = root.classList.contains("is-status");
    element.animate(
      [
        {
          opacity: 0,
          transform: compact ? "translateY(4px)" : "translateY(10px)",
          filter: "blur(4px)",
        },
        { opacity: 1, transform: "translateY(0)", filter: "blur(0px)" },
      ],
      {
        duration: compact ? 220 : 320,
        easing: "cubic-bezier(0.16, 1, 0.3, 1)",
        fill: "both",
      },
    );
  };
  const tabContainer = (tab) =>
    tab.closest("[data-tabs]") ||
    tab.closest('[role="tablist"]')?.parentElement ||
    tab.parentElement;
  const activateTab = (container, tab, focus) => {
    const tabs = Array.from(container.querySelectorAll('[role="tab"]'));
    const panels = Array.from(container.querySelectorAll('[role="tabpanel"]'));
    const target = tab.getAttribute("data-tab-target") || tab.getAttribute("aria-controls") || "";
    for (const item of tabs) {
      const selected = item === tab;
      item.setAttribute("aria-selected", selected ? "true" : "false");
      item.setAttribute("tabindex", selected ? "0" : "-1");
    }
    for (const panel of panels) panel.hidden = panel.id !== target;
    if (focus) tab.focus();
    report();
  };
  const initTabs = () => {
    const groups = new Set();
    for (const tab of Array.from(root.querySelectorAll('[role="tab"]'))) {
      const container = tabContainer(tab);
      if (container) groups.add(container);
    }
    for (const container of groups) {
      const tabs = Array.from(container.querySelectorAll('[role="tab"]'));
      if (tabs.length === 0) continue;
      const active = tabs.find((tab) => tab.getAttribute("aria-selected") === "true") || tabs[0];
      if (active) activateTab(container, active, false);
    }
  };
  const onClick = (event) => {
    const element = event.target instanceof Element ? event.target : null;
    if (!element) return;
    const link = element.closest("a[href]");
    if (link) {
      event.preventDefault();
      const payload = link.getAttribute("href") || "";
      if (payload.length > 0 && payload.length <= 4000) {
        interactions.sendAction(event, "navigate", payload);
      }
      return;
    }
    const tab = element.closest('[role="tab"]');
    if (tab) {
      const container = tabContainer(tab);
      if (container) {
        event.preventDefault();
        activateTab(container, tab, false);
      }
      return;
    }
    if (finished && globalThis.summaryKit?.click(element)) {
      event.preventDefault();
      report();
      return;
    }
    const action = element.closest("[data-summary-action]");
    if (!action) return;
    const name = action.getAttribute("data-summary-action");
    if (name !== "copy" && name !== "navigate") return;
    if (action.matches(":disabled, [aria-disabled='true']")) return;
    const payload = action.getAttribute("data-summary-payload") || "";
    if (payload.length === 0 || payload.length > 4000) return;
    event.preventDefault();
    interactions.sendAction(event, name, payload);
  };
  const onKeydown = (event) => {
    const element = event.target instanceof Element ? event.target : null;
    const tab = element?.closest('[role="tab"]');
    if (!tab) return;
    const container = tabContainer(tab);
    if (!container) return;
    const tabs = Array.from(container.querySelectorAll('[role="tab"]'));
    const index = tabs.indexOf(tab);
    if (index < 0) return;
    let next = -1;
    if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
    else if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    if (next < 0) return;
    event.preventDefault();
    const target = tabs[next];
    if (target) activateTab(container, target, true);
  };
  const applyScale = (value, textScale, codeFontSize, variant) => {
    if (typeof value === "number" && Number.isFinite(value) && value >= 0.5 && value <= 2) {
      root.style.setProperty("--summary-scale", String(value));
    }
    if (
      typeof textScale === "number" &&
      Number.isFinite(textScale) &&
      textScale >= 0.5 &&
      textScale <= 2
    ) {
      root.style.setProperty("--text-scale", String(textScale));
    }
    if (
      typeof codeFontSize === "number" &&
      Number.isFinite(codeFontSize) &&
      codeFontSize >= 10 &&
      codeFontSize <= 24
    ) {
      root.style.setProperty("--code-font-size", `${codeFontSize}px`);
    }
    if (variant === "status" || variant === "summary") {
      root.classList.toggle("is-status", variant === "status");
    }
    report();
  };
  const configure = (css) => {
    let style = document.getElementById("summary-theme");
    if (!style) {
      style = document.createElement("style");
      style.id = "summary-theme";
      document.head.appendChild(style);
    }
    style.textContent = String(css || "");
    report();
  };
  const reset = () => {
    root.replaceChildren();
    stack = [{ el: root, name: "#root" }];
    svgDepth = 0;
    contentSent = false;
    touched = false;
    lastHeight = -1;
    finished = false;
    interactions.reset();
    report();
  };
  const open = (token) => {
    const original = String(token.name || "");
    const name = original.toLowerCase();
    if (!name || name.charAt(0) === "#" || SKIP.has(name)) return;
    if (name === "html" || name === "head" || name === "body") return;
    let element;
    if (svgDepth > 0 || name === "svg") {
      element = document.createElementNS(SVG, original);
    } else {
      element = document.createElement(original);
    }
    if (token.attrs) {
      for (const pair of token.attrs) {
        if (!Array.isArray(pair) || pair.length < 2) continue;
        const attr = String(pair[0] || "");
        if (!attr || attr.charAt(0) === " " || attr.indexOf("=") >= 0) continue;
        try {
          element.setAttribute(attr, decode(String(pair[1] == null ? "" : pair[1])));
        } catch {
          // Invalid attribute names from the model are ignored.
        }
      }
    }
    if (name === "script") {
      scriptTypes.set(element, element.getAttribute("type") || "");
      // A connected empty script executes when its streamed text is appended. Keep it
      // inert until finish(), otherwise runScripts() executes the model's code twice.
      element.setAttribute("type", "application/x-flecten-pending");
    }
    current().appendChild(element);
    if (!token.selfClosing && !VOID.has(name)) {
      if (name === "svg") svgDepth += 1;
      stack.push({ el: element, name });
    }
    if (!RAW.has(name) && name !== "template") reveal(element);
    if (!contentSent && name === "img") {
      contentSent = true;
      post({ kind: "content" });
    }
  };
  const close = (token) => {
    const name = String(token.name || "").toLowerCase();
    if (!name) return;
    for (let index = stack.length - 1; index > 0; index -= 1) {
      if (stack[index].name !== name) continue;
      const removed = stack.splice(index);
      for (const entry of removed) {
        if (entry.name === "svg") svgDepth = Math.max(0, svgDepth - 1);
      }
      break;
    }
  };
  const text = (token) => {
    const value = String(token.value == null ? "" : token.value);
    if (!value) return;
    current().appendChild(document.createTextNode(token.raw === true ? value : decode(value)));
    if (!contentSent && token.raw !== true && value.trim().length > 0) {
      contentSent = true;
      post({ kind: "content" });
    }
  };
  const runScripts = () => {
    for (const script of Array.from(root.querySelectorAll("script"))) {
      const type = (scriptTypes.get(script) ?? script.getAttribute("type") ?? "").trim().toLowerCase();
      if (type && type !== "text/javascript" && type !== "module" && type !== "application/javascript") {
        continue;
      }
      if (script.hasAttribute("src")) continue;
      const copy = document.createElement("script");
      if (type) copy.setAttribute("type", type);
      copy.textContent = script.textContent || "";
      script.replaceWith(copy);
    }
  };
  const finish = (nextGeneration) => {
    if (finished) return;
    interactions.start(nextGeneration);
    finished = true;
    stack = [{ el: root, name: "#root" }];
    svgDepth = 0;
    globalThis.summaryKit?.prepare(root);
    runScripts();
    initTabs();
    // A card drawn only from attributes has no streamed words, and it would stay a placeholder.
    if (!contentSent && root.childNodes.length > 0) {
      contentSent = true;
      post({ kind: "content" });
    }
    report();
  };
  const applyFind = (query, matchCase, activeOccurrence) => {
    if (typeof CSS === "undefined" || !("highlights" in CSS) || typeof Highlight === "undefined") {
      return;
    }
    const textQuery = typeof query === "string" ? query : "";
    if (!textQuery || textQuery.trim().length === 0) {
      CSS.highlights.delete("flecten-find");
      CSS.highlights.delete("flecten-find-current");
      return;
    }
    const needle = matchCase ? textQuery : textQuery.toLowerCase();
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const ranges = [];
    let currentNode = walker.nextNode();
    while (currentNode) {
      const parent = currentNode.parentElement;
      if (
        parent &&
        !parent.closest("[hidden], script, style, template, .code-copy, [aria-hidden='true']")
      ) {
        const raw = currentNode.data;
        const hay = matchCase ? raw : raw.toLowerCase();
        if (hay.length === raw.length) {
          let cursor = 0;
          let found = hay.indexOf(needle, cursor);
          while (found >= 0) {
            const range = document.createRange();
            range.setStart(currentNode, found);
            range.setEnd(currentNode, found + needle.length);
            ranges.push(range);
            cursor = found + needle.length;
            found = hay.indexOf(needle, cursor);
          }
        }
      }
      currentNode = walker.nextNode();
    }
    const index =
      typeof activeOccurrence === "number" && activeOccurrence >= 0 && ranges.length > 0
        ? Math.min(activeOccurrence, ranges.length - 1)
        : -1;
    const active = index >= 0 ? ranges[index] : null;
    const passive = active ? ranges.filter((r) => r !== active) : ranges;
    if (passive.length > 0) CSS.highlights.set("flecten-find", new Highlight(...passive));
    else CSS.highlights.delete("flecten-find");
    if (active) {
      CSS.highlights.set("flecten-find-current", new Highlight(active));
      const rect = active.getBoundingClientRect();
      post({ kind: "find-rect", top: rect.top, bottom: rect.bottom });
    } else {
      CSS.highlights.delete("flecten-find-current");
    }
  };

  addEventListener("message", (event) => {
    if (!event.isTrusted || event.source !== parent) return;
    const data = event.data;
    if (!data || data.type !== TYPE || data.version !== VERSION) return;
    if (data.kind === "config") {
      interactions.attach(event.ports[0]);
      applyScale(data.scale, data.textScale, data.codeFontSize, data.variant);
      configure(data.css);
      return;
    }
    if (data.kind === "scale") {
      applyScale(data.scale, data.textScale, data.codeFontSize, data.variant);
      return;
    }
    if (data.kind === "theme") {
      configure(data.css);
      return;
    }
    if (data.kind === "find") {
      applyFind(data.query, Boolean(data.matchCase), data.activeOccurrence);
      return;
    }
    if (data.kind === "reset") {
      reset();
      return;
    }
    if (data.kind === "append" && Array.isArray(data.tokens)) {
      for (const token of data.tokens) {
        if (!token || typeof token !== "object") continue;
        if (token.kind === "open") open(token);
        else if (token.kind === "close") close(token);
        else if (token.kind === "text") text(token);
      }
      report();
      return;
    }
    if (data.kind === "finish") finish(data.generation);
  });

  // Once touched, the card holds state that drawing it again would lose.
  for (const name of ["pointerdown", "keydown"]) {
    root.addEventListener(name, (event) => {
      if (touched || !event.isTrusted) return;
      touched = true;
      post({ kind: "touched" });
    });
  }
  root.addEventListener("click", onClick);
  root.addEventListener("keydown", onKeydown);
  root.addEventListener("input", (event) => {
    if (event.target instanceof Element && globalThis.summaryKit?.input(event.target)) report();
  });
  if (typeof ResizeObserver === "function") {
    const observer = new ResizeObserver(report);
    observer.observe(document.documentElement);
    observer.observe(root);
  }
  addEventListener("load", () => {
    report();
    post({ kind: "ready" });
  });
  post({ kind: "ready" });
})();
