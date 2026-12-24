# LNP binding

LiSCA counts fluorescent spots and sums their fitted intensities across each pattern ROI at every frame. Spots can also lie on exposed substrate. The counts alone cannot establish cell binding or uptake.

In Metadata, choose the particle fluorescence as the first **Signal** channel. Enter the time between frames under **Interval**. The web app prefills 1 min. [LNP binding implementation](https://github.com/keejkrej/lisca-binding-assay/blob/83763e93eee9774d886fdbd44e032f84340c5600/crates/lisca-binding/src/lnp_binding.rs)

- **Spot detection:** Picasso-style net-gradient spot identification followed by a 2D Gaussian fit. Parameters: `minGradient` (default 50) and `boxSize` (odd, at least 3, default 7).
- **Per ROI and frame:** `spot_count`, `intensity_sum` (the sum of each spot's fitted Gaussian intensity, not photon counts), and `cumulative_count`. A spot counts as new if it is at least 5 px from every earlier spot in that ROI.

In **Analysis → Traces**, compare the spot count and summed fitted intensity. The manuscript example in the tour uses a different brightness measure, the mean raw intensity at the detected spot centres.

**Outputs:** `analysis/Pos{n}/spots.csv`, `binding.csv`, `binding_summary.csv`, plus `results/<sample>/spots.xlsx`, `binding.xlsx`, `binding_summary.xlsx`, and plots of spot counts and summed intensities.

!!! quote "Cite this method"
    Spot detection: J. Schnitzbauer et al., _Nat. Protoc._ 12, 1198–1228 (2017). A citable reference for LiSCA is in preparation.
