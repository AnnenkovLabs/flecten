import { createRequire } from "node:module";
import { isGithubName } from "../shared/update-settings.cjs";
import { parseUpdateUrl, updateError } from "./update-policy.mjs";
import {
  matchUpdateInfo,
  MAX_SIGNED_METADATA_BYTES,
  verifyUpdateManifest,
} from "./update-signature.mjs";

const require = createRequire(import.meta.url);
const { Provider, parseUpdateInfo } = require("electron-updater/out/providers/Provider.js");

const API_ROOT = "https://api.github.com";
const GITHUB_API_VERSION = "2022-11-28";
const USER_AGENT = "flecten-updater";
export const RELEASES_PAGE_SIZE = 5;
const MAX_RELEASE_PAGES = 5;
export const MAX_GITHUB_RELEASES_BYTES = 2 * 1024 * 1024;

class ResponseTooLargeError extends Error {
  constructor(label) {
    super(`${label} is too large.`);
    this.name = "ResponseTooLargeError";
  }
}

async function readBoundedBody(response, maxBytes, label) {
  if (response.url && !parseUpdateUrl(response.url)) {
    throw updateError("ERR_UPDATER_INSECURE_URL", `${label} redirect target must be https.`);
  }
  const contentLength = response.headers.get("content-length");
  if (contentLength !== null && contentLength.trim() !== "") {
    const declared = Number(contentLength);
    if (Number.isFinite(declared) && declared > maxBytes) {
      throw new ResponseTooLargeError(label);
    }
  }
  let length = 0;
  const chunks = [];
  for await (const chunk of response.body ?? []) {
    length += chunk.byteLength;
    if (length > maxBytes) throw new ResponseTooLargeError(label);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

async function readBoundedText(fetcher, url, headers, maxBytes, label) {
  const response = await fetcher(url, {
    headers,
    signal: AbortSignal.timeout(15_000),
    cache: "no-store",
  });
  if (!response.ok) throw updateError(`HTTP_ERROR_${response.status}`, `${label} unavailable (${response.status}).`);
  return readBoundedBody(response, maxBytes, label);
}

async function fetchGithubJson(fetcher, url, etagCache, { allowNotFound = false } = {}) {
  const key = url.toString();
  const cached = etagCache.get(key);
  const headers = {
    accept: "application/vnd.github+json",
    "x-github-api-version": GITHUB_API_VERSION,
    "user-agent": USER_AGENT,
    ...(cached ? { "if-none-match": cached.etag } : {}),
  };
  const response = await fetcher(url, {
    headers,
    signal: AbortSignal.timeout(15_000),
    cache: "no-store",
  });
  if (response.status === 304 && cached) return cached.data;
  if (allowNotFound && response.status === 404) return null;
  if (
    response.status === 429 ||
    (response.status === 403 && response.headers.get("x-ratelimit-remaining") === "0")
  ) {
    throw updateError(`HTTP_ERROR_${response.status}`, "GitHub API rate limit exceeded. Try again later.");
  }
  if (!response.ok) throw updateError(`HTTP_ERROR_${response.status}`, `GitHub releases response unavailable (${response.status}).`);
  const raw = await readBoundedBody(
    response,
    MAX_GITHUB_RELEASES_BYTES,
    "GitHub releases response",
  );
  const data = JSON.parse(raw);
  const etag = response.headers.get("etag");
  if (etag) {
    if (etagCache.size >= MAX_RELEASE_PAGES * 2) etagCache.clear();
    etagCache.set(key, { etag, data });
  }
  return data;
}

function validatedRelease(release) {
  if (
    !release ||
    typeof release !== "object" ||
    typeof release.tag_name !== "string" ||
    !release.tag_name
  ) {
    throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub release has no tag.");
  }
  if (typeof release.draft !== "boolean" || typeof release.prerelease !== "boolean") {
    throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub release has no draft or prerelease flag.");
  }
  const publishedAt =
    typeof release.published_at === "string" ? Date.parse(release.published_at) : NaN;
  if (!release.draft && !Number.isFinite(publishedAt)) {
    throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub release has no publish date.");
  }
  if (!Array.isArray(release.assets)) throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub release has no asset list.");
  const assets = release.assets.map((asset) => {
    if (
      !asset ||
      typeof asset.name !== "string" ||
      !asset.name ||
      typeof asset.browser_download_url !== "string"
    ) {
      throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub release asset is invalid.");
    }
    const url = parseUpdateUrl(asset.browser_download_url);
    if (!url) throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub asset download URL must be https.");
    return Object.freeze({ name: asset.name, url });
  });
  return Object.freeze({
    tag: release.tag_name,
    draft: release.draft,
    prerelease: release.prerelease,
    publishedAt: Number.isFinite(publishedAt) ? publishedAt : 0,
    assets: Object.freeze(assets),
  });
}

function validatedReleases(value) {
  if (!Array.isArray(value)) throw updateError("ERR_UPDATER_INVALID_RELEASE_FEED", "GitHub releases response is not a list.");
  return value.map(validatedRelease);
}

/** Newest published release by date; drafts never count, stable skips prereleases. */
export function latestRelease(releases, includePrerelease) {
  const candidates = releases.filter(
    (release) => !release.draft && (includePrerelease || !release.prerelease),
  );
  if (candidates.length === 0) return null;
  return candidates.reduce((best, release) =>
    release.publishedAt > best.publishedAt ? release : best,
  );
}

async function fetchLatestStableRelease(fetcher, root, owner, repo, etagCache) {
  const latestUrl = new URL(`${root}/repos/${owner}/${repo}/releases/latest`);
  const data = await fetchGithubJson(fetcher, latestUrl, etagCache, { allowNotFound: true });
  if (data === null) return null;
  const release = validatedRelease(data);
  if (release.draft || release.prerelease) return null;
  return release;
}

async function fetchLatestBetaRelease(fetcher, root, owner, repo, etagCache) {
  let pageSize = RELEASES_PAGE_SIZE;
  for (let page = 1; page <= MAX_RELEASE_PAGES; page += 1) {
    const listUrl = new URL(`${root}/repos/${owner}/${repo}/releases`);
    listUrl.searchParams.set("per_page", String(pageSize));
    listUrl.searchParams.set("page", String(page));
    let raw;
    try {
      raw = await fetchGithubJson(fetcher, listUrl, etagCache);
    } catch (error) {
      if (error instanceof ResponseTooLargeError && page === 1 && pageSize > 1) {
        pageSize = 1;
        page -= 1;
        continue;
      }
      throw error;
    }
    const releases = validatedReleases(raw);
    const candidate = latestRelease(releases, true);
    if (candidate) return candidate;
    if (releases.length < pageSize) return null;
  }
  return null;
}

function resolveChannelAssets(release, preferredChannel, fallbackChannel) {
  const candidates =
    fallbackChannel && fallbackChannel !== preferredChannel
      ? [preferredChannel, fallbackChannel]
      : [preferredChannel];
  for (const channel of candidates) {
    const metadataAsset = release.assets.find((asset) => asset.name === `${channel}.yml`);
    const manifestAsset = release.assets.find((asset) => asset.name === `${channel}.signed.json`);
    if (metadataAsset && manifestAsset) {
      return { channel, metadataAsset, manifestAsset };
    }
  }
  const channelFile = `${preferredChannel}.yml`;
  const manifestFile = `${preferredChannel}.signed.json`;
  const metadataAsset = release.assets.find((asset) => asset.name === channelFile);
  if (!metadataAsset) throw updateError("ERR_UPDATER_CHANNEL_FILE_NOT_FOUND", `Cannot find ${channelFile} in release ${release.tag}.`);
  throw updateError("ERR_UPDATER_CHANNEL_FILE_NOT_FOUND", `Cannot find ${manifestFile} in release ${release.tag}.`);
}

/**
 * GitHub Releases source: fetches the latest stable release directly or scans
 * small pages for beta releases, then verifies the signed manifest before any
 * artifact download, reusing electron-updater's checksum pipeline.
 */
export function githubUpdateProvider(publicKey, apiRoot = API_ROOT, fetcher = fetch) {
  const parsed = parseUpdateUrl(apiRoot);
  if (!parsed) throw new Error("GitHub API root must be https or loopback.");
  const root = new URL(parsed).origin;
  return class GitHubReleasesProvider extends Provider {
    #approved = null;
    #assets = null;
    #etagCache = new Map();

    constructor(options, updater, runtimeOptions) {
      // The storage behind a release asset answers one range per request.
      super({ ...runtimeOptions, isUseMultipleRangeRequest: false });
      if (!isGithubName(options.owner) || !isGithubName(options.repo)) {
        throw new Error("GitHub update source needs a valid owner and repository.");
      }
      this.owner = options.owner;
      this.repo = options.repo;
      this.updater = updater;
    }

    get channel() {
      const result = this.updater.channel;
      return result == null ? this.getDefaultChannelName() : this.getCustomChannelName(result);
    }

    async getLatestVersion() {
      this.#approved = null;
      this.#assets = null;
      const includePrerelease = this.updater.channel === "beta";
      const release = includePrerelease
        ? await fetchLatestBetaRelease(fetcher, root, this.owner, this.repo, this.#etagCache)
        : await fetchLatestStableRelease(fetcher, root, this.owner, this.repo, this.#etagCache);
      if (!release) {
        if (!includePrerelease) {
          const current =
            typeof this.updater?.currentVersion?.format === "function"
              ? this.updater.currentVersion.format()
              : typeof this.updater?.currentVersion === "string"
                ? this.updater.currentVersion
                : null;
          // No stable release published yet is "no update available", not a runtime error.
          if (current) return Object.freeze({ version: current, files: [] });
        }
        const qualifier = includePrerelease ? "" : "stable ";
        throw updateError(
          "ERR_UPDATER_NO_PUBLISHED_VERSIONS",
          `No published ${qualifier}releases in ${this.owner}/${this.repo}.`,
        );
      }
      const fallbackChannel =
        includePrerelease && !release.prerelease ? this.getDefaultChannelName() : null;
      const { channel, metadataAsset, manifestAsset } = resolveChannelAssets(
        release,
        this.channel,
        fallbackChannel,
      );
      const metadataUrl = new URL(metadataAsset.url);
      const metadataRaw = await readBoundedText(
        fetcher,
        metadataUrl,
        { "user-agent": USER_AGENT },
        MAX_SIGNED_METADATA_BYTES,
        "Update metadata",
      );
      const unsigned = parseUpdateInfo(metadataRaw, `${channel}.yml`, metadataUrl);
      const manifestRaw = await readBoundedText(
        fetcher,
        new URL(manifestAsset.url),
        { accept: "application/json", "user-agent": USER_AGENT },
        MAX_SIGNED_METADATA_BYTES,
        "Signed update metadata",
      );
      const envelope = JSON.parse(manifestRaw);
      const signed = verifyUpdateManifest(envelope, publicKey, channel);
      const info = matchUpdateInfo(unsigned, signed);
      const result = Object.freeze({ ...info, tag: release.tag });
      this.#approved = result;
      this.#assets = new Map(release.assets.map((asset) => [asset.name, asset.url]));
      return result;
    }

    resolveFiles(updateInfo) {
      if (!this.#approved || updateInfo !== this.#approved) {
        throw updateError("ERR_UPDATER_INVALID_SIGNATURE", "Update download requires verified signed metadata.");
      }
      return this.#approved.files.map((file) => {
        const url = this.#assets?.get(file.url);
        if (!url) throw updateError("ERR_UPDATER_ASSET_NOT_FOUND", `Release asset ${file.url} is missing.`);
        return { url: new URL(url), info: file };
      });
    }
  };
}
