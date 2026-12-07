# LNP binding

**What it measures:** fluorescent particles binding to each cell over time.

In Metadata, choose the particle fluorescence as the first **Signal** channel. LiSCA detects spots throughout each pattern ROI on that channel. Enter the time between frames under **Interval**. The web app prefills 1 min. [LNP binding implementation](https://github.com/keejkrej/lisca-binding-assay/blob/647db5dbca16decc1690a1b28c1499cda149fee0/crates/lisca-binding/src/lnp_binding.rs)

- **Spot detection:** Picasso-style net-gradient spot identification followed by a 2D Gaussian fit. Parameters: `minGradient` (default 50) and `boxSize` (odd, at least 3, default 7).
- **Per ROI and frame:** `spot_count`, `intensity_sum` (the sum of each spot's fitted Gaussian intensity, not photon counts), and `cumulative_count`. A spot counts as new if it is at least 5 px from every earlier spot in that ROI.

**Outputs:** `analysis/Pos{n}/spots.csv`, `binding.csv`, `binding_summary.csv`, plus `results/<sample>/spots.xlsx`, `binding.xlsx`, `binding_summary.xlsx`, and spot-count plots.

!!! quote "Cite this method"
    Spot detection: J. Schnitzbauer et al., _Nat. Protoc._ 12, 1198–1228 (2017). A citable reference for LiSCA is in preparation.
