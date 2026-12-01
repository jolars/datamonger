"""Install the catalog data, dependencies, and shared markup."""

import argparse
import json
from contextlib import suppress
from functools import partial
from html import escape
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from shutil import copy2


def install(documentation: Path) -> None:
    """Install the catalog assets and shared head markup after rendering."""
    site = documentation / "site"
    pages = sorted(site.rglob("*.html"))
    if not pages:
        raise SystemExit("Build documentation/site before installing public assets.")
    generated = documentation / "generated/datasets"
    if not (generated / "catalog.json").is_file():
        raise SystemExit(
            "Generate the dataset catalog with python tools/dm_catalog.py."
        )
    catalog = json.loads((generated / "catalog.json").read_bytes())
    digest = escape(catalog["registry"]["index_sha256"])
    dataset_pages = {
        site
        / "datasets"
        / entry["source"]
        / entry["name"]
        / f"{entry['version']}.html": entry["id"]
        for entry in catalog["datasets"]
    }
    minisearch = documentation / "node_modules/minisearch"
    if not (minisearch / "dist/es/index.js").is_file():
        raise SystemExit(
            "Install website dependencies with npm ci --prefix documentation."
        )

    markup = (documentation / "head.html").read_text(encoding="utf-8")
    start = "<!-- Datamonger shared head -->"
    end = "<!-- End Datamonger shared head -->"
    block = f"{start}\n{markup}{end}\n"
    for page in pages:
        html = page.read_text(encoding="utf-8")
        if start in html:
            before, rest = html.split(start, 1)
            _, after = rest.split(end, 1)
            html = before + after.removeprefix("\n")
        if "</head>" not in html:
            raise ValueError(f"Missing </head> in {page}")
        html = html.replace("</head>", block + "</head>", 1)
        if page in dataset_pages and "data-availability-id=" not in html:
            if "</h1>" not in html:
                raise ValueError(f"Missing dataset title in {page}")
            status = (
                f'<p class="catalog-status" hidden data-index-sha256="{digest}" '
                f'data-availability-id="{escape(dataset_pages[page])}"></p>'
            )
            html = html.replace("</h1>", "</h1>" + status, 1)
        page.write_text(html, encoding="utf-8")

    copy2(minisearch / "dist/es/index.js", site / "minisearch.js")
    copy2(minisearch / "LICENSE.txt", site / "minisearch.LICENSE.txt")
    for metadata in generated.rglob("*.json"):
        if metadata.name.startswith("."):
            continue
        target = site / "datasets" / metadata.relative_to(generated)
        target.parent.mkdir(parents=True, exist_ok=True)
        copy2(metadata, target)
    print(f"Installed catalog files and shared head markup in {len(pages)} pages.")


class PreviewHandler(SimpleHTTPRequestHandler):
    """Resolve the clean page URLs used by the deployed static site."""

    def translate_path(self, path: str) -> str:
        target = super().translate_path(path)
        if not Path(target).exists() and Path(target + ".html").is_file():
            return target + ".html"
        return target


def serve(documentation: Path, port: int) -> None:
    """Preview the completed files, including assets installed after rendering."""
    handler = partial(PreviewHandler, directory=str(documentation / "site"))
    with ThreadingHTTPServer(("127.0.0.1", port), handler) as server:
        print(f"Serving http://127.0.0.1:{server.server_port}", flush=True)
        with suppress(KeyboardInterrupt):
            server.serve_forever()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--serve", action="store_true", help="preview the completed site"
    )
    parser.add_argument("--port", type=int, default=8001)
    arguments = parser.parse_args()
    documentation = Path(__file__).resolve().parents[1] / "documentation"
    install(documentation)
    if arguments.serve:
        serve(documentation, arguments.port)


if __name__ == "__main__":
    main()
