from __future__ import annotations

import os
import subprocess
import time
import urllib.request
from io import BytesIO
from pathlib import Path
from urllib.error import URLError

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[3]


@pytest.mark.parametrize(
    ("crate", "workflow_name"),
    [("datamonger-core", "publish-core.yml"), ("datamonger", "publish-cli.yml")],
)
@pytest.mark.parametrize(
    ("version", "tag", "success"),
    [
        ("0.1.0", "{crate}-v0.1.0", True),
        ("0.2.0-rc.1", "{crate}-v0.2.0-rc.1", True),
        ("0.1.0", "{crate}-v0.2.0", False),
        ("0.1.0", "datamonger-r-v0.1.0", False),
        ("0.1.0", "datamonger-cli-v0.1.0", False),
        ("0.1.0", "v0.1.0", False),
    ],
)
def test_publication_requires_matching_crate_and_tag(
    tmp_path: Path,
    crate: str,
    workflow_name: str,
    version: str,
    tag: str,
    success: bool,
) -> None:
    workflow = yaml.safe_load((ROOT / ".github/workflows" / workflow_name).read_text())
    validate = next(
        step["run"]
        for step in workflow["jobs"]["publish"]["steps"]
        if step.get("name") == "Match crate and tag versions"
    )
    (tmp_path / "Cargo.toml").write_text(
        f'[package]\nname = "{crate}"\nversion = "{version}"\n'
    )
    env = {**os.environ, "RELEASE_TAG": tag.format(crate=crate)}
    env.pop("LD_LIBRARY_PATH", None)
    result = subprocess.run(
        ["bash", "-euo", "pipefail", "-c", validate],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    expected_success = success and (crate != "datamonger" or "-" not in version)
    assert (result.returncode == 0) == expected_success, result.stderr
    if not expected_success:
        assert "Expected release tag" in result.stderr


@pytest.mark.parametrize("wait_seconds", [0, 30, 300])
def test_cli_publication_waits_for_locked_core(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, wait_seconds: int
) -> None:
    workflow = yaml.safe_load((ROOT / ".github/workflows/publish-cli.yml").read_text())
    steps = workflow["jobs"]["publish"]["steps"]
    verify = next(
        index
        for index, step in enumerate(steps)
        if step.get("name") == "Verify crate publication"
    )
    wait = steps[verify - 1]
    assert wait["name"] == "Wait for the core crate on crates.io"
    script = wait["run"].split("\n", 1)[1].removesuffix("PY\n")

    cli = tmp_path / "packages" / "cli"
    cli.mkdir(parents=True)
    monkeypatch.chdir(cli)
    (tmp_path / "Cargo.lock").write_text(
        '[[package]]\nname = "datamonger-core"\nversion = "0.9.0"\n'
    )

    elapsed = 0.0
    requests = 0

    def sleep(seconds: float) -> None:
        nonlocal elapsed
        elapsed += seconds

    def fetch(url: str, *, timeout: float) -> BytesIO:
        nonlocal requests
        requests += 1
        assert url == "https://index.crates.io/da/ta/datamonger-core"
        assert 0 < timeout <= 10
        if elapsed == wait_seconds:
            return BytesIO(b'{"vers":"0.9.0","yanked":false}\n')
        if elapsed == 10:
            return BytesIO(b'{"vers":"0.9.0","yanked":true}\n')
        if elapsed == 20:
            raise URLError("temporary network error")
        return BytesIO(b'{"vers":"0.8.0","yanked":false}\n')

    with monkeypatch.context() as patch:
        patch.setattr(time, "monotonic", lambda: elapsed)
        patch.setattr(time, "sleep", sleep)
        patch.setattr(urllib.request, "urlopen", fetch)
        if wait_seconds == 300:
            with pytest.raises(
                SystemExit, match=r"datamonger-core 0\.9\.0.*five minutes"
            ):
                exec(script, {})
        else:
            exec(script, {})

    assert elapsed == wait_seconds
    assert requests == min(30, wait_seconds // 10 + 1)
