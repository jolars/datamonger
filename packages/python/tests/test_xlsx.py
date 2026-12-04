import json
from pathlib import Path
from zipfile import ZipFile

import pandas as pd
import pytest
from test_dm_index import dm_index
from test_splits import CORPUS, seed

from datamonger import fetch_data
from datamonger.errors import DecodeError, UnsupportedDecoderError


def test_fetch_xlsx(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "xlsx.json").read_bytes())
    manifest = case["manifest"]
    dm_index.validate_manifest(manifest)
    result = fetch_data(
        "conformance:xlsx-table@1",
        registry=seed(case, tmp_path),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert (
        result.info.canonical_digest
        == (manifest["representation"]["expect"]["verification"][0]["digest"])
    )
    assert isinstance(result.data, pd.DataFrame)
    for column, expected in zip(result.data, case["values"], strict=True):
        assert [
            None if pd.isna(value) else value for value in result.data[column]
        ] == expected


@pytest.mark.parametrize(
    ("fault", "error"),
    [
        ("sheet", DecodeError),
        ("header", DecodeError),
        ("type", DecodeError),
        ("duplicate", UnsupportedDecoderError),
    ],
)
def test_xlsx_recipe_errors(tmp_path: Path, fault: str, error: type[Exception]) -> None:
    case = json.loads((CORPUS / "xlsx.json").read_bytes())
    options = case["manifest"]["representation"]["options"]
    if fault == "sheet":
        options["sheet"] = "measurements"
    elif fault == "header":
        options["columns"][0]["name"] = "other"
    elif fault == "type":
        options["columns"][2]["type"] = "bool"
    else:
        options["columns"][0]["name"] = "count"
    with pytest.raises(error):
        fetch_data(
            "conformance:xlsx-table@1",
            registry=seed(case, tmp_path),
            cache_dir=tmp_path,
            offline=True,
        )


def test_xlsx_rejects_truncated_package(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "xlsx.json").read_bytes())
    original = CORPUS / case["artifact_paths"]["data"]
    truncated = tmp_path / "truncated.xlsx"
    truncated.write_bytes(original.read_bytes()[:-22])
    case["artifact_paths"]["data"] = str(truncated)
    with pytest.raises(DecodeError):
        fetch_data(
            "conformance:xlsx-table@1",
            registry=seed(case, tmp_path),
            cache_dir=tmp_path,
            offline=True,
        )


def test_fetch_xlsx_alternate_encodings(tmp_path: Path) -> None:
    case = json.loads((CORPUS / "xlsx.json").read_bytes())
    original = CORPUS / case["artifact_paths"]["data"]
    workbook = tmp_path / "alternate.xlsx"
    with ZipFile(original) as source, ZipFile(workbook, "w") as archive:
        for name in source.namelist():
            content = source.read(name)
            if name == "_rels/.rels":
                content = content.decode().encode("utf-16")
            if name == "xl/_rels/workbook.xml.rels":
                content = content.replace(
                    b"worksheets/sheet.xml", b"WORKSHEETS/Sheet.xml"
                )
            if name == "xl/worksheets/sheet.xml":
                content = content.replace(
                    b'<v>1.5</v></c><c r="C2',
                    b'<v>1904-01-02T12:00:00.000123Z</v></c><c r="C2',
                    1,
                )
                content = content.replace(b'<c r="B2">', b'<c r="B2" t="d">')
                content = content.replace(b"<v>1.5</v>", b"<v>01.5</v>")
                content = content.replace(
                    b'</row>\n<row r="4',
                    b'<extLst><c xmlns="urn:foreign" r="F2"><v>9</v></c></extLst>'
                    b'</row>\n<row r="4',
                    1,
                )
            if name == "xl/sharedStrings.xml":
                content = content.replace(b"&amp;one", b"_x0026_one")
            archive.writestr(name, content)
    case["artifact_paths"]["data"] = str(workbook)
    result = fetch_data(
        "conformance:xlsx-table@1",
        registry=seed(case, tmp_path),
        cache_dir=tmp_path,
        offline=True,
        return_info=True,
    )
    assert (
        result.info.canonical_digest
        == (case["manifest"]["representation"]["expect"]["verification"][0]["digest"])
    )
