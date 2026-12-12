# Validate Collection History

Run from the repository root in its devenv shell. The normal index check
validates existing release snapshots. To check changes to the collection
against published history, build a temporary release with a sequence after
every historical release. The build validates the index and enforces dataset
identity and release evolution rules.

```bash
uv run --project packages/python python - <<'PY'
from pathlib import Path
import shutil
import sys
import tempfile

import yaml

root = Path.cwd()
sys.path.insert(0, str(root / "tools"))
import dm_index

with tempfile.TemporaryDirectory(prefix="dm-collection-check-") as directory:
    staging = Path(directory)
    for relative in ("registry", "spec/schema"):
        shutil.copytree(root / relative, staging / relative)
    releases = staging / "registry/releases"
    sequence = max(
        dm_index.load_yaml(path)["sequence"]
        for path in releases.glob("*/release.yaml")
    ) + 1
    source, manifest_identities = dm_index.load_collection(staging)
    source.update(release="local-check", sequence=sequence, tag="local-check")
    path = releases / "local-check/release.yaml"
    path.parent.mkdir()
    path.write_text(yaml.safe_dump(source, sort_keys=False), encoding="utf-8")
    dm_index.build(path, root=staging, manifest_identities=manifest_identities)
print("Collection validation passed.")
PY
```
