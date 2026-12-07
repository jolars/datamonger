# SIDD-CC sRGB test blocks

SIDD-CC re-estimates clean reference images from the original Smartphone Image
Denoising Dataset (SIDD) to correct a systematic color shift. Its sRGB test
split contains 928 noisy and reference block pairs from 29 capture instances.
Each instance contributes 32 blocks of 256 × 256 pixels extracted from one
source image. The noisy block is the denoiser input and the clean block is the
reference for evaluation.

  | File                    | Shape                   | Contents                                                                               |
  | ----------------------- | ----------------------- | -------------------------------------------------------------------------------------- |
  | `noisy.npy`             | 29 × 32 × 256 × 256 × 3 | Noisy unsigned 8-bit RGB pixels                                                        |
  | `reference.npy`         | 29 × 32 × 256 × 256 × 3 | Reference unsigned 8-bit RGB pixels                                                    |
  | `scene_ids.npy`         | 29                      | Capture instance IDs as signed 64-bit integers                                         |
  | `block_coordinates.npy` | 32 × 4                  | Source image row, column, height, and width as signed 64-bit integers                  |
  | `test_scenes_info.txt`  | 29 data rows            | Original tab-separated capture instance ID, source image ID, and full image dimensions |

Both pixel arrays use capture instance, block, row, column, and RGB channel
order. Capture instance order follows the rows in `test_scenes_info.txt`. The
same block coordinates apply to each source image. Rows and columns keep the
source's one-based indexing. The text file retains leading zeros in capture
instance IDs.

The NumPy arrays preserve all pixel values and the original evaluation split,
including its capture instance and block order. The source provides all pixel
values for both members of each pair.

## Source and terms

The source is the [authors' SIDD-CC sRGB test
release](https://huggingface.co/datasets/MhdMohammadi/SIDD-CC/tree/5eb2ab6375d7f99f36b59bb5aacb46af18409412/SRGB/test).
The [SIDD-CC dataset
card](https://huggingface.co/datasets/MhdMohammadi/SIDD-CC#licensing-and-attribution)
applies the original [SIDD terms of
use](https://abdokamel.github.io/sidd/#license). The data are distributed under
the MIT License. See `LICENSE.txt` for the license text and attribution.

Cite both papers:

- Mohammad Mohammadi et al. (2026), [*Why Low-Light Cameras Go Color Blind:
  Removing Color Bias in Raw Denoising*](https://arxiv.org/abs/2607.11090),
  ICCP.
- Abdelrahman Abdelhamed, Stephen Lin, and Michael S. Brown (2018), [*A
  High-Quality Denoising Dataset for Smartphone
  Cameras*](https://openaccess.thecvf.com/content_cvpr_2018/html/Abdelhamed_A_High-Quality_Denoising_CVPR_2018_paper.html),
  CVPR.
