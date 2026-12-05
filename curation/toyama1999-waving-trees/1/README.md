# Preparing Wallflower Waving Trees

The dataset ID is `datamonger:toyama1999-waving-trees@1`. The
Waving Trees scene and Microsoft's 200-frame training interval match the
benchmark shown in [Qin and Goldfarb (2012), Figure 7](https://www.jmlr.org/papers/volume13/qin12a/qin12a.pdf#page=21).
The curation preserves the full source sequence and the original mask.

Download [WavingTrees.zip](https://download.microsoft.com/download/E/7/6/E76CBD7B-7C3A-4D18-AA87-FC4B57DCCDAA/WallFlower/WavingTrees.zip)
and the license from the
[Microsoft Download Center](https://www.microsoft.com/en-us/download/details.aspx?id=54651).
Save the license as `wallflower.docx` next to the ZIP. Both files are pinned by
size and SHA-256 in `prepare.py`.

From the repository root, run the conversion in the devenv shell. The output
must be a new directory outside the checkout.

```sh
uv run --project packages/python --with pillow==12.2.0 python \
  curation/toyama1999-waving-trees/1/prepare.py /tmp/wallflower-source /tmp/wallflower-output
```

The script uses Pillow to decode the BMPs, writes NumPy format 1.0, and decodes
the arrays with Datamonger's NumPy decoder to compute the canonical digest.
It also reports the individual file digests.

The [Zenodo deposit](https://doi.org/10.5281/zenodo.24872847) includes the
original Microsoft terms and sequence notes. The user README identifies the
changed files and date. [zenodo-record.json](zenodo-record.json) records the
custom license, public access, and verification of all seven files.
