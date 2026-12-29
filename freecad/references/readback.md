# Reopen an editable spacer

Run the two scripts below in separate FreeCAD Python processes. The second
checks the saved length **before** changing it, then exercises the dependency
from the pad to the Body. Its temporary change stays in memory.

For the macOS bundle, save the examples in a scratch directory and run there.

```sh
fc=/Applications/FreeCAD.app/Contents/Resources
trial=$(mktemp -d)
PYTHONPATH="$fc/lib" "$fc/bin/python" make_spacer.py "$trial/Spacer.FCStd"
PYTHONPATH="$fc/lib" "$fc/bin/python" check_spacer.py "$trial/Spacer.FCStd"
```

## make_spacer.py

```python
import FreeCAD as App
import Part
import PartDesign
import Sketcher
import sys
from pathlib import Path

target = Path(sys.argv[1]).resolve()
if target.exists():
    raise FileExistsError(target)

doc = App.newDocument("Example")
body = doc.addObject("PartDesign::Body", "Spacer")
profile = body.newObject("Sketcher::SketchObject", "Profile")
for name, radius in (("OuterRadius", 8), ("BoreRadius", 3.25)):
    circle = Part.Circle(App.Vector(), App.Vector(0, 0, 1), radius)
    index = profile.addGeometry(circle, False)
    profile.addConstraint(Sketcher.Constraint("Coincident", index, 3, -1, 1))
    dim = profile.addConstraint(Sketcher.Constraint("Radius", index, radius))
    profile.renameConstraint(dim, name)

pad = body.newObject("PartDesign::Pad", "Pad")
pad.Profile = profile
pad.Length = 6
profile.Visibility = False
doc.recompute()
assert profile.FullyConstrained and body.Tip == pad
assert not body.Shape.isNull() and body.Shape.isValid()
doc.saveAs(str(target))
App.closeDocument(doc.Name)
```

## check_spacer.py

```python
import FreeCAD as App
import Part
import PartDesign
import Sketcher
import math
import sys

doc = App.openDocument(sys.argv[1])
try:
    for length in (6, 9):
        if length == 9:
            doc.Pad.Length = length
        doc.recompute()
        assert not [o.Name for o in doc.Objects if "Invalid" in o.State]
        assert doc.Profile.FullyConstrained and doc.Spacer.Tip == doc.Pad
        shape = doc.Spacer.Shape
        assert not shape.isNull() and shape.isValid() and len(shape.Solids) == 1
        assert abs(shape.BoundBox.ZLength - length) < 1e-6
        assert abs(shape.Volume - math.pi * (8**2 - 3.25**2) * length) < 1e-5
        print(length, "mm", shape.Volume, "mm³")
finally:
    App.closeDocument(doc.Name)
```

## Adapt to an assembly

- Load the parent alone in a fresh process. For a direct `App::Link`, compare
  `link.LinkedObject.Document.FileName` and `link.LinkedObject.Name` with the
  intended file and object. Resolve paths before comparing. Exercise a child
  dimension in a copy and check the parent result.
- For a rigid `Part::Feature` directly inside a top-level `App::Part`, copy
  `obj.Shape`. In FreeCAD 26.3, set the copy's `Placement` to
  `obj.getGlobalPlacementOf(obj, parent, obj.Name + ".")` after recompute.
  Multiplying the local placement again double-counts the object's transform.
  For nested objects, pass the full occurrence path below the root. Check a
  known datum, especially for links, arrays or scaled instances.
- In one frame, use `a.distToShape(b)[0]` for the gap and inspect
  `a.common(b).Volume` for solid overlap. Check containment too. A zero gap
  alone cannot distinguish contact from penetration. Repeat along the actual
  extraction path and label discrete samples as such.
