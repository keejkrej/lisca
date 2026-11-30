# ADR-0034: Fit transfection traces without estimating protein lifetime

- **Status:** accepted
- **Date:** 2026-11-30

## Decision

The transfection sidecar's default fitter will detect the first sustained
rise, then fit that rise and any plateau before sustained decline. It will
estimate onset time continuously within the detected onset window without
an assay-wide time cap, fit each trace independently with protein
degradation set to zero, and write
`protein_lifetime = 0` to mean unmeasured.

## Why

Pooling protein degradation estimates across traces makes the fitted value
shared, not independently measured. Protein lifetime should come from a
separate measurement. A literal zero half-life would instead imply
instantaneous degradation and leave no usable fluorescence curve.

A frame-grid search introduces avoidable onset error when the image
sequence captures enough of the rise. The continuous search reduces that
error on synthetic traces without adding a kinetic parameter. It cannot
recover information missing from the trace, and assuming no protein
degradation can bias onset when the reporter decays substantially.
Early PVA photobleaching can also bias a whole-trace fit. Selecting one
contiguous rise and plateau avoids trying to explain both falls without
requiring a PVA measurement. A trace without a convincing rise is
rejected rather than assigned kinetic parameters. Large isolated spikes
within an otherwise usable region need not invalidate the whole trace.
An assay-wide cap is redundant with the local window and can create an
artificial pile-up of onset estimates at the cutoff.

The sidecar owns the fit (see [ADR-0027](0027-thin-sidecar-assay-callers.md)).
The columns and paths stay unchanged. Existing positive protein lifetimes
retain their half-life meaning; no migration rewrites historical results.
Studio and the monorepo `lisca-analyze` inherit the new default when their
sidecar dependency pins are updated together.

## Looks like a bug when

- A successful fit reports a protein lifetime of zero: it was not measured.
- The onset time falls between acquisition frames: the fit is not rounded
  to a frame.
- A trace is visible but its fit parameters are blank: the fitter did not
  find a usable expression segment.
