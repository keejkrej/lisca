# PI death reporter

**What it measures:** propidium iodide (PI) uptake per pattern spot over time. PI enters cells whose membrane is compromised, so a rising signal marks dying cells.

**How it is computed:** each ROI crop is treated as one cell, with no segmentation. For each frame and channel, the background \( B \) is the 10th percentile of all crop pixels, and the corrected signal is

$$ F_\text{corr} = \sum_{p} I_p - N\,B $$

with \( N \) the number of pixels in the crop.

**Automatic death calls.** A step detector looks for a sharp, sustained rise in each corrected PI trace. It uses the traces across the workspace to estimate the live baseline and noise. The resulting death calls produce a survival curve (percent viable), a kill curve (number alive), and histograms of detected death times. [PI step detector implementation](https://github.com/keejkrej/lisca-killing-assay/blob/28a8d88252874782aa1b28c2c438d03f1009e99b/crates/lisca-killing/src/viability.rs)

**Manual threshold.** Set **PI intensity threshold** in Metadata, save, and rerun Analysis. For CLI runs, set the number in `assay.json` as `analysis.piIntensityThreshold` and run `lisca-analyze killing-death-reporter WORKSPACE`. Use the same units as the integrated `corrected` column. The per-cell traces show the cutoff as a horizontal line on the first signal channel. Each ROI with a finite measurement counts as dead at or above the cutoff and alive below it, independently at each frame.

The threshold results appear under **Viability** and in `results/pi_threshold_curve.csv` and `results/pi_threshold_curve.png`. Clear the field and rerun Analysis to remove those outputs.

**Input:** a fluorescence time-lapse with a fixed interval (required; the default is 5 min).

**Trace outputs** include `analysis/Pos{n}/ch{m}.csv` (columns `roi, t, area, background, sum, corrected`), `results/<sample>/traces.xlsx`, and trace and summary plots (mean, median, IQR).

**Viability outputs** include the death calls in `results/death_times.csv` and `results/<sample>/viability.xlsx`, and per-frame counts in `results/kill_curve.csv`. The survival and kill figures are `results/survival_curve.png` and `results/kill_curve.png`. When the detector calls at least one death, LiSCA also writes `results/death_times.png`.

!!! quote "Cite this method"
    Background: 10th percentile of each ROI crop, subtracted per frame as area × background. Death calls use sustained steps in the corrected PI traces. A citable reference for LiSCA is in preparation.
