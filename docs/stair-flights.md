# Joined two-flight stairs

`stair_flights` constructs a bounded closed solid with two ascending flights and
one intermediate landing. Discover the exact request through
`describe_operation` before submitting it. Construction appends to the source
mesh without modifying its existing geometry or attributes.

`origin` is the first landing's lower left corner in the horizontal plane.
`direction` supplies the first flight's horizontal forward axis and is normalized.
`left_quarter` turns the second flight 90 degrees left; `right_quarter` mirrors
that layout. Their intermediate landing is a width-square. `left_half` and
`right_half` return alongside the first flight with a width by twice-width
intermediate landing and no gap between the two flights. The shared interface
has only its exposed upper wall; there are no overlapping internal faces.
No railings, openings, unsupported slabs, or arbitrary flight chains are implied.

The two `flight_riser_counts` are each 1 through 32. Every riser has the same
height `(end_elevation - start_elevation) / sum(flight_riser_counts)`.
There is one authored `tread_depth` horizontal interval per riser, including
the final tread at the upper floor elevation. The intermediate landing is at
`start_elevation + first_count * riser_height`. Start and end landings extend
by `start_landing` and `end_landing` along their respective flight axes. All
widths and horizontal distances are positive. The end floor must be above the
start floor, and the constant bottom must be below the start floor.

Controls retain authored f64 arithmetic until ordinary f32 positions are emitted.
Nonfinite controls, zero direction, invalid dimensions, and distinct generated
positions collapsing to the same represented point reject. Existing polygon,
planarity, topology, and resource guards remain active; no target rounding or
relaxed guard is used. Large translated or nearly coincident layouts can reject.

The planner partitions the footprint into rectangular cells and emits only its
boundary. All side panels share elevation bands, so neighboring panels and
flight interfaces have matching edges. Every generated face has four corners;
large stair contours do not bypass the polygon corner limit. Output roles are
`faces`, `treads`, `risers`, `landings`, `sides`, and `bottom`. The exposed wall
between return flights belongs to `sides`. Grid subdivisions can split a tread,
landing, or riser into several faces; obtain and count-check regenerated roles
instead of assuming one face per architectural element. UV0 uses physical local
horizontal coordinates on level faces and horizontal/elevation coordinates on
vertical faces. All new faces receive the authored material.

The focused model unit tests independently integrate signed volume and audit
oppositely oriented edge pairs for all four layouts, changed dimensions and
counts, the maximum count, and invalid or represented-collapse cases. These
are CPU planner/reference checks; actual GPU execution must be reported
separately by the executor that ran it.
