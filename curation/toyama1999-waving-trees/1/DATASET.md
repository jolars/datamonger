# Wallflower Waving Trees

Waving Trees is one of Microsoft's seven Wallflower background subtraction
sequences. A person walks in front of a swaying tree. The sequence contains
287 RGB frames at 160 × 120 pixels, sampled at 4 Hz, and a hand-segmented mask
for frame 247. Microsoft's `script.txt` designates frames 0–199 for training and
frames 200–247 for testing. All 287 source frames are included.

| File | Shape | Contents |
| --- | --- | --- |
| `frames.npy` | 287 × 120 × 160 × 3 | Unsigned 8-bit RGB pixels in frame, row, column, channel order |
| `frame_ids.npy` | 287 | Signed 64-bit frame IDs in the order of the first axis of `frames` |
| `evaluation_mask.npy` | 120 × 160 × 3 | Unsigned 8-bit RGB values from Microsoft's hand-segmented mask |
| `evaluation_frame_id.npy` | 1 | Signed 64-bit ID of the frame corresponding to the mask |

The mask contains black and white pixels and eight gray pixels. The three
color channels agree at every pixel. The arrays preserve all channel values.

## Source and terms

Source: [Microsoft Test Images for Wallflower Paper](https://www.microsoft.com/en-us/download/details.aspx?id=54651),
`WavingTrees.zip`. Cite Kentaro Toyama, John Krumm, Barry Brumitt, and Brian
Meyers (1999), [*Wallflower: Principles and Practice of Background Maintenance*](https://www.microsoft.com/en-us/research/publication/wallflower-principles-and-practice-of-background-maintenance/),
International Conference on Computer Vision.

Datamonger modified the dataset on December 5, 2026 by converting the original
BMP files to NumPy arrays in numeric frame order and adding frame identifiers.
The original sequence notes are included as `script.txt`. The converted data
remain under the Microsoft Research License Terms in
`MICROSOFT-LICENSE.docx`. See those terms for the noncommercial or research
use and redistribution conditions.
