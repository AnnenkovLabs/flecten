// Runs in the page: finds accessibility, SEO and best-practice faults of the current document.
() => {
  const found = [];
  const selector = (element) => {
    const parts = [];
    for (let node = element; node && parts.length < 3; node = node.parentElement) {
      if (node.id) {
        parts.unshift(`#${CSS.escape(node.id)}`);
        break;
      }
      const tag = node.tagName.toLowerCase();
      const same = node.parentElement
        ? [...node.parentElement.children].filter((child) => child.tagName === node.tagName)
        : [];
      parts.unshift(same.length > 1 ? `${tag}:nth-of-type(${same.indexOf(node) + 1})` : tag);
    }
    return parts.join(" > ");
  };
  const add = (rule, element, note = "") =>
    found.push({ rule, where: element ? selector(element) : "", note });
  const all = (query) => [...document.querySelectorAll(query)];
  const visible = (element) =>
    element.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const hidden = (element) => element.closest("[aria-hidden=true]") !== null;
  const text = (id) => document.getElementById(id)?.textContent.trim() ?? "";
  const named = (element) =>
    Boolean(
      element.getAttribute("aria-label")?.trim() ||
        element.getAttribute("aria-labelledby")?.split(" ").some(text) ||
        element.getAttribute("title")?.trim() ||
        element.textContent.trim() ||
        element.querySelector("img[alt]:not([alt=''])") ||
        element.querySelector("svg title") ||
        (element.tagName === "INPUT" && element.value),
    );

  for (const element of all(
    "button, a[href], [role=button], [role=link], input[type=button], input[type=submit]",
  ))
    if (visible(element) && !hidden(element) && !named(element)) add("control-name", element);
  for (const image of all("img:not([alt]), input[type=image]:not([alt])"))
    if (!hidden(image)) add("image-alt", image);
  for (const field of all(
    "input:not([type=hidden]):not([type=button]):not([type=submit]):not([type=reset]):not([type=image]), select, textarea",
  ))
    if (
      visible(field) &&
      !field.labels?.length &&
      !field.getAttribute("aria-label") &&
      !field.getAttribute("aria-labelledby") &&
      !field.getAttribute("title")
    )
      add("field-label", field, field.getAttribute("placeholder") ? "only a placeholder" : "");

  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const rgba = (color) => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = color;
    context.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
    return [r, g, b, a / 255];
  };
  const over = (top, bottom) => [
    ...[0, 1, 2].map((i) => top[i] * top[3] + bottom[i] * (1 - top[3])),
    1,
  ];
  const background = (element) => {
    const layers = [];
    for (let node = element; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      // A picture or gradient behind the text cannot be judged from colours.
      if (style.backgroundImage !== "none") return null;
      const color = rgba(style.backgroundColor);
      if (color[3] > 0) layers.push(color);
      if (color[3] === 1) break;
    }
    return layers.reduceRight((under, layer) => over(layer, under), [255, 255, 255, 1]);
  };
  const luminance = (color) => {
    const [r, g, b] = color.slice(0, 3).map((value) => {
      const part = value / 255;
      return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const hex = (color) =>
    `#${color
      .slice(0, 3)
      .map((value) => Math.round(value).toString(16).padStart(2, "0"))
      .join("")}`;
  const elements = all("body *").slice(0, 5000);
  for (const element of elements) {
    const own = [...element.childNodes].some(
      (node) => node.nodeType === 3 && node.textContent.trim(),
    );
    if (!own || !visible(element) || element.closest(":disabled") || hidden(element)) continue;
    const behind = background(element);
    if (!behind) continue;
    const style = getComputedStyle(element);
    const color = over(rgba(style.color), behind);
    const [light, dark] = [luminance(color), luminance(behind)].sort((a, b) => b - a);
    const ratio = (light + 0.05) / (dark + 0.05);
    const size = Number.parseFloat(style.fontSize);
    const needed = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700) ? 3 : 4.5;
    if (ratio < needed)
      add(
        "contrast",
        element,
        `${ratio.toFixed(2)}:1, ${hex(color)} on ${hex(behind)}, needs ${needed}:1`,
      );
  }

  let level = 0;
  for (const heading of all("h1, h2, h3, h4, h5, h6")) {
    const next = Number(heading.tagName[1]);
    if (next > level + 1)
      add("heading-order", heading, `h${next} after ${level ? `h${level}` : "no heading"}`);
    level = next;
  }
  if (!document.querySelector("main, [role=main]")) add("landmarks", null);
  if (!document.documentElement.lang) add("lang", null);
  if (!document.title.trim()) add("title", null);
  if (!document.querySelector("meta[name=description][content]:not([content=''])"))
    add("description", null);
  if (!document.querySelector("meta[name=viewport]")) add("viewport", null);
  const ids = new Set();
  for (const element of all("[id]")) {
    if (ids.has(element.id)) add("duplicate-id", element, element.id);
    ids.add(element.id);
  }
  const focusable = "a[href], button, input:not([type=hidden]), select, textarea, [tabindex]";
  for (const element of all(focusable)) {
    if (
      element.tabIndex < 0 ||
      element.disabled ||
      !element.checkVisibility({ visibilityProperty: true })
    )
      continue;
    if (hidden(element)) add("hidden-focus", element, "inside aria-hidden");
    else if (!visible(element)) add("hidden-focus", element, "fully transparent");
    else {
      const box = element.getBoundingClientRect();
      // Links inside a sentence are exempt from the size rule.
      const inline = getComputedStyle(element).display === "inline";
      if (!inline && box.width && (box.width < 24 || box.height < 24))
        add("target-size", element, `${Math.round(box.width)}x${Math.round(box.height)}px`);
    }
  }
  if (location.protocol === "https:")
    for (const element of all(
      "img[src^='http:'], script[src^='http:'], iframe[src^='http:'], link[rel=stylesheet][href^='http:'], form[action^='http:']",
    ))
      add("mixed-content", element);

  const reports = [];
  new ReportingObserver((list) => reports.push(...list), {
    types: ["deprecation"],
    buffered: true,
  }).observe();
  const links = [
    ...new Set(
      all("a[href]")
        .filter((link) => link.origin === location.origin && !link.hash)
        .map((link) => link.href),
    ),
  ];
  // Buffered reports arrive in a later task.
  return new Promise((resolve) => {
    setTimeout(() => {
      for (const report of reports)
        found.push({ rule: "deprecated-api", where: "", note: report.body.message });
      resolve({ found, links });
    }, 50);
  });
};
