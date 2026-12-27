// The password of a proxy that the environment names. There is no window to ask for one.

const VARIABLES = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy"];
const PRIME_MS = 15_000;

function proxies(env) {
  return VARIABLES.flatMap((name) => {
    const value = env[name]?.trim();
    if (!value) return [];
    const url = URL.parse(value.includes("://") ? value : `http://${value}`);
    return url?.username ? [url] : [];
  });
}

/** `[name, password]` when a variable names this very proxy, else null. */
export function proxyCredentials(authInfo, env = process.env) {
  if (!authInfo?.isProxy) return null;
  const url = proxies(env).find((one) =>
    one.hostname.replace(/^\[|\]$/g, "").toLowerCase() === String(authInfo.host).toLowerCase() &&
    Number(one.port || (one.protocol === "https:" ? 443 : 80)) === authInfo.port);
  return url ? [decodeURIComponent(url.username), decodeURIComponent(url.password)] : null;
}

/** For the `login` event of the app, which only windows raise. */
export function registerProxyLogin(app, env = process.env) {
  app.on("login", (event, _contents, _details, authInfo, callback) => {
    const found = proxyCredentials(authInfo, env);
    if (!found) return;
    event.preventDefault();
    callback(...found);
  });
}

// `net.fetch` cannot be asked for a password. A request that can, sent first, leaves the answer in
// the cache of the session, where `net.fetch` finds it.
function prime(net, url) {
  return new Promise((resolve) => {
    const request = net.request({ method: "HEAD", url: String(url) });
    const done = () => {
      clearTimeout(timer);
      resolve();
    };
    const timer = setTimeout(() => {
      request.abort();
      done();
    }, PRIME_MS);
    request.on("login", (authInfo, callback) => callback(...(proxyCredentials(authInfo) ?? [])));
    request.on("response", (response) => {
      response.on("data", () => {});
      done();
    });
    request.on("error", done);
    request.end();
  });
}

export function proxiedFetch(net, env = process.env) {
  return async (url, init) => {
    if (proxies(env).length) await prime(net, url);
    return net.fetch(url, init);
  };
}
