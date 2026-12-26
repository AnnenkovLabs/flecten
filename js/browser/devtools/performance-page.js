// Runs in the page: "install" starts the observers, "collect" returns what they and the
// browser's own performance entries saw.
(command) => {
  const name = (node) => {
    if (!node?.tagName) return "(removed node)";
    const id = node.id ? `#${node.id}` : "";
    const classes = [...node.classList].slice(0, 2).map((part) => `.${part}`);
    const text = (node.getAttribute("alt") || node.textContent || "").trim().slice(0, 40);
    return `${node.tagName.toLowerCase()}${id}${classes.join("")}${text ? ` "${text}"` : ""}`;
  };
  if (!window.__flectenPerf) {
    const state = { lcp: null, shifts: [], events: [] };
    window.__flectenPerf = state;
    const observe = (type, take) => {
      new PerformanceObserver((list) => list.getEntries().forEach(take)).observe({
        type,
        buffered: true,
        durationThreshold: 16,
      });
    };
    observe("largest-contentful-paint", (entry) => {
      state.lcp = { time: entry.startTime, element: name(entry.element), url: entry.url };
    });
    observe("layout-shift", (entry) => {
      if (entry.hadRecentInput) return;
      state.shifts.push({
        time: entry.startTime,
        value: entry.value,
        sources: entry.sources.map((source) => {
          const from = source.previousRect;
          const to = source.currentRect;
          return `${name(source.node)} moved ${Math.round(to.x - from.x)},${Math.round(to.y - from.y)}px`;
        }),
      });
    });
    observe("event", (entry) => {
      if (entry.interactionId)
        state.events.push({
          id: entry.interactionId,
          type: entry.name,
          target: name(entry.target),
          duration: entry.duration,
          inputDelay: entry.processingStart - entry.startTime,
          processing: entry.processingEnd - entry.processingStart,
        });
    });
  }
  if (command === "install") return null;

  const state = window.__flectenPerf;
  const navigation = performance.getEntriesByType("navigation")[0];
  const resources = performance.getEntriesByType("resource");
  const paint = performance.getEntriesByName("first-contentful-paint")[0];
  const loaded = state.lcp?.url && resources.find((entry) => entry.name === state.lcp.url);

  let session = { value: 0, start: 0, last: 0, sources: [] };
  let worst = session;
  for (const shift of state.shifts) {
    if (shift.time - session.last > 1000 || shift.time - session.start > 5000)
      session = { value: 0, start: shift.time, last: shift.time, sources: [] };
    session.value += shift.value;
    session.last = shift.time;
    session.sources.push(
      ...shift.sources.map((source) => `${source} at ${Math.round(shift.time)}ms`),
    );
    if (session.value > worst.value) worst = session;
  }

  return {
    url: location.href,
    ttfb: navigation?.responseStart ?? 0,
    domContentLoaded: navigation?.domContentLoadedEventEnd ?? 0,
    load: navigation?.loadEventEnd ?? 0,
    fcp: paint?.startTime ?? null,
    lcp: state.lcp && {
      ...state.lcp,
      requestStart: loaded ? loaded.requestStart || loaded.startTime : null,
      responseEnd: loaded ? loaded.responseEnd : null,
    },
    cls: worst.value,
    shifts: worst.sources.slice(0, 8),
    interaction: state.events.reduce((a, b) => (a && a.duration >= b.duration ? a : b), null),
    renderBlocking: resources
      .filter((entry) => entry.renderBlockingStatus === "blocking")
      .map((entry) => ({ url: entry.name, duration: entry.duration, end: entry.responseEnd })),
    uncompressed: resources
      .filter(
        (entry) =>
          ["script", "link", "fetch", "xmlhttprequest", "css"].includes(entry.initiatorType) &&
          entry.encodedBodySize > 20000 &&
          entry.encodedBodySize === entry.decodedBodySize,
      )
      .map((entry) => ({ url: entry.name, bytes: entry.encodedBodySize })),
    oversized: [...document.images]
      .filter(
        (image) =>
          image.clientWidth > 0 && image.naturalWidth > image.clientWidth * devicePixelRatio * 2,
      )
      .slice(0, 5)
      .map(
        (image) => `${name(image)}: ${image.naturalWidth}px wide, shown at ${image.clientWidth}px`,
      ),
  };
};
