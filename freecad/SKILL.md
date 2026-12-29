---
name: freecad
description: Use to create or edit FreeCAD FCStd documents, Sketcher or PartDesign features, Python macros, linked assemblies and views, or to diagnose FreeCAD import, recompute and fit problems.
---

# FreeCAD

## Pick the source and runtime

Trace the object back to the parameter, sketch, external link, macro or
generator that owns it. For generated documents, change the source and
regenerate. For native files, preserve the feature tree, expressions, links
and user edits. Keep relative links intact when copying a study.

Use the Python environment shipped with FreeCAD or an interpreter built for
its modules. Probe the installed version before relying on an API. For a
standard macOS bundle, run this in the shell.

```sh
fc=/Applications/FreeCAD.app/Contents/Resources
PYTHONPATH="$fc/lib" "$fc/bin/python" -c 'import FreeCAD as App, Part; print(App.Version(), App.GuiUp, Part.OCC_VERSION)'
```

Use that interpreter for geometry and file readback. For `FreeCADGui`,
`ViewObject`, camera work and screenshots, run a trusted `.FCMacro` in a
GUI process. Keep other CAD kernels in their own interpreters and exchange
files. For an unfamiliar API, inspect the installed object's `PropertiesList`,
`TypeId` and method docstrings.

## Model or edit

- Keep an explicit document handle. Resolve objects by internal `Name` or
  stable source ID. Labels can repeat. Inspect `InList`, `OutList` and
  expressions before replacing a feature other objects depend on.
- For editable solids, anchor sketches to durable datums, constrain the
  intended degrees of freedom and name the driving dimensions. Check the
  Body tip, sketch solver and downstream features after changing a parameter.
  For a static import or generated envelope, a `Part::Feature` with a shape
  may suffice. STEP transfers geometry without the native sketch history.
- For a live edit, group related changes in a document transaction. Recompute
  before measuring or committing. Abort a failed edit. For a batch run, write
  to a fresh staging path and close only documents the run owns.
- For a view, set the intended configuration and visibility, recompute, set
  the camera, fit the view, call `Gui.updateGui()` and inspect the saved image.
  Keep the camera fixed for before/after comparisons.

## Verify the saved result

Use the [editable part and readback example](references/readback.md) for
headless generation, parameter changes or checking a saved solid. Reopen
the delivered file in a fresh process. Check for failed features, null or
invalid shapes, expected solid count and critical dimensions. For open
surfaces use boundary and area checks. Inspect meshes separately.

For assemblies, resolve the parent from disk and verify each changed link's
target file, object and transform. Bring shapes into one frame exactly once.
Check interference and removal travel separately. Report the measured pair,
units, tolerance, configuration and any missing or approximate geometry.
