# Prepare the Merck LOGD and 3A4 files

The two datasets share one [Zenodo
deposit](https://doi.org/10.5281/zenodo.25061181). The data documentation is in
[DATASET.md](DATASET.md), which the deposit includes as `README.md`. The
[deposit receipt](zenodo-record.json) records the verified file hashes.

Run the following in a scratch directory with curl, Info-ZIP UnZip, and GNU gzip
1.14. The recipe extracts only the four CSVs used in these datasets.

```bash
set -euo pipefail

curl --fail --location https://api.figshare.com/v2/file/download/3828067 \
  --output merck.zip
sha256sum --check <<'HASH'
18419e31ad3ad7f1375ebbf262b54baabd65d27a226c5344471e16911e24bff8  merck.zip
HASH

for dataset in LOGD 3A4; do
  for split in training test; do
    member="${dataset}_${split}_disguised.csv"
    unzip -p merck.zip "$member" > "$member"
    gzip -n -6 -c "$member" > "$member.gz"
    gzip -dc "$member.gz" | cmp "$member" -
  done
done
```

Compare the resulting gzip files with the SHA-256 checksums in
[DATASET.md](DATASET.md).
