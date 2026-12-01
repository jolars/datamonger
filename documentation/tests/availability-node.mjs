import assert from "node:assert/strict";
import { test } from "node:test";

import worker from "../worker.js";

const endpoint = "https://datamonger.dev/datasets/availability.json";

test("serves the report from the public automation branch", async (t) => {
  const report = { schema_version: 1, datasets: { "uci:iris@1": "reachable" } };
  t.mock.method(globalThis, "fetch", async (url, options) => {
    assert.equal(
      url,
      "https://raw.githubusercontent.com/jolars/datamonger/refs/heads/automation/dataset-availability/availability.json",
    );
    return options.method === "HEAD" ? new Response(null) : Response.json(report);
  });
  const response = await worker.fetch(new Request(endpoint), {});
  assert.equal(response.status, 200);
  assert.equal(response.headers.get("cache-control"), "public, max-age=300");
  assert.deepEqual(await response.json(), report);

  const head = await worker.fetch(new Request(endpoint, { method: "HEAD" }), {});
  assert.equal(head.status, 200);
  assert.equal(head.body, null);
});

test("reports a missing or temporarily unavailable feed without caching it", async (t) => {
  t.mock.method(globalThis, "fetch", async () => new Response(null, { status: 404 }));
  const request = new Request(endpoint);
  const absent = await worker.fetch(request, {});
  assert.equal(absent.status, 404);
  assert.equal(absent.headers.get("cache-control"), "no-store");

  fetch.mock.mockImplementation(async () => new Response(null, { status: 429 }));
  const throttled = await worker.fetch(request, {});
  assert.equal(throttled.status, 502);
  assert.equal(throttled.headers.get("cache-control"), "no-store");
});
