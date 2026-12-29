# Check a plate after STEP exchange

Run this in a scratch script with the project's build123d Python. For an
isolated example, use `uv run --no-project --python 3.13 --with build123d==0.15.0 plate.py`.
The plate sits on Z = 0. Both hole axes must stay on their datums as the
thickness changes. The temporary STEP files disappear after the check.

```python
import math
from pathlib import Path
from tempfile import TemporaryDirectory

import build123d as bd


def plate(thickness):
    datum = (bd.Align.CENTER, bd.Align.CENTER, bd.Align.MIN)
    part = bd.Box(64, 24, thickness, align=datum)
    for x in (-22, 22):
        cutter = bd.Pos(x, 0, -1) * bd.Cylinder(3, thickness + 2, align=datum)
        part -= cutter
    return part


with TemporaryDirectory() as folder:
    for thickness in (4, 6):
        model = plate(thickness)
        path = Path(folder) / f"plate-{thickness}.step"
        if not bd.export_step(model, path):
            raise RuntimeError(f"STEP export failed for {path}")
        for part in (model, bd.import_step(path)):
            assert part.is_valid and len(part.solids()) == 1
            box = part.bounding_box()
            expected = (-32, -12, 0, 32, 12, thickness)
            assert math.dist((*box.min, *box.max), expected) < 1e-5
            volume = (64 * 24 - 2 * math.pi * 3**2) * thickness
            assert abs(part.volume - volume) < 1e-4

            rims = part.edges().filter_by(bd.GeomType.CIRCLE)
            assert len(rims) == 4
            for x in (-22, 22):
                for z in (0, thickness):
                    center = bd.Vector(x, 0, z)
                    assert any(
                        abs(edge.radius - 3) < 1e-5
                        and (edge.arc_center - center).length < 1e-5
                        for edge in rims
                    ), (x, z)
        print(path.name, part.volume, "mm³")
```

Shift both cutters 1 mm to see the position check fail at unchanged volume.
These tolerances test a simple numerical round trip. Choose tolerances for
the actual exchange and specify manufacturing allowances separately.
If a translator splits circular edges into arcs, compare their supporting
circles and coverage instead of counting edges.
