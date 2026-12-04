# LargeST California traffic flow, 2017–2021

This edition contains the five calendar years of California freeway traffic flow
published by Xu Liu and colleagues in the LargeST benchmark. It covers 8,600
PeMS sensors. Each observation row corresponds to a five-minute timestamp in the
source. There are 105,120 rows in each year except 2020, which has 105,408.

  | File                       | Contents                                                                                            |
  | -------------------------- | --------------------------------------------------------------------------------------------------- |
  | `sensor_ids.npy.gz`        | PeMS IDs in the zero-based adjacency order given by `ID2` in the upstream metadata                  |
  | `adjacency.npy.gz`         | The shared 8,600 by 8,600 matrix of road-network weights in binary64                                |
  | `timestamps-YYYY.npy.gz`   | Source timestamps as signed 64-bit nanoseconds on the Unix epoch scale, with no timezone conversion |
  | `observations-YYYY.npy.gz` | Time-by-sensor binary64 matrix of traffic flow in vehicles per five-minute interval                 |

The sensor vector labels the observation columns and both adjacency axes. The
timestamp vector labels the observation rows. A NaN represents a missing
observation. Zero is an observed flow value. The adjacency matrix retains the
original directional weights, diagonal, and zeros.

The preparation recipe reads the raw HDF5 tables and matches their column IDs to
the shared adjacency order. It retains all source rows and sensors.
`sources.json` identifies the pinned LargeST Kaggle downloads, and
`verification.json` gives the converted file hashes and Datamonger canonical
digests. The attached `prepare.py` records the conversion. To rerun it, use the
recipe in the Datamonger checkout with a build that supports the NumPy decoder.

Cite Liu, X., Xia, Y., Liang, Y., Hu, J., Wang, Y., Bai, L., Huang, C., Liu, Z.,
Hooi, B., and Zimmermann, R. (2023). *LargeST: A Benchmark Dataset for
Large-Scale Traffic Forecasting*. Advances in Neural Information Processing
Systems 36. [Paper](https://arxiv.org/abs/2306.08259) · [Original
data](https://www.kaggle.com/datasets/liuxu77/largest)

The data are available under the upstream [Creative Commons
Attribution–NonCommercial 4.0 International
license](https://creativecommons.org/licenses/by-nc/4.0/). The authors refer
commercial users to [Caltrans PeMS](https://pems.dot.ca.gov/).

The preparation script is available under the MIT license in `LICENSE-code.txt`.
