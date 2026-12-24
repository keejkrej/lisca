# Reading the plots

To check a transfection trace against its images, use the position and ROI from the sample’s `traces.xlsx`.

- In the web app, open **Analysis → Traces** and click **Inspect sample traces** below the sample plot. Enter **Position** and **ROI**, then open the crop in **Annotate**.
- On the desktop or when the link is unavailable, open **Annotate** and turn on **Expert**. Select **Position**, **ROI**, **Channel** and **Frame** directly.

## What the plots show

- **Traces** shows background-corrected fluorescence over time, one line per ROI.
- **Traces summary** shows the median (solid line), mean (dashed line) and middle 50% of values (band). A few bright ROIs can pull the mean above the band.
- **Mask area** counts foreground pixels. If area and fluorescence jump together, check the mask boundary and look for a second cell.
- **Traces fit** shows the fitted reporter curves. **Parameters comparison** pairs the initial rate with reporter onset or functional mRNA half-life. The plots use hours for both times. The fit table uses minutes.
- **AUC** compares positive areas under the measured traces across samples.

For a segmented ROI, the `area` and `corrected` values in one row of `traces.xlsx` define a point in a two-dimensional feature space. Both measurements come from one frame. Fitting the time series estimates how the signal changes across frames.
