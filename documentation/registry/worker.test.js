import assert from "node:assert/strict";
import test from "node:test";
import worker from "./worker.js";

const index = '{ "release": "1.12.0" }\n';
const url = "https://registry.datamonger.dev/releases/1.12.0/index.json";

test("serves the exact published bytes from GitHub", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch", async () => new Response(index));
  const response = await worker.fetch(new Request(url), {});
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("Content-Type"), "application/json");
  assert.equal(response.headers.get("X-Robots-Tag"), "noindex");
  assert.equal(await response.text(), index);
  assert.equal(
    fetch.mock.calls[0].arguments[0],
    "https://github.com/jolars/datamonger/releases/download/registry-v1.12.0/index.json",
  );
});

test("uses a version-specific Zenodo record when configured", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch", async () => new Response(null));
  const response = await worker.fetch(new Request(url, { method: "HEAD" }), {
    ZENODO_RECORDS: { "1.12.0": "123456" },
  });
  assert.equal(response.status, 200);
  assert.equal(response.body, null);
  const [origin, options] = fetch.mock.calls[0].arguments;
  assert.equal(origin, "https://zenodo.org/records/123456/files/index.json?download=1");
  assert.equal(options.method, "HEAD");
});

test("only fetches a recognized path with a supported method and valid record ID", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch");
  const invalidPath = url.replace("1.12.0", "01.12.0");
  assert.equal((await worker.fetch(new Request(invalidPath), {})).status, 404);
  const post = await worker.fetch(new Request(url, { method: "POST" }), {});
  assert.equal(post.status, 405);
  assert.equal(post.headers.get("Allow"), "GET, HEAD");
  const invalidRecord = await worker.fetch(new Request(url), {
    ZENODO_RECORDS: { "1.12.0": "../other" },
  });
  assert.equal(invalidRecord.status, 502);
  assert.equal(fetch.mock.callCount(), 0);
});

test("returns uncached errors for failed upstream requests", async (t) => {
  const fetch = t.mock.method(globalThis, "fetch", async () => new Response(null, { status: 404 }));
  const notFound = await worker.fetch(new Request(url), {});
  assert.equal(notFound.status, 404);
  assert.equal(notFound.headers.get("Cache-Control"), "no-store");
  fetch.mock.mockImplementation(async () => new Response(null, { status: 503 }));
  const unavailable = await worker.fetch(new Request(url), {});
  assert.equal(unavailable.status, 502);
  assert.equal(unavailable.headers.get("Cache-Control"), "no-store");
});
