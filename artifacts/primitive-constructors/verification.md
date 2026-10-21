# Primitive constructor verification

One recorded release GPU-default JSONL run on **Apple M5 Pro / Metal**, 35 requests across five shapes, all passed. Each constructor produced one closed connected component with no detected surface intersections. Euler characteristic is 2 except the torus (0). Volume references are independently computed for the faceted geometry, rather than smooth analytical solids; all relative errors are below 1e-5.

| Shape/viewer | Vertices | Triangles | Expected faceted volume | Observed volume | Screenshot |
| --- | ---: | ---: | ---: | ---: | --- |
| [sphere](sphere.html) | 114 | 224 | 3.926596389 | 3.926596055 | [sphere.jpg](sphere.jpg) |
| [cone](cone.html) | 18 | 32 | 2.551222882 | 2.551222788 | [cone.jpg](cone.jpg) |
| [frustum](frustum.html) | 34 | 64 | 4.673840321 | 4.673840432 | [frustum.jpg](frustum.jpg) |
| [torus](torus.html) | 192 | 384 | 13.225539423 | 13.225538905 | [torus.jpg](torus.jpg) |
| [capsule](capsule.html) | 130 | 256 | 3.406587536 | 3.406587201 | [capsule.jpg](capsule.jpg) |

All five viewer exports were visually inspected. Shape parameters, volume errors and topology are retained in the [report](report.json). The [driver](driver.py) records [commands](commands.jsonl) and [responses](responses.jsonl), exports native documents and OBJ, and refuses to overwrite existing evidence. Constructor constants are computed on the CPU using the owned profile/revolve implementation, then constructed with existing GPU literal recipes. No GPU trigonometry or performance claim is made.

[Full milestone verification](../bent-hollow-tube/verification.md) · [API documentation](../../docs/sweep-and-constructors.md)
