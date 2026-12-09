const repository = "jolars/datamonger";
const installers = new Map([
  ["/install", "datamonger-installer.sh"],
  ["/install.ps1", "datamonger-installer.ps1"],
]);
const stableCliTag = /^datamonger-v\d+\.\d+\.\d+$/;
const availabilityPath = "/datasets/availability.json";
const availabilityUrl =
  `https://raw.githubusercontent.com/${repository}/refs/heads/automation/dataset-availability/availability.json`;

async function datasetAvailability(method) {
  try {
    const response = await fetch(availabilityUrl, {
      method,
      signal: AbortSignal.timeout(8000),
      cf: { cacheEverything: true, cacheTtlByStatus: { "200": 300, "400-599": 0 } },
    });
    if (response.ok) {
      return new Response(response.body, {
        headers: {
          "Content-Type": "application/json; charset=utf-8",
          "Cache-Control": "public, max-age=300",
        },
      });
    }
    if (response.status === 404) {
      return new Response(null, { status: 404, headers: { "Cache-Control": "no-store" } });
    }
  } catch (error) {
    console.error("Could not load the dataset availability report", error);
  }
  return new Response(null, { status: 502, headers: { "Cache-Control": "no-store" } });
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    const installer = installers.get(path);
    if (!installer && path !== availabilityPath) {
      return env.ASSETS.fetch(request);
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response(null, { status: 405, headers: { Allow: "GET, HEAD" } });
    }
    if (path === availabilityPath) {
      return datasetAvailability(request.method);
    }

    try {
      for (let page = 1; ; page += 1) {
        const response = await fetch(
          `https://api.github.com/repos/${repository}/releases?per_page=100&page=${page}`,
          {
            headers: {
              Accept: "application/vnd.github+json",
              "User-Agent": "datamonger.dev",
            },
            cf: { cacheEverything: true, cacheTtlByStatus: { "200": 300, "400-599": 0 } },
          },
        );
        if (!response.ok) {
          break;
        }

        const releases = await response.json();
        const release = releases.find(
          (candidate) =>
            !candidate.draft &&
            !candidate.prerelease &&
            stableCliTag.test(candidate.tag_name) &&
            candidate.assets.some((asset) => asset.name === installer),
        );
        if (release) {
          return new Response(null, {
            status: 302,
            headers: {
              Location: `https://github.com/${repository}/releases/download/${release.tag_name}/${installer}`,
              "Cache-Control": "public, max-age=300",
            },
          });
        }
        if (releases.length < 100) {
          return new Response("No stable CLI installer is available yet.\n", { status: 404 });
        }
      }
    } catch (error) {
      console.error("Could not look up CLI releases", error);
    }
    return new Response("Could not look up the CLI installer.\n", { status: 502 });
  },
};
