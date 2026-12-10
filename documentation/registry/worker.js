const releasePath = /^\/releases\/((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*))\/index\.json$/;

function errorResponse(status, headers = {}) {
  return new Response(null, {
    status,
    headers: { "Cache-Control": "no-store", ...headers },
  });
}

export default {
  async fetch(request, env) {
    const match = releasePath.exec(new URL(request.url).pathname);
    if (!match) {
      return errorResponse(404);
    }
    if (request.method !== "GET" && request.method !== "HEAD") {
      return errorResponse(405, { Allow: "GET, HEAD" });
    }

    const [, release] = match;
    const record = env.ZENODO_RECORDS?.[release];
    if (record !== undefined && (typeof record !== "string" || !/^[1-9][0-9]*$/.test(record))) {
      return errorResponse(502);
    }
    const url = record === undefined
      ? `https://github.com/jolars/datamonger/releases/download/registry-v${release}/index.json`
      : `https://zenodo.org/records/${record}/files/index.json?download=1`;

    let response;
    try {
      response = await fetch(url, {
        method: request.method,
        signal: AbortSignal.timeout(8000),
      });
    } catch (error) {
      console.error("Could not retrieve registry index", error);
      return errorResponse(502);
    }
    if (response.status !== 200) {
      return errorResponse(response.status === 404 ? 404 : 502);
    }
    return new Response(response.body, {
      headers: {
        "Content-Type": "application/json",
        "Cache-Control": "public, max-age=86400, immutable",
        "X-Robots-Tag": "noindex",
      },
    });
  },
};
