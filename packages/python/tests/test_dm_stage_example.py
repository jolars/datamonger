from __future__ import annotations

import hashlib
import importlib.util
import json
from io import BytesIO
from pathlib import Path
from unittest.mock import Mock
from urllib.error import HTTPError

import pytest

TOOLS = Path(__file__).resolve().parents[3] / "tools"
SPEC = importlib.util.spec_from_file_location(
    "dm_stage_example", TOOLS / "dm_stage_example.py"
)
assert SPEC is not None and SPEC.loader is not None
dm_stage_example = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(dm_stage_example)

MIRROR = "https://example.org/seeds.csv.gz"
CONTENTS = b"example artifact"


class Response(BytesIO):
    def geturl(self) -> str:
        return MIRROR


@pytest.fixture
def release_root(tmp_path: Path) -> Path:
    store = tmp_path / dm_stage_example.STORES["python"]
    store.mkdir(parents=True)
    (store / "index.json").write_text(
        json.dumps(
            {
                "datasets": [
                    {
                        "source": "datamonger",
                        "name": "charytanowicz2010",
                        "version": "1",
                        "artifacts": [
                            {
                                "size": len(CONTENTS),
                                "sha256": hashlib.sha256(CONTENTS).hexdigest(),
                                "downloads": [{"kind": "mirror", "url": MIRROR}],
                            }
                        ],
                    }
                ]
            }
        )
    )
    attribution = tmp_path / dm_stage_example.ATTRIBUTION
    attribution.parent.mkdir(parents=True)
    attribution.write_text("Seeds attribution")
    return tmp_path


def test_stages_example_after_transient_mirror_errors(
    release_root: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    open_url = Mock(
        side_effect=[
            TimeoutError(),
            HTTPError(MIRROR, 500, "Internal Server Error", {}, None),
            Response(CONTENTS),
        ]
    )
    sleep = Mock()
    monkeypatch.setattr(dm_stage_example, "urlopen", open_url)
    monkeypatch.setattr(dm_stage_example.time, "sleep", sleep)

    path = dm_stage_example.stage(release_root, "python")

    assert path is not None
    assert path.read_bytes() == CONTENTS
    assert open_url.call_count == 3
    assert [call.args[0] for call in sleep.call_args_list] == [2, 4]


@pytest.mark.parametrize(("status", "attempts"), [(404, 1), (500, 3)])
def test_fails_when_the_example_cannot_be_downloaded(
    release_root: Path, monkeypatch: pytest.MonkeyPatch, status: int, attempts: int
) -> None:
    open_url = Mock(side_effect=HTTPError(MIRROR, status, "Unavailable", {}, None))
    monkeypatch.setattr(dm_stage_example, "urlopen", open_url)
    monkeypatch.setattr(dm_stage_example.time, "sleep", Mock())

    with pytest.raises(HTTPError, match=str(status)):
        dm_stage_example.stage(release_root, "python")

    assert open_url.call_count == attempts
