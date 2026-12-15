const TV_VIDEO_CACHE_NAME = "antrian-tv-videos-v1";
const CACHED_VIDEOS_KEY = "antrian_tv_cached_videos";
const MAX_CACHED_VIDEOS = 2;

function hasCacheStorage(): boolean {
  return typeof window !== "undefined" && "caches" in window;
}

function readCachedList(): string[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(CACHED_VIDEOS_KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string" && item.length > 0) : [];
  } catch {
    return [];
  }
}

function writeCachedList(urls: string[]): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(CACHED_VIDEOS_KEY, JSON.stringify(urls));
  } catch {
    // Ignore storage quota errors
  }
}

export async function getCachedVideoBlobUrl(sourceUrl: string): Promise<string | null> {
  if (!sourceUrl || !hasCacheStorage()) return null;
  try {
    const cache = await window.caches.open(TV_VIDEO_CACHE_NAME);
    const match = await cache.match(sourceUrl);
    if (!match) return null;
    const blob = await match.blob();
    if (!blob || blob.size <= 0) {
      await cache.delete(sourceUrl);
      return null;
    }
    return URL.createObjectURL(blob);
  } catch {
    return null;
  }
}

export async function getLatestCachedVideo(
  excludeUrl?: string,
  failedUrls?: Set<string>,
): Promise<{ sourceUrl: string; blobUrl: string } | null> {
  const candidates = readCachedList().filter((item) => item !== excludeUrl && !failedUrls?.has(item));
  for (const candidate of candidates) {
    const blobUrl = await getCachedVideoBlobUrl(candidate);
    if (blobUrl) {
      return { sourceUrl: candidate, blobUrl };
    }
  }
  return null;
}

export async function pruneOldCachedVideos(keepUrls: string[]): Promise<void> {
  if (!hasCacheStorage()) return;
  const keepSet = new Set(keepUrls.slice(0, MAX_CACHED_VIDEOS));
  try {
    const cache = await window.caches.open(TV_VIDEO_CACHE_NAME);
    const keys = await cache.keys();
    await Promise.all(
      keys
        .filter((request) => !keepSet.has(new URL(request.url, window.location.origin).pathname + new URL(request.url, window.location.origin).search) && !keepSet.has(request.url))
        .map((request) => cache.delete(request)),
    );
  } catch {
    // Ignore cleanup failures
  }
}

export async function downloadAndCacheVideo(
  sourceUrl: string,
  fetchUrl: string,
  signal?: AbortSignal,
): Promise<string> {
  const response = await fetch(fetchUrl, { signal, cache: "no-store" });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`);
  }
  const contentType = (response.headers.get("content-type") ?? "").split(";")[0].trim().toLowerCase();
  if (contentType && !contentType.startsWith("video/") && contentType !== "application/octet-stream") {
    throw new Error(`Tipe konten bukan video (${contentType})`);
  }
  const blob = await response.blob();
  if (!blob || blob.size <= 0) {
    throw new Error("File video kosong");
  }

  if (hasCacheStorage()) {
    const cache = await window.caches.open(TV_VIDEO_CACHE_NAME);
    await cache.put(
      sourceUrl,
      new Response(blob, {
        status: 200,
        headers: { "Content-Type": blob.type || contentType || "video/mp4" },
      }),
    );
  }

  const nextList = [sourceUrl, ...readCachedList().filter((item) => item !== sourceUrl)].slice(0, MAX_CACHED_VIDEOS);
  writeCachedList(nextList);
  await pruneOldCachedVideos(nextList);

  return URL.createObjectURL(blob);
}
