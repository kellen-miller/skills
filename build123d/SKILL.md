---
name: build123d
description: Use to create or modify build123d Python CAD generators, diagnose booleans, lofts or sweeps, and validate parametric parts, assemblies and exported STEP geometry.
---

# build123d

## Locate the design input

Check the project pin or inline script dependencies, working directory,
input files and output paths before running a generator. Some scripts
overwrite adjacent exports on import. Use a fresh output path or scratch
tree for comparisons. Inspect the installed API with `inspect.signature`
when an example targets another release.

## Keep the geometry editable

- Define units, the local origin, axes and mating surfaces. Drive related
  features from shared dimensions. Distinguish radius from diameter and
  inside from outside clearance. Make primitive alignment explicit when
  it sets a datum. Use `align=None` to retain authored polygon coordinates.
- Follow the generator's style. In Builder mode, use the active workplane,
  `Locations` and operation modes, then take `.part`, `.sketch` or `.line`.
  In Algebra mode, `Pos(...) * Rot(...) * shape` rotates then translates.
  Apply the world transform once. Check an off-origin point and its axis.
- Select features by geometry, orientation and position. Check the selected
  count before a fillet or hole pattern. Re-select after topology changes.
  A face index or the first edge of a boolean result is fragile.
- Fuse material belonging to one part. Keep separate components distinct
  with labels and `Compound(children=...)`. Preserve any part ordering the
  receiving assembly uses. Keep construction envelopes out of manufacture.

## Diagnose the first bad operation

Inspect each operand, then the result. Check `is_valid`, solid count,
bounds and the section through the failure. Look for unintended tangency,
coincident cutter ends, slivers or a radius larger than the adjacent land.
Extend a through-cutter beyond both faces without changing the nominal bore.

For sweeps, check path continuity, endpoint tangents, section normal and
inside bend clearance. Try sweeping an annulus as one face when separate
cuts leave fragments. For lofts, check station order, winding, seams and
matching profiles. Inspect a few intermediate sections for twists.

## Verify the deliverable

Re-import the actual export. Compare intended body count, validity, bounds,
interfaces and volume, or area and open edges for surfaces. Use a meaningful
parameter change to exercise a parametric model. Verify that fixed datums
stay fixed. See the [two-hole plate example](references/step-checks.md) for
a runnable STEP check that catches shifted holes even at constant volume.

For fit, identify the participating bodies and frame. Use bounding boxes to
shortlist candidates, then evaluate minimum distance and solid intersection.
Check service travel separately. Report measured margins, units and any
assumed dimensions. If another application consumes the file, also verify
labels and placement there.
