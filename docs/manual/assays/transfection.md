# Transfection kinetics

LiSCA measures reporter fluorescence over time. For each ROI with a successful fit, it reports reporter onset, initial rate, functional mRNA half-life and baseline intensity. The default fit **does not estimate protein half-life**.

**Input:** a phase-contrast channel (for segmentation) and a fluorescence channel (the reporter), imaged at a fixed interval (default 10 min). For the experimental single-cell array workflow, see Reiser et al. (2021).

## Segmentation

Each frame of the phase-contrast channel is segmented into cell versus background:

1. Local variance filter: local standard deviation \( \sqrt{E[I^2]-E[I]^2} \) over a \( (2r+1)^2 \) window, \( r = 2 \).
2. Gaussian smoothing, \( \sigma = 1.0 \) px.
3. Otsu threshold on the 8-bit histogram. Pixels above it are cell.
4. Holes are filled.

**Mask area** is the number of cell pixels in the ROI. The pipeline measures double cells together. When two cells share one pattern, switch it off before Crop. See [Align](../workflow.md#2-align).

**Skipping segmentation** treats the whole crop as the cell and changes the background rule (below). LiSCA and the notebooks both follow the Skip segmentation switch in `assay.json`. [LiSCA, then the notebooks](../paths.md).

## Background correction

Recomputed for every ROI in every frame, on the fluorescence channel.

- **With segmentation:** the background \( B \) is the median of the pixels _outside_ the cell mask \( M \).
  $$ F_\text{corr} = \sum_{p \in M} I_p - |M|\,B $$
- **Segmentation skipped:** \( B \) is the 10th percentile of all pixels in the crop, and the sum runs over the whole crop.

The pixel background \(B\) and the **fitted baseline** \(b\) below are different. \(B\) is subtracted per frame; \(b\) is a constant offset fitted to a corrected trace. Per-frame subtraction does not guarantee that early photobleaching disappears from the corrected trace.

## Kinetic model

The basic translation–degradation model (Müller et al. 2024, Eq. 3) starts with an mRNA amount \(m_0\) at onset \(t_0\), then describes exponential mRNA degradation (\(\delta\)), protein production (\(k_{\mathrm{TL}}m\)), and protein degradation (\(\beta\)):

$$
\frac{dm}{dt}=-\delta m,\qquad
\frac{dG}{dt}=k_{\mathrm{TL}}m-\beta G.
$$

LiSCA fits only the rise and any usable plateau, with \(\beta=0\) and no separate maturation step. For \(u=\max(t-t_0,0)\), the fitted fluorescence is

$$
\widehat F(t) = b + \frac{r}{\delta}\bigl(1-e^{-\delta u}\bigr),
\qquad r=m_0 k_{\mathrm{TL}}>0.
$$

Here \(r\) is the slope immediately after onset, in corrected intensity units per minute. Setting \(\beta=0\) means **no protein degradation in this fit window**, not a physically zero protein half-life.

### How the fit window and onset are chosen

1. **Find a sustained rise.** The detector uses the median of pairwise slopes (Sen, 1968) over five observations, using the actual timestamps. It requires three consecutive rising windows and a net intensity gain between disjoint groups of observations. This allows an initial drop and makes single-frame spikes less likely to trigger onset.
2. **Fit the rise and plateau.** Keep a short lead-in for baseline estimation and end near the start of the first sustained decline. Exclude large isolated reversals from the fit, not from the saved trace. If there is no usable rise or fewer than six retained points, the fit fails.
3. **Estimate onset within the detected window.** Least squares selects the baseline and positive amplitude for each candidate shape. The fitter checks the observed times and solves for an interior onset where possible, then refines the mRNA degradation rate. There is no assay-wide maximum onset time.

An onset can fall between frames, but that is a **model estimate**, not a new observation. A weak or bleaching baseline can trade off against onset, and the end of the fit window can be approximate when frames are missing. A successful fit does not guarantee a well-determined onset. Report the acquisition spacing and inspect the traces, especially if groups have very different fit success rates.

| Output column        | Meaning                                                         |
| -------------------- | --------------------------------------------------------------- |
| `onset_time`         | \(t_0\), minutes since acquisition start                        |
| `expression_rate`    | \(r\), initial slope, in corrected intensity units per minute   |
| `mrna_lifetime`      | \(\ln(2)/\delta\), functional mRNA **half-life**, in minutes    |
| `protein_lifetime`   | `0` on a successful default fit: not measured, not a half-life  |
| `baseline_intensity` | \(b\), constant offset of the corrected trace                    |
| `success`            | Whether the fit was accepted; failed rows have blank parameters |

**Parameters** and **Parameters comparison** show onset and half-life in hours. The axis labelled “mRNA lifetime” shows the functional half-life \(\ln(2)/\delta\), which differs from the mean lifetime \(1/\delta\). Older positive `protein_lifetime` values are half-lives from the legacy fit.

**AUC is computed from the observed trace, not from the fit.** For corrected observations \(F_i\) at times \(t_i\) in minutes, LiSCA uses the trapezoidal sum

$$
\mathrm{AUC}=\sum_{i=0}^{n-2}\frac{F_i+F_{i+1}}{2}(t_{i+1}-t_i).
$$

It covers the recorded trace even when the kinetic fit is rejected. AUC has units of corrected intensity × minutes; it does not estimate the area of an extrapolated kinetic curve.
Under the default model, the above-baseline signal approaches a nonzero plateau, so its infinite-time integral is not finite.

## Outputs

`analysis/Pos{n}/ch{m}.csv` (columns `roi, t, area, background, sum, corrected`), `auc.csv` and `fit.csv`, plus `results/<sample>/traces.xlsx`, `auc.xlsx`, `fit.xlsx` and the plots.

**Apparent values:** `onset_time` is the onset of the detectable fluorescence rise, not a direct measurement of delivery or translation initiation. Reporter maturation can shift it (Reiser et al., 2019), and the inferred mRNA half-life is model-dependent.

**Fitting your own model:** this fit is a first overview. To use another model, for example one with maturation for slow-maturing fluorophores, fit the `corrected` column in `traces.xlsx` yourself.

**Limitation:** the model assumes a single delivery with exponential decay. It doesn't describe, for example, a knock-down after a second transfection.

### Reproduce or inspect a fit

Run the assay sidecar CLI in a workspace that already contains `analysis/PosN/chC.csv`:

```sh
uv run transfection fit "$WORKSPACE"
uv run transfection plot-fit "$WORKSPACE"
```

To reconstruct an accepted default fit from a `fit.csv` row, convert the acquisition frame index in `chC.csv` to minutes first. For irregular time points, preserve those indices rather than renumbering the rows.

```python
import numpy as np

def predict_default_fit(t_minutes, fit_row):
    delta = np.log(2) / fit_row["mrna_lifetime"]
    elapsed = np.maximum(np.asarray(t_minutes) - fit_row["onset_time"], 0)
    amplitude = fit_row["expression_rate"] / delta
    return fit_row["baseline_intensity"] - amplitude * np.expm1(-delta * elapsed)
```

Use this only for rows with `success=true` and `protein_lifetime=0`. The formula reconstructs the model wherever it is evaluated; only the selected fit region was used to estimate its parameters.

In the source, see the [fit stage](https://github.com/keejkrej/lisca-transfection-assay/blob/main/src/transfection/services/fit.py), the [rise-window detector](https://github.com/keejkrej/lisca-transfection-assay/blob/main/src/transfection/core/fit_region.py), and the [continuous solver](https://github.com/keejkrej/lisca-transfection-assay/blob/main/src/transfection/core/continuous_fit.py). The sidecar includes [real trace fixtures](https://github.com/keejkrej/lisca-transfection-assay/tree/main/tests/fixtures/real_transfection) and a [synthetic benchmark](https://github.com/keejkrej/lisca-transfection-assay/blob/main/docs/fitting.md).

## References

- Müller, J. A., Schäffler, N., Kellerer, T., Schwake, G., Ligon, T. S., & Rädler, J. O. (2024). [Kinetics of RNA-LNP delivery and protein expression](https://doi.org/10.1016/j.ejpb.2024.114222). *European Journal of Pharmaceutics and Biopharmaceutics*, 197, 114222. Basic translation–degradation model and interpretation of reporter kinetics.
- Reiser, A., Woschée, D., Kempe, S. M., & Rädler, J. O. (2021). [Live-cell imaging of single-cell arrays (LISCA)—a versatile technique to quantify cellular kinetics](https://doi.org/10.3791/62025). *Journal of Visualized Experiments*, 169, e62025. Experimental workflow for single-cell array imaging.
- Reiser, A., Woschée, D., Mehrotra, N., Krzysztoń, R., Strey, H. H., & Rädler, J. O. (2019). [Correlation of mRNA delivery timing and protein expression in lipid-based transfection](https://doi.org/10.1093/intbio/zyz030). *Integrative Biology*, 11(9), 362–371. Example of a single-cell reporter model with an explicit maturation term.
- Otsu, N. (1979). [A threshold selection method from gray-level histograms](https://doi.org/10.1109/TSMC.1979.4310076). *IEEE Transactions on Systems, Man, and Cybernetics*, 9(1), 62–66.
- Sen, P. K. (1968). [Estimates of the regression coefficient based on Kendall's tau](https://doi.org/10.1080/01621459.1968.10480934). *Journal of the American Statistical Association*, 63(324), 1379–1389. Source for the median pairwise slope, not for LiSCA's window or rejection rules.
