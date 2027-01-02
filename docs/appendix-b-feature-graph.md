# Appendix B – Feature-graph schema

## Document information

This appendix completes section 5 of the Pflichtenheft and "Geometry worker, feature graph and stable references" of the architecture. `git log -p` on this file is its history.

**Basis.** The R0 reference tests ACW-17 (inside one part) and ACW-18 (between two parts), in `spike/references/`. Their README has the measurements behind the rules in section 5.

**Files.**

- `appendix-b/feature-graph.schema.json` (JSON Schema 2020-12) holds the structure.
- `appendix-b/chassis.feat.json` is the sample.
- `spike/appendix-b/check_graph.py` checks a part file against the schema and the rules in section 6.

From R1, the schema in `schemas/` is generated from the Rust definition, and it must accept the same files (NF-24).

## 1. Scope

Every part is one file, `parts/<part>.feat.json`. It is the source of truth for the part (AD-02). The script `parts/<part>.py` is generated from it as a read-only view and is never parsed back.

The file holds what the user and the AI decided:

- the ordered features;
- their inputs as expressions with units;
- the names they refer to;
- the intent behind each feature.

It never holds:

- numbers from the fit table: a hole stores its kind and size, and the core takes the diameter from `targets.lock` (AD-04, AD-13, F-503);
- a standard part's dimensions: it stores its kind and size, and the core takes them from the rules engine's tables (AD-04, F-401);
- hashes, versions or lifecycle status: the core derives them (AD-14);
- how well a way to lie on the plate scores: the core works it out for the part's target (F-506);
- meshes, solids or kernel indexes of faces and edges (F-106).

## 2. File structure

| Key | Holds | Required |
| --- | --- | --- |
| `schema_version` | The version of this schema the file follows. This appendix defines `1` | Yes |
| `part` | The part's id | Yes |
| `name` | What the part is called, such as `"Halter für den Motor"` (D-03). Absent, its id says so | No |
| `target` | A manufacturing target from `targets.lock` that overrides the project default for this part (F-800) | No |
| `bought` | `true` when the user buys the part, such as a steel rod, so nobody prints it (F-404). `false` on a mirror image that is printed although its original is bought. Absent, the part is printed, and a mirror image follows its original, unless it is cut into pieces | No |
| `orientation` | How the part lies on the plate when it prints (F-506). Absent, it prints as modeled, its +Z up | No |
| `accepted` | The print warnings the user accepted (F-900). Absent, there are none | No |
| `supports` | `true` when the user prints the part with supports, so what supports hold is no open finding (F-900). `false` on a mirror image or a piece that prints without them although the part it follows prints with them. Absent, the part prints without, or as the part it follows | No |
| `bodies` | The ids of the part's bodies: `main`, and any helper body such as a cutter. An R1 part ends with one body, so every helper body is used up by a `boolean` | Yes |
| `aliases` | Short names that point at a face name, for people and the AI, such as `"top": "floor.end"` | No |
| `features` | The features, in rebuild order | Yes |
| `mirrored` | Whose mirror image the part is, and that it follows that part (F-111). Absent, it follows none | No |
| `split` | Where the part is cut into the pieces it is printed in, and what joins them (F-803). Absent, it prints in one piece | No |
| `piece` | Which piece of which part this one is (F-803). Absent, it is a part of its own | No |

`orientation` turns nothing in the model: the print checks and the file for the slicer turn the finished part. So it is no feature, and it does not count in the part's version (AD-14). Neither does `bought`. `orientation` holds:

| Key | Holds |
| --- | --- |
| `face` | The name of the flat face that lies on the plate, such as `"wing.end"`; never an alias |
| `up` | Instead of a face, the direction of the model that points up: `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z` |
| `load` | The axis of the model the part is mainly loaded along, `X`, `Y` or `Z`, for the score and for the check of sharp corners (F-504). Absent, the part's shape suggests one for the score, and the corners are not checked |

`accepted` changes nothing in the model either, so it does not count in the part's version. It is a list, and each entry holds:

| Key | Holds |
| --- | --- |
| `check` | The check that warned: `overhang`, `horizontal_hole`, `bridge`, `trapped_volume`, `min_wall` or `build_volume`. The other checks never warn |
| `target` | The id of the target the part was made for |
| `reason` | Why the user accepted it, in their own words, up to 300 characters. Absent when they gave none |
| `found` | What the check had found, with the fields of its result: the measured value, its limit, the faces, how many had no name, or the zones |
| `outline` | With `build_volume` only: which part that was, by its version and how it lay, such as `"9c1f… up:-Z"`. That check sees only the box, so its result does not say when the outline in it changed |

The core compares `found` with what the check gives now (Appendix A, 2.28). An entry that covers nothing any more stays, so an undo finds it again.

`mirrored` makes the part the mirror image of another part of the project, its original:

| Key | Holds |
| --- | --- |
| `of` | The id of the original, which follows no other part itself |
| `plane` | The base plane through the part's origin that it is mirrored in: `XY`, `XZ` or `YZ` |
| `intent` | The id of the reason in `intent.jsonl` (F-207) |
| `texts` | What a text of the original says here instead, by the text's id, such as `{"side_mark": "R"}`. Absent, every text says the same |

The file of such a part has empty `bodies` and `features` and no `aliases`. After every change the core gives it those of the original, with its own texts, and a last feature `mirror_image` (architecture, "Mirrored parts"). A part that goes its own way keeps these features in its file and loses `mirrored`.

`split` stands on a part that is printed in pieces. It holds where the part is cut, and which joint holds which two pieces together:

| Key | Holds |
| --- | --- |
| `cuts` | Up to 12 cuts. Each has an `id`, the axis of the part it is square to (`across`: `X`, `Y` or `Z`), where on that axis it lies (`at`, an expression), and maybe `within`: on which side of which earlier cuts it goes through the part, such as `{"c1": "after"}`. Without `within` it goes through wherever it meets the part. `named` says that somebody said where it goes, else the app found the place |
| `joints` | The joints between the pieces. Each has an `id`, its `cut`, the two pieces it is `between` (the one before the cut first), and its `kind`, as `split_joint` names them. `named` says that somebody picked the kind, else the app did. `count`, `screw` and `flip` are what the caller asked for, and `loose` is the part of its own the joint takes, such as a pin |

`piece` stands on each part that is a piece of another one:

| Key | Holds |
| --- | --- |
| `of` | The id of the whole part, which is no piece itself |
| `number` | The number engraved on it, from 1 on |
| `sides` | On which side of which cuts it lies, `before` or `after`, by the cut's id. A cut that does not reach it is not named |
| `intent` | The id of the reason in `intent.jsonl` (F-207) |

The file of a piece holds only the features that are its own: its ends of the joints, the text `piece_number`, and what somebody added to this piece alone. After every change the core puts the whole part's features before them, and a feature `cut_piece` between the two (architecture, "Split parts"). Its `bodies` may be empty, since the whole part makes them.

The file is pretty-printed with stable key order, so a git diff shows only what changed (F-100).

## 3. Values

- **Identifiers** match `[a-z][a-z0-9_]*`. Feature ids, body ids and aliases are unique within the part. Sketch entity ids are unique within their sketch. The sides of a shape have fixed names (section 4.2), which the file never lists.
- **Names** say what a part or a feature is called. A name is one line of plain text with 1 to 60 characters, in any language, with single spaces between its words and no character that nobody sees. Without one, the thing is called after its id: its words with spaces, the first with a capital, so `motor_mount` reads "Motor mount". Everything that points at a part or a feature uses the id: a reference, a file's name in `parts/`, an intent record, the undo history. So a new name breaks nothing. A name changes no geometry, so it does not count in the part's version (AD-14).
- **Quantities** are expression strings with units, such as `"6 mm"`, `"floor_t + 2 mm"` or `"90 deg"`. The core parses them, checks their units and resolves them to millimetres or degrees in double precision (F-102, NF-21). A length or angle without a unit is `INVALID_INPUT`. The expression grammar belongs to F-102 (ACW-25). `rack_arm`, `rack_travel`, `rocker_arm` and `rocker_horn` are the lengths of a car's steering, which `set_steering` writes (F-412; architecture, "Steering and wheel angles"). `scale` is a number that every expression knows without a parameter: the 7 of a project at 1:7 (F-103). A parameter of that name in an older project comes first.
- **Counts** are positive integers or expressions without a unit. A polygon's `sides` is one, from 3 to 100.
- **Points** are `[x, y]` pairs of quantities in a sketch frame (section 4.2).
- **Sizes with a name are not quantities.** A standard part stores its size's name, such as `"M3"` or `"608"`. A hole by kind stores the kind and a size name, such as `"M3"` or `"623"` for a bearing. The schema refuses a diameter on such a hole. Only a `plain` hole takes a diameter.

## 4. Features

### 4.1 Common fields

| Field | Holds | Required |
| --- | --- | --- |
| `id` | The feature's id. It never changes once the feature exists | Yes |
| `name` | What the feature is called, such as `"Holes for the battery strap"` (D-03). Absent, its id says so | No |
| `type` | One of the types in section 4.3 | Yes |
| `intent` | The id of the feature's intent record in `intent.jsonl` (F-207) | Yes |
| `suppressed` | `true` leaves the feature out of the rebuild (F-107). Its names then do not exist | No |
| `body` | The body the feature works on. Default `main`. With `operation: new` it is the body the feature makes. A `standard_part` works on none and has no `body` | No |

### 4.2 Sketch frames and entities

A sketch lies on a base plane (`XY`, `XZ`, `YZ`) with an optional offset and an optional tilt, or on a planar face.

A base plane's frame has the part origin as its origin. Its axes, and the normal that an offset and an extrude's `normal` direction follow, are:

| Plane | First axis | Second axis | Normal |
| --- | --- | --- | --- |
| `XY` | +X | +Y | +Z |
| `XZ` | +X | +Z | −Y |
| `YZ` | +Y | +Z | +X |

The normal is the first axis crossed with the second, so every frame is right-handed.

**Tilt.** A sketch's base plane can be turned about a line that lies in it, as a door on its hinge. Each section of a bent tube or of a handle is such a sketch:

```json
"on": {"plane": "XY", "offset": "rise", "tilt": {"about": "Y", "angle": "bend / 2", "hinge": "bend_r"}}
```

| Field | Holds |
| --- | --- |
| `about` | The part's axis that the hinge runs along: one of the two in the plane |
| `angle` | How far the plane turns, right-handed about `about`. Any angle |
| `hinge` | Where the hinge crosses the plane's other axis. Absent, it runs through the origin |

With a positive angle the plane leans toward:

| Plane | About its first axis | About its second axis |
| --- | --- | --- |
| `XY` | −Y | +X |
| `XZ` | −Z | +X |
| `YZ` | −Z | +Y |

- **The offset comes first.** It moves the plane along the base plane's normal, and then the plane turns. What is drawn on the hinge stays where it would be without the tilt.
- **The frame goes round with the plane,** its origin and both axes. So the sections of a bend are one sketch with other angles: the hinge is the middle of the bend, and its distance from the origin the radius. One parameter then bends the part.
- **Only a sketch takes a tilt.** A mirror, a standard part, a component, an import and a gear stand on a base plane as it is, and a line traced on a blueprint lies flat on it.

On a face, the frame is fixed by rules, never by the kernel:

- The origin is the part origin projected onto the face plane.
- The first axis is the part X axis projected onto the plane. If X is normal to the plane, the part Y axis is used.
- The second axis is the face normal crossed with the first.

The frame follows the face when an upstream edit moves it. A face reference with `"expect": "all"` accepts every piece of a split face; the pieces must lie on one plane, and then give one frame.

Hole positions use the same frame on the face they are drilled into. Standard parts use the frame of the base plane or the face they stand on.

**Entities.** A sketch holds curves, points and shapes, each with an id. An entity holds its `id` and one of these:

| Entity | Holds | What it draws |
| --- | --- | --- |
| `line` | `from`, `to` | A straight line |
| `arc` | `from`, `through`, `to` | The arc through the three points |
| `circle` | `centre`, `d`, optional `roof` | A circle by its diameter, or a round hole that closes over without support ("Roofs" below) |
| `point` | `at` | A point, such as a hole's centre |
| `rect` | `centre`, `length`, `width`, optional `corner_radius`, optional `angle` | A rectangle with sharp corners, or with round ones of `corner_radius` |
| `slot` | `width` and either `from` and `to`, or `centre`, `between_centres` and an optional `angle` | A straight slot or bar with round ends. `from` and `to` are the middles of its two ends, and `between_centres` is how far these lie apart |
| `polygon` | `centre`, `sides`, either `across_flats` or `across_corners`, optional `angle` | A regular polygon |
| `wing` | `naca`, `leading_edge`, `chord`, optional `angle`, `flipped` and `trailing_edge` | The profile of a wing by its NACA number ("Wings" below) |
| `spline` | `points`, optional `closed`, `start_angle`, `end_angle` and `smooth` | A smooth curve through 2 to 100 points ("Smooth curves" below) |
| `drawing` | `centre`, `width`, `size`, `loops`, optional `angle` | The outlines of an SVG or DXF file ("Drawings" below) |
| `outline` | `interface` | The outline of an interface, where it lies in the part (section 5.3). It is alone in its sketch |

A `rect`, a `slot`, a `polygon` and a `wing` are shapes. The file keeps a shape as its sizes, each a quantity like any other, so a rounded plate is one entity with one corner radius. The core works out the lines, the arcs and the smooth curves when it builds the rebuild request (AD-04).

- **`angle`** turns a shape about its centre, and a wing about its nose, from the frame's first axis toward the second. Absent, it is not turned. A rectangle's `length` and a slot's run lie along the turned first axis, and a polygon's first corner lies on it.
- **A slot from point to point** has no turn of its own: `from` and `to` say which way it runs. So a slot whose points follow the same parameters as the things at its ends stays with them. The first axis of the shape points from `from` to `to`, so `to` lies in the end `east` and `from` in `west`. When an end moves, the sides turn with the slot and keep their names. Two points in one place are refused, since they give no direction.
- **A polygon's width** is a diameter: `across_flats` that of the circle that touches every side, `across_corners` that of the circle through its corners. With an even number of sides, these are the widths a wrench or a caliper measures, so an M3 nut has 6 sides and `across_flats` of 5.5 mm.
- **The largest corner radius** is half the shorter of `length` and `width`. A larger one is refused, and the error names the largest that fits. At the largest, the round corners take up the two shorter sides, or all four sides of a square.

Each side of a shape has a fixed name. It stays when a size changes, so the faces swept from it keep their names (F-106):

| Shape | Straight sides | Round sides |
| --- | --- | --- |
| `rect`, and an interface's rectangle | `south`, `east`, `north`, `west` | `south_east`, `north_east`, `north_west`, `south_west`, only with a `corner_radius` |
| `slot` | `south`, `north` | `east`, `west`: its two ends |
| `polygon` | `s1`, `s2` and so on, counter-clockwise from its first corner | none |
| `wing` | `trailing`: its tail | `upper`, `lower`: the two of the published profile, also when it lies upside down |
| `drawing` | `c1`, `c2` and so on, in the order of its `loops` | the same row of names: each line, arc and circle counts |

`south` to `west` are those of a map on which the turned first axis points east and the second north. They turn with the shape. Words such as `front`, `top` or `right` would say something about the part, and a sketch can lie any way in it.

For example, `{"id": "arm", "slot": {"from": ["0 mm", "25 mm"], "to": ["reach", "sweep"], "width": "6 mm"}}` is the arm of a wishbone. It gets longer with `reach`, and `sweep` turns it.

As another example, `{"id": "plate", "rect": {"centre": ["0 mm", "0 mm"], "length": "plate_l", "width": "40 mm", "corner_radius": "5 mm"}}`, extruded as `floor`, gives the faces `floor.side[plate.south]`, `floor.side[plate.south_east]` and so on, and an edge between `floor.end` and `floor.side[plate.north]` stays rounded when the corner radius changes.

**Wings.** `naca` holds the four digits of a published profile as text, no quantity. In `6412`, the middle line rises by 6 % of the chord, at 4 tenths of it, and the profile is 12 % thick (F-101). The core works out the two smooth sides from the published formula ([NASA TM-4741](https://ntrs.nasa.gov/citations/19970008124), [NACA Report 824](https://ntrs.nasa.gov/citations/19930090976)).

- **Where it lies.** `leading_edge` is the tip of its nose. The chord runs from there along the turned first axis, and `upper` faces the second axis. `flipped` mirrors the profile about its chord, so that it pushes down, as the wings of a race car do.
- **The tail** is flat and `trailing_edge` thick. Absent, it is as thick as the thinnest wall the part's target prints: the perimeters its material needs, each as wide as the printer lays them (F-504). So another target can move it, which `set_target` lists (F-805). A profile whose published tail is thicker keeps that one, and so does a part without a target.
- **At most half the profile's own thickness**, else the profile would bulge at its end. A larger `trailing_edge` is refused, and the error names the largest that fits. The default stops there too. A few thick profiles that curve most at 9 tenths take less: a tail that makes a side cross itself is refused as well. The thickness is added toward the tail, so the front of the profile stays as published.

For example, `{"id": "main", "wing": {"naca": "6412", "leading_edge": ["0 mm", "0 mm"], "chord": "45 mm", "angle": "8 deg", "flipped": true}}`, extruded by 230 mm as `front`, gives `front.side[main.upper]`, `front.side[main.lower]` and `front.side[main.trailing]`.

**Smooth curves.** A `spline` runs through its points in their order, without a corner. It is one curve with one name, as a line is, so a face swept from it is `f.side[<id>]` however many points it has.

- **Its form** follows from the points alone: a cubic curve whose bend has no jump, with the [centripetal](https://doi.org/10.1016/0010-4485%2889%2990003-1) spacing, which keeps it from swinging out where points lie close together. The core works out its control points (AD-04, NF-09).
- **`closed`** runs on from the last point to the first, as smooth there as elsewhere. The curve is then an outline by itself, and has no ends. It takes 3 points or more, and the first is not given again.
- **`start_angle` and `end_angle`** say which way the curve runs at its first and its last point, from the frame's first axis toward the second. Absent, the points near the end decide. With one of them, or a smooth end, two points are enough.
- **`smooth`** names the ends, `start`, `end` or `both`, that carry on the one line or arc they meet, so nobody works out an angle and the curve follows when that line moves. An end that meets nothing, a second curve or another spline is refused.
- **A curve that crosses itself** is refused, and the error names the two stretches between points where it does.

**Drawings.** A `drawing` holds the closed outlines that the app found in a file the user brought in (F-701; architecture, "Outlines from drawings"). `drawn_over` names the file (section 4.3), and a sketch with a drawing without it is refused. The outlines stand in the sketch itself, so it rebuilds without the file. Other entities may stand beside them, such as a plate drawn round a logo.

| Field | Holds |
| --- | --- |
| `centre` | Where the middle of the box round all outlines lies |
| `width` | How wide that box is before it is turned: a quantity like any other. The height follows |
| `size` | The width and the height of the box in the file's own units |
| `loops` | Each outline as text, in the same units, about the middle of the box |

- **An outline as text** has letters and numbers with one space between them. `M x y` is where it starts. `L x y` is a line to a point, and `A mx my x y` an arc through the first point to the second. It ends where it started. `O x y d` alone is a circle by its middle and its diameter.
- **Inside and outside** follow from how the outlines lie in each other: one inside another is a hole in it, and one inside the hole is solid again. Outlines neither cross nor touch.
- **At most 2,000 curves,** in all outlines together, and every point lies in the box. A text that is none of this is refused, and the error quotes nothing of it (NF-12).
- **No tool writes `size` or `loops`** but `add_drawing` (Appendix A, 2.56). The others move, turn and size a drawing.

For example, `{"id": "outline", "drawing": {"centre": ["0 mm", "8 mm"], "width": "logo_w", "size": [30, 20], "loops": ["M -15 -10 L 15 -10 L 0 10 L -15 -10", "O 0 -4 6"]}}` is a triangle with a round hole in it. Cut as `logo`, its walls are `logo.side[outline.c1]` to `logo.side[outline.c4]`.

**Roofs.** The top of a round hole that lies on its side hangs over as it prints. A `roof` closes it with flat sides that need no support (F-505). A `circle` and a `hole` (section 4.3) take one, with the same fields:

| Field | Holds |
| --- | --- |
| `shape` | `teardrop`: two sides that meet in an edge. `flat`: the same sides, cut off level at the height of the circle |
| `toward` | The way the roof points, which is up as the part prints: an angle from the frame's first axis toward the second |

- Both sides lean 45 degrees from `toward`. They run on from the round wall without a corner, so the hole keeps its diameter everywhere it is round: over three quarters of the circle. Nothing of the circle is lost. The edge of a teardrop stands 1.41 times the radius from the centre, and a flat top is 0.83 times the radius wide.
- The core works out the outline from the diameter and `toward` (AD-04). It does not know which way is up: `toward` is a number, and a part that is turned later keeps it.
- The round side of a circle `c` keeps the name `side[c]`. Its flat sides are `side[c.left]` and `side[c.right]`, seen along `toward` with the frame's normal up, and `side[c.flat]`.

### 4.3 Feature types

Every feature type of F-101 is here. "Output names" are the faces a feature names when it makes them (section 5.1). Here `f` is the feature id, and `<curve>` the name of a curve of the sketch: the id of a line, an arc or a circle, or `<shape>.<side>` for a side of a shape (section 4.2).

| Type | Inputs | Output names |
| --- | --- | --- |
| `sketch` | `on` (a plane, which may be tilted, or a face), `entities`: lines, arcs, circles, splines, points, drawings and shapes, each with an id (section 4.2). `constraints` is reserved for F-108 (R2) and is empty in R1. Optional `drawn_over` (the file it was drawn over, named as an `import` names it) and `traced` (which edge of a body its line is) | none; its entities name the faces made from them |
| `extrude` | `profile` (a sketch id), `distance` (the total length, or `through` for a cut), `direction` (`normal`, `reverse`, `symmetric`), `operation` | `f.start`, `f.end`, `f.side[<curve>]` |
| `revolve` | `profile`, `axis`, `angle` (default 360 deg), `operation` | `f.side[<curve>]`; `f.start` and `f.end` when the angle is below 360 deg |
| `loft` | `profiles` (two or more sketch ids), `ruled`, `guides` (the lines it follows), `operation` | `f.side[<curve of the first profile>]`, `f.start`, `f.end` |
| `sweep` | `profile`, `path` (a sketch of lines, arcs and splines that stay open, so no circle, no closed spline and no shape), `operation` | `f.side[<curve>]`, `f.start`, `f.end` |
| `fillet` | `edges` (edge references, each with an `id`), `radius` | `f.face`: all new faces; `f.face[<id>]`: those from the edge reference with that id |
| `chamfer` | `edges`, `distance`, optional `distance2`. `distance` lies on the edge's first face, `distance2` on its second | as for `fillet` |
| `shell` | `open` (one or more face references), `thickness`, `direction` (`inward`, `outward`) | `f.inner[<outer face name>]`; an opened face becomes the rim and keeps its name |
| `boolean` | `operation` (`add`, `cut`, `intersect`), `tool` (a body id). The tool body is used up | none; the feature's body takes the names of both bodies |
| `pattern` | `features` (earlier feature ids), and either `linear` (`direction`, `count`, `spacing`) or `polar` (`axis`, `count`, `angle`, default 360 deg). `count` includes the original | `f[i]/<name>` for copy `i` (1 to count − 1) of every name of the patterned features; the originals keep their names |
| `mirror` | `features`, `plane` | `f[1]/<name>` for every name of the mirrored features |
| `mirror_image` | `plane` (`XY`, `XZ` or `YZ`): the whole part, as the features before it made it | none; every face keeps its name |
| `cut_piece` | `sides`: the cuts that bound the piece, each with its `cut` id, `across`, `at` and the `side` that stays | `f[<cut id>].face`: the flat face each cut makes; every other face keeps its name |
| `hole` | `on` (a face); `at`: a list of points, each with an `id`, or a sketch whose point entities give the points and their ids and lie on the face's plane, or `{"component": id, "item": "mount.holes"}`, `"item": "shaft"`, `"item": "middle"` or `"item": "m1"` for a `component` feature of the part, or the same with `"placed": place` for one that stands in the project by itself, or an interface's hole points (section 5.3); `kind`; `size`, or `diameter` (only for `plain`); optional `depth`; optional `roof`; optional `bridge` | `f[<id>].wall`, `f[<id>].roof` (the flat sides of its roof), `f[<id>].bridge` (the inner side of the layer that closes it, or the steps of a bearing seat's shoulder), `f[<id>].floor` (blind holes but a bearing seat), `f[<id>].nut` (a captive nut's pocket: its sides and its floor), `f[<id>].seat` (a bearing seat's floor, the shoulder its bearing sits on), `f[<id>].opening` (the hole through a bearing seat's shoulder) |
| `standard_part` | `on` (plane or face); `at`: a list of points, each with an `id`, or `{"sketch": id}`, whose point entities lie on the plane, or `{"hole": id}`, an earlier `hole` feature whose holes run square to the plane; `kind`; `size`; optional `style`; `length` (screws and shafts); optional `offset` along the plane's normal; optional `reverse` | `f[<id>].<role>`, with the roles in "Standard parts" below |
| `component` | `component` (its id in `components.lock`); `on` (plane or face); optional `at` (a point in the plane's frame, default its origin); optional `turn` about the plane's normal; optional `offset` along it; optional `reverse`; optional `length` | the roles in "Components" below: `f.seat`, `f.outer`, `f[m1].wall` and so on |
| `import` | `file` (its name in `references/`: a SHA-256 with `step`, `stl`, `3mf` or `obj`); `on` (plane or face); optional `unit`, only for STL and OBJ (`mm`, `cm`, `m` or `inch`, default `mm`); optional `full_size`; optional `up` (`+X` to `-Z`, the axis of the file that points out of the plane, default `+Z`); optional `origin` (`file`, the default, or `base`: what of the file lies at the point); optional `at` (a point in the plane's frame, default its origin); optional `turn` about the plane's normal; optional `offset` along it; optional `reverse` | `f.face[1]`, `f.face[2]` and so on, in the order of the file |
| `pin` | `on` (a face); `at` as points, a sketch's or an interface's, as for a `hole`; `end` (`pin` or `hole`); `diameter`; `length`; `fit` (`press`, `sliding` or `loose`) | `f[<id>].outer` and `f[<id>].top` (a pin's side and tip); `f[<id>].wall` and `f[<id>].floor` (its hole's) |
| `alignment_pin` | as for a `pin`; `diameter` is a dowel pin size (ISO 8734) | as for a `pin`, and `f[<id>].chamfer` (at the pin's tip, or at the hole's mouth) |
| `dovetail` | `on` (a face); `from` and `to` (points in the face's frame), or `at` as an interface's points with `length`; `end` (`tail` or `slot`); `depth`; optional `width` at the face, by default 4 times the depth; optional `sloped` (`start` or `end`); `fit` | `f.side[left]` and `f.side[right]` (the flanks on each hand, walking from `from` to `to`); `f.top` (a tail's) or `f.floor` (a slot's); `f.start` and `f.end` (a slot's only where it stops inside the part); at an interface each as `f[<id>].<role>` |
| `snap_fit` | `on` (a face); `at` as for a `pin`; `end` (`hook` or `catch`); `toward` (an angle in the face's frame), which an interface gives instead; `length`; `width`; `undercut`; `use` (`once` or `repeated`); `fit` | a hook's `f[<id>].side[front]` (the barb's side), `.side[back]`, `.side[left]` and `.side[right]` (on each hand, looking the way the barb points with the face's normal up), `.top`, `.chamfer` (the lead), `.under` (the barb's underside), `.face[front]` and `.face[back]` (the root's fillets); a catch's `f[<id>].side[front]` and `.side[back]` (its ends toward the arm's tip and toward its root), `.side[left]` and `.side[right]` (on each hand, looking along `toward` with the face's normal up), and `.floor` where it stops inside the part; at an interface also `.chamfer`, where the wall's edge is cut back |
| `split_joint` | `on` (a face); `at`: a list of points, each with an `id`, its place `at` and `toward` (an angle in the face's frame), and for a `tab` or a `lug` an optional `sloped` (`start` or `end`), or an interface's points; `shape`; `end` (`plug` or `socket`); `length`, `width`, `depth`, `wall` and an optional `tip` as the shape takes them; `fit`, on every shape but a `lug` | `f[<id>].<role>`, with the roles in "Joints of a split part" below |
| `text` | `on` (a face); `text`, one line; `style` (`engraved` or `raised`); `height` of a capital; `depth`; `at` (a point in the face's frame); optional `align` (`left`, `center`, `right`, default `center`); optional `angle` (default 0 deg) | an engraved text's `f.wall` and `f.floor`, a raised one's `f.outer` and `f.top`, each for all its letters |
| `gear` | `on` (plane or face); `teeth`; `module` or `diametral_pitch`; `width`; optional `pressure_angle` (default 20 deg); optional `bore` (`diameter` of the shaft, optional `fit`, optional `across_flat`); optional `at` (a point in the plane's frame, default its origin); optional `turn` about the plane's normal; optional `offset` along it; optional `reverse`; optional `backlash`; `operation` (`new` or `add`), or `bought` instead | `f.start` and `f.end`, `f.teeth` (the sides, tips and roots of all its teeth), `f.bore`, and `f.flat` in a bore with one |

`operation` on a profile feature is `new`, `add`, `cut` or `intersect`:

- `new` makes the body named in `body`, by default `main`. Each body is made once.
- The other operations change the body named in `body`, which an earlier feature made.

A pocket is an `extrude` with `cut`. A helper body, such as a cutter, is made with `new` and used up by a `boolean`.

A profile feature names its caps `start` and `end`. For the `normal` and `reverse` directions, `start` lies on the sketch plane. A `symmetric` extrude has no cap there: its `start` is the cap on the reverse side, and its `end` the cap on the normal side. `distance` is always the total length. A cut whose `distance` is `through` runs past the whole body, so it makes no `end`; a `symmetric` one runs past it both ways and makes no `start` either. The names stay right when an extrude points down. Aliases such as `top` give the names people use.

A loft runs through its profiles in their order. With `ruled`, and through two profiles, its sides are straight from each profile to the next. Otherwise they are one smooth surface that runs through every profile and bends without a jump across it. A profile shapes the loft near it: with profiles spaced evenly, what moving one does falls to about a quarter with each profile further on. A sharp turn still swings out beside it, so draw one as two lofts, or with profiles closer together. A smooth loft does not turn back on itself: the profiles before and after one lie on opposite sides of its plane.

The profiles of a loft need neither the same shape nor as many corners. A corner runs to the corner beside it on the next profile, or to a point of its outline where there is none, so a circle can become a rectangle of 40 x 2 mm and a circle again. Between a circle and a profile with corners the loft has one side for each edge of that profile. It leans to no side when both lie even about one axis.

A side of a loft is a flat face when it comes out flat, as the back of a side pod does whose profiles all end at the same line. It then takes a sketch, a hole and a place in the assembly, like any other flat face, and its name is the same as that of a curved side. A side that is off by a thousandth of a millimetre is curved: give the profiles the same coordinate there. With straight sides through three profiles or more, each side has one face for each gap between two profiles, all under one name. A reference to such a side needs `"expect": "all"` (section 5.2), and the faces must lie in one plane.

`guides` are lines the loft keeps to between its profiles, such as the edges of a nose cone traced on a blueprint (F-700). Each names in `line` an earlier sketch with one open curve, and in `side` the way it lies from the middle: `+X`, `-X`, `+Y`, `-Y`, `+Z` or `-Z`. With `mirrored` the line stands for the other side too, about the middle of the part. The profiles then give the shape of the loft, and the lines its size. Each profile is stretched to its lines, and between two profiles the shape goes over from the one to the other.

A line has to reach from the first profile to the last and run along the loft without turning back. Its plane does not matter, only how far along and how far across each place lies. Every side has one line at most. A side without a line keeps the size of the profiles, which goes over between them as the shape does. `ruled` and `guides` exclude each other.

A loft that would run through itself stops with `KERNEL_FAILED`, and the message says what would work:

- Two profiles with notches in different places, such as a C and a T, can be too unlike: the sides between them would run through each other. Loft the profiles without their notches, and cut the notches with a loft of their own.
- A smooth loft can swing out by more than it is thick, or past one of its profiles where they are spaced unevenly. Straight sides make it.
- Two profiles in a row may lie in one plane when one surrounds the other, as at the top of a cup. Beside each other they would leave a fin without thickness. Move one of them out of that plane.
- Where the plane of one profile cuts through its neighbour, sides would pass through a flat end. Move or turn one of the two.
- A loft that comes back to where it was can meet itself there. Move the profiles apart, or make it as separate lofts.

`drawn_over` says that a sketch was drawn over a file the user brought in (F-704). It changes no shape, and the sketch rebuilds without the file. The file's entry in `references.lock` stays as long as the sketch does, so its license goes with whatever is made of the sketch (F-709). For a sketch of a drawing it is the SVG or DXF file. For a line traced on a blueprint the file is an image, and `traced` is `top`, `bottom`, `side`, `other_side` or `front`: the edge of a body it is (Appendix A, 2.53). It changes no shape either.

A fillet or chamfer blends each named edge together with the edges tangent to it, as the kernel does. Every new face along that chain takes the name of the edge reference, so a reference to the top edge of a box with rounded corners rounds the whole rim. Two references whose edges lie on one chain are refused with `INVALID_INPUT`.

A shell with no opened face would give no hollow, so `open` names one face at least. A shell's names stay on the outside of the part. Inward, the faces the shell leaves alone keep their names, and the face offset from a face named `n` is `f.inner[n]`. Outward, `n` moves to the face offset from it, and the original face, now inside, becomes `f.inner[n]`. A body with curved sides opens at its ends, and also at flat faces along its sides, such as a flat underside. The kernel cannot open a face that meets a kept face smoothly, as a rim rounded before the shell does. The rebuild then stops with `KERNEL_FAILED` and names both faces. Round such a rim after the shell.

The wall of a shell is as thick as `thickness` everywhere, or the rebuild stops with `KERNEL_FAILED` and says what would work. A corner rounded more tightly than an inward wall is thick has no inner face: its neighbours meet there in a sharp edge, and `f.inner[n]` of that corner is `REF_NOT_FOUND`. A body with curved sides, such as a loft, takes a shell best right after the feature that makes it, before others cut or join it. So does a body that gets bosses or holes narrower than twice the wall. Beside a step the wall is thicker than `thickness`, up to the corner where the far sides of two faces meet.

A pattern or a mirror copies what each listed feature added to or cut from its body, as that feature made it. It adds or cuts the copies in order: copy 1 of every listed feature, then copy 2, and so on. It copies extrudes, revolves, lofts, sweeps, holes, pins, alignment pins, dovetails, snap fits, split joints, patterns and mirrors on its own body, a pattern text as well, and standard parts, whose copies stand beside the bodies too. A pattern or a mirror of standard parts alone needs no body. A listed feature that intersects is refused. One that made the body with `new` is copied as an `add`. A listed pattern or mirror gives its copies, not the features it copied: to mirror a hole together with its pattern, list both.

A `linear` pattern moves copy `i` along its direction by `i` times `spacing`. A `polar` pattern turns copy `i` about its axis by `i` steps. With `angle` at 360 deg, the step is 360 deg / `count`, so the instances spread evenly round the turn. Below 360 deg, the step is `angle` / (`count` − 1), so the first and the last instance lie `angle` apart. A `count` of 1 makes no copies.

A hole is a cylinder drilled from its face into the part, against the face's outward normal. A `through` hole runs through the whole part.

List entries that make faces carry ids: a hole's points, and a fillet's or chamfer's edge references. Names use these ids, never positions in a list. Deleting an entry therefore leaves the other names alone, and a reference to the deleted entry is `REF_NOT_FOUND`.

Hole kinds follow F-503: `plain`, `clearance`, `heat_insert`, `tapped`, `captive_nut`, `bearing_seat`. Only `plain` and `clearance` take a `depth`; a missing one means through. The core takes the other kinds' depths from the standard part and the fit table of `targets.lock`, and refuses a `depth` on them. A heat insert's hole is as deep as its maker's hole, a tapped hole goes twice its thread's diameter deep, and a bearing seat is as deep as its bearing is wide. A captive nut's hole goes through, with a hexagonal pocket at its start as deep as the nut. A bearing seat leaves a shoulder under its bearing, with a smaller hole through it. A hole's centre may lie in a round hole of its face that the new hole covers, coaxial and no wider, so a part can hold a bearing seat on each side of one shoulder (section 5.4).

A hole's **`roof`** is the one of section 4.2, in the frame of its face. Its size stays the one the kind and the fit table give. Only a `plain`, a `clearance` and a `captive_nut` hole take one, the last for its screw hole: an insert, a thread and a bearing hold on to the wall all round, so theirs stays round.

**`bridge`**, true or absent, lets a hole print without support where it gets narrower (F-505). In a bearing's seat it builds the shoulder in steps, as below. In every other hole it closes a narrower hole over a counterbore with one layer. Where the counterbore opens downward, the ceiling round the narrower hole would hang over it as a ring. With the layer across, it prints as one bridge from side to side, and the user drills the layer out after the print. The layer is as thick as one layer of the target's print settings, or half the nozzle's diameter where they name none, so a hole with a `bridge` needs a target.

- A blind hole closes what other holes cut out over its floor, so it comes after them in the list.
- A captive nut closes its screw hole over the pocket.
- A hole that runs through is closed at the face it starts from, such as the floor of a counterbore an earlier feature cut.
- A bridge that closes nothing is refused with `INVALID_INPUT`: nobody would drill it out. So is one over a counterbore that is open at its side, where it cuts the part's edge or another cut: the layer would stand out there, held on nothing.

**The steps of a bearing's shoulder** are one layer high each, and nothing has to be drilled out. The first layer leaves a square open that is as wide as the opening and whose corners reach the seat's wall. So it prints as four straight bridges from wall to wall, and the bearing sits flat on them. The next layers leave an octagon open and then a polygon of 16 sides, as far as the nozzle needs them: what is left of the round opening's edge hangs over by no more than prints.

- They are cut out of the shoulder, so they are built in either order of two seats, and also where the opening of one runs through the other. A wheel's hub with a seat in each end prints with steps in the lower one.
- The seat, its depth and its opening keep their sizes. `.seat` is four pieces of one flat face, which a reference takes as one (section 5.2). The sides and the undersides of the steps are `.bridge`.
- A shoulder no thicker than its steps is refused with `INVALID_INPUT`, also where a pattern or a mirror puts a copy of the seat. Two seats with steps, back to back, need room for the steps of both. As for every hole, the material there at that place in the list counts: a feature further down may still cut into the steps.
- The seat of a bearing 26 mm wide or more still spans over 10 mm, so the bridge check goes on to warn.

**Standard parts** are screws, nuts, heat inserts, ball bearings and shafts (F-401). They are references that stand beside the part's bodies, so a clearance or a seat can be measured against them. They are in no body: no feature cuts them or joins them, and volume, mass, bounding box, checks and exports leave them out. Only the glTF of the whole assembly shows them (Appendix A, 2.10). They cut nothing either: a screw needs its own `hole`.

The core takes the dimensions of the size from the rules engine's tables, each with its source, and gives the worker finished numbers. They are nominal. The part is the envelope that matters for a clearance: a thread is a plain cylinder at its nominal diameter, a nut has no chamfered corners, a heat insert is as wide as its knurls, a bearing is one ring whose chamfers stand for its corner radii, and a countersunk head runs out to its sharp edge. A button head's flat top is not in its standard; the worker gives it a radius of 0.75 of the hexagon's width across flats, which holds the whole hexagon.

Each part stands on the plane `on` names, seen from the side its normal points to:

| `kind` | `style` | Where it stands | Roles of its faces |
| --- | --- | --- | --- |
| `screw` | `socket_head` (default), `button_head` | The underside of the head lies on the plane. The shank goes in | `top`, `socket` (its six sides and its floor), `head`, `under`, `shank`, `bottom` |
| `screw` | `countersunk` | The head's top is flush with the plane. The screw goes in | as above, without `under`: the cone is `head` |
| `nut` | `hex` (default), `thin` | It stands on the plane | `top`, `bottom`, `flats` (all six), `bore` |
| `heat_insert` | none | Its top is flush with the plane. It goes in | `top`, `bottom`, `outer`, `bore` |
| `bearing` | none | It stands on the plane | `top`, `bottom`, `outer`, `bore`, `chamfer` (all four) |
| `shaft` | none | Its top is flush with the plane. It goes in | `top`, `bottom`, `outer` |

- **`length`** is a screw's nominal length, one of those it is sold in, or a shaft's length. The other kinds have the length their size gives. A countersunk screw's length includes its head.
- **`offset`** moves the parts along the plane's outward normal, and a negative one into the surface. **`reverse`** turns each part round the frame's first axis at its point, before the offset. `top` stays the part's own top.
- **A hexagon** has two corners on the frame's first axis, so two of its flats run along that axis.
- **At holes**, each part stands where the axis of a hole meets the plane, and takes the id of the hole's point. The plane may be another face than the one the holes start from, such as the far side for a nut. The copies a pattern makes of a hole are not among its holes: copy the standard part with the same pattern instead.
- A point need not lie inside the face `on` names: a screw stands over its hole.

**Components** are the bought parts that a part is built round and that no table of standard parts holds: a motor, a servo, a battery, a wheel, a shock (F-400). Like a standard part, a `component` is a reference beside the part's bodies. It is in no body, volume, mass or check, in no export but the glTF of the whole assembly (Appendix A, 2.10), and it cuts nothing.

- **The feature holds no size.** Every size comes from the component's spec, which the project pins in `components.lock` under the id in `component` (F-402; architecture, "Files"). So a part cannot say another size than its project, and a component is as large in a project of any scale (F-407). The core gives the worker finished numbers (AD-04).
- **Where it stands.** Its mounting face lies on the plane `on` names, with the middle of its body at `at`. Seen from outside, its length runs along the frame's first axis, and `turn` turns it counter-clockwise from there. The body stands out of the plane. What it mounts with goes in: a motor's boss and shaft, and the part of a servo's body below its ears. `offset` moves it along the plane's outward normal. `reverse` turns it round the frame's first axis, so its body goes in where it stood out.
- **One held by its eyes lies down.** A shock and a ball joint rest with the flat side of their eyes on the plane. The middle of the first eye is at `at`, and the rest reaches along the frame's first axis: to a shock's second eye, or to the end of a ball joint's shank. A drive shaft, a differential and a wheel stand like a motor, with their axis square to the plane.
- **`length`** is how far apart the two eyes of a shock are at this place, between the shortest and the longest its spec allows. Without it, the shock is as long as it goes. The core refuses it for a component of one length. It changes where `m2` is and what is drawn, and never the spec. Of a differential whose spec has no `shaft`, it is how long the case is between the two outputs: the case stands on the plane then, and the outputs are not drawn. Without it, the body is as long as the spec says, over both outputs.
- **Its faces.** A component has the faces its spec gives it, and no others:

| Part of it | Roles of its faces |
| --- | --- |
| Body | `seat` (the mounting face, on a servo the underside of its ears), `top` (the far end), `bottom` (the near end, where the body reaches below the mounting face); `outer` round a round body, or `side[east]`, `side[north]`, `side[west]` and `side[south]` |
| Ears | `side[flange.east]` and so on, and `face[flange]`, the side of the ears away from the mounting face |
| Boss | `side[boss]`, `face[boss]` |
| Shaft | `side[shaft]`, `side[shaft.flat]` where it has a flat, `face[shaft]` |
| Shaft at the far end, as in a differential | `side[shaft_far]`, `face[shaft_far]` |
| Hole for a shaft, as in a wheel | `bore` |
| Rim of a wheel | `side[rim]` round the room inside it, whose floor is the `seat` |
| Hex a wheel is turned by | `side[hex]` and `face[hex]` |
| Eye | `side[m1]` round it, `face[m1]` on the plane, `face[m1_far]` opposite, and `side[m1_neck]` where the bar behind it is wider than the eye |
| End whose eye nobody knows, as wide as the body | `side[m1_end]` round it, `face[m1_end]` outside, `face[m1_end_in]` towards the other end |
| Shock between its eyes | `side[housing]` and `face[housing]`; `side[spring]`, `side[spring_in]`, `face[spring_near]` and `face[spring]`; `side[rod]` and `face[rod_near]` |
| Shank of a ball joint | `side[rod]`, `face[rod]`, and `f[rod].wall` and `f[rod].floor` for its thread |
| Drive shaft | `side[rod]` round the bar; `seat`, `side[near]` and `face[near]` at the near end; `face[far]`, `side[far]` and `top` at the far one |
| Mounting holes | `f[m1].wall` and so on, and `f[m1].floor` for one that ends inside |

- **Its mounting holes** are `m1`, `m2` and so on, in the order of the spec. The eyes of a shock are `m1` and `m2`, and that of a ball joint `m1`. On a circle, they follow each other counter-clockwise from the angle the spec gives, by default the component's first axis. In a rectangle, they go counter-clockwise from the corner in the south-west.
- **Holes at a component.** A `hole` whose `at` names the component is drilled where the component has its own: at `mount.holes` one for each mounting hole, with its id, at `m1` that one alone, or at `shaft` one on the shaft's axis, with the id `shaft`. At `middle` it is one in the middle of the component, for the shaft of a round one that nobody has measured. Its id is `shaft` too, so its faces keep their names. A hole by kind goes only to the mounting holes that take its thread, so `M3` leaves an `M4` pair alone. The hole's face is square to the component's axis, and may be any face of the part, such as the far side. Moving, turning or changing the component moves the holes with it.
- **No copies.** A pattern and a mirror refuse a component: each one bought is a feature of its own.

**Imports** are STEP, STL, 3MF and OBJ files the user brings in to design around or after, such as a maker's model of a motor or a scanned body (F-700, F-704). An `import` is a reference like a component: beside the part's bodies, in no body, volume, mass, check or export, and it cuts nothing.

- **The file.** The feature names it by the SHA-256 of its bytes, so it always means the file it was made with. The file lies in the project's `references/`, and `references.lock` says where it came from and under which license (F-709; architecture, "Files brought in").
- **Its size.** A STEP and a 3MF file say what their unit is. An STL and an OBJ file do not, so `unit` does. With `full_size` the model is as large as the real thing, and the project's scale makes it smaller (F-103). Without it, the model is as large as it is meant to be: the motor goes into a 1:7 car as it is. The core works out one factor and gives it to the worker (AD-04).
- **Where it stands.** `up` points out of the plane, or into it with `reverse`. Seen from outside, the file's X axis lies along the frame's first axis, or its Y axis where X points out. `turn` turns it counter-clockwise from there. `origin` says what lies at the point: the file's own origin, or the middle of its underside.
- **Its faces** are `face[1]`, `face[2]` and so on, in the order they stand in the file. A STEP file says itself what shape each face has. The other kinds have only triangles, so the worker finds the faces: triangles in one plane are a flat face, strips round one axis are a round face with a radius, and the rest that bends smoothly is a free face, with neither (architecture, "Imported files").
- **No copies.** A pattern and a mirror refuse an import.

**Joints** follow F-503: a pin and the hole it goes into, an alignment pin and its socket, a dovetail's tail and the slot it slides into. Each end is a feature of its own, usually in another part, and both ends carry the same layout and `fit`. The male end, a pin or a tail, is built to the layout. The core grows the female end by the fit table's clearance for `fit`, from `targets.lock` (AD-04, AD-13), so a part with a female end needs a target, as a hole by kind does. The rules are in the architecture, "Rules engine".

- **A pin** stands `length` out of the face, `diameter` wide, against the face's outward normal for its hole. Its hole is wider by twice the clearance and deeper by it, so the pin never bottoms out. Every point must lie inside the face.
- **An alignment pin** takes one of the dowel pin diameters, from 2 to 20 mm, and the rules engine adds the size's chamfer, at 45 degrees, at the pin's tip and at the socket's mouth.
- **A dovetail**'s cross-section is a trapezoid, `width` wide at the face, with flanks at 60 degrees to the face, so a tail is widest at its top and a slot at its floor. The slot keeps the clearance from the tail on its flanks and its floor, and runs the clearance past each end. The middle of the run must lie inside the face. A slot usually runs out of the part at one end or both, so the tail can slide in; it then has no `start` or `end` face there. The end that `sloped` names leans at 45 degrees: the tail gets shorter towards its top there, and the slot towards its floor, with the clearance kept square to the slope. The run must be longer than the tail is deep.

**Snap fits** follow F-503 too: a cantilever arm with a barb at its tip, the hook, and the pocket the barb springs into, the catch. Each end is a feature of its own, usually in another part, and both carry the same `length`, `width`, `undercut`, `use` and `fit`. The core sizes both from `targets.lock`, so both need a target (AD-04, AD-13).

- **A hook** is an arm standing on the face at each point, `width` wide across and centred on the point. Its barb points `toward`, an angle from the face frame's first axis, and reaches `undercut` past the arm. The barb's underside is square and stands `length` from the face; a lead at 30 degrees runs on from it to the arm's tip. The core makes the arm as thick as it may be while bending it by `undercut` keeps the strain at its root within the strain limit of the part's material, and `use: repeated` takes 60 % of that limit. An arm thicker than it is long, or thinner than a micrometre, is refused. The root has a fillet of half the thickness on both sides. A material without a strain limit, such as TPU, has no hook.
- **A catch** is a pocket cut into the face the arm slides along, centred on each point. Its `toward` is the way the arm runs along that face, from its root to its tip. The pocket is the barb's lead long along `toward`, the arm's width across, and the undercut deep, each grown by the fit table's clearance for `fit` on each side and at its floor. The barb's square underside holds against the pocket's `side[back]`, its end toward the arm's root. A catch in a wall thinner than its depth is a window, with no `floor`. `length` and `use` do not change a catch.

**Joints of a split part** follow F-507: the profiles that connect two printed pieces where they meet on a plane. Each end is a feature of its own on its own piece. The `plug` stands out of the face of one piece, and the `socket` is cut into the face of the other. Both carry the same `shape`, layout and `fit`. At each point the profile lies in the plane of `toward` and the face's normal, and runs `length` square to both, with its middle at the point. Every shape takes a `length` but a `cone`, which is turned about the face's normal through the point.

| `shape` | What it is | Takes | A plug's roles | A socket's roles |
| --- | --- | --- | --- | --- |
| `tongue` | A rail with straight sides | `width`, `depth` | `side[front]`, `side[back]`, `top`, `start`, `end` | the same, with `floor` for `top` |
| `finger` | As a tongue, through the whole plate | `width`, `depth` | as a tongue's, and `outer` | as a tongue's |
| `v` | A rail with flanks at 45 degrees and a blunt tip | `width`, `tip` | as a finger's | as a tongue's |
| `puzzle` | A rounded head on a narrower neck, through the plate. `width` is the neck | `width` | as a finger's | as a tongue's, and `chamfer` at its mouth |
| `lap` | The half of the plate toward `toward`, laid over the other piece. `width` is the whole thickness, `depth` the overlap | `width`, `depth` | `side[back]`, `top`, `outer`, `start`, `end` | `side[back]`, `floor`, `start`, `end` |
| `scarf` | A slant through the plate at 15 degrees with blunt tips | `width`, `tip` | as a lap's | as a lap's |
| `catch` | A small ridge that clicks into its groove | `tip` | as a tongue's | as a tongue's |
| `tab` | A strip behind the seam that reaches `depth` over both pieces, for glue | `width`, `depth`, `wall` | `side[front]`, `side[back]`, `top`, `bottom`, `start`, `end` | none |
| `cone` | A blunt cone with a flank at 45 degrees, which lines two faces up. `width` is its diameter at the face; it stands out by a third of that | `width` | `outer`, `top` | `wall`, `floor` |
| `lug` | A block beside the wall for a screw, `width` out of the wall and `depth` thick | `width`, `depth`, `wall` | `side[front]`, `top`, `bottom`, `start`, `end` | none |

- **Sizes.** The rules engine draws a plug to the layout. It grows a socket by the fit table's clearance for `fit` on its sides, at its floor and at the ends of its run (AD-04, AD-13), so a part with a socket needs a target. A tab needs one too, since it keeps the clearance from the other piece's wall, and so does a catch's ridge, which stands above the play the clearance leaves. A lug takes no `fit`. The rules are in the architecture, "Rules engine".
- **`wall`** is how far a tab's or a lug's point lies behind the surface of the wall it stands on. The point must lie on the face, so the block grows out of the wall.
- **`tip`** is how thick the blunt tip is. Without it, the tip has the rules engine's own width, two lines of a 0.4 mm nozzle. Both ends of a joint carry the same `tip`.
- **`sloped`** names the end of a tab's or a lug's run at a point that leans at 45 degrees into the wall it stands on, so that it prints without support when that end is the lower one (F-504). The run gets longer there, so the lug keeps the material round its screw and the tab its length. Its face keeps the name `start` or `end`; a tab's is two faces with that name, one at the strip and one at its root. The other shapes have no such end.
- **Names.** `front` is the side `toward` points to. `start` and `end` are the ends of the run: `end` lies on the left hand, looking along `toward` with the face's normal up. A plug that runs through the plate is cut to the outline of its face, so it never stands out of the part's surface, and the faces it is cut to are `outer`. An end that runs out of the part has no `start`, `end` or `floor` there. A cone has no ends and no sides, so its `toward` changes nothing.
- Every point must lie inside the face. A cut through a hollow part leaves several faces under one name; `"expect": "all"` takes them together. The same holds for a face that an earlier feature of the joint has cut in two.
- A joint is no thing of its own in the graph. `add_joint` writes its features on both parts (Appendix A, 2.23), and some joints are built from other types: `alignment_pin`, `dovetail` and `hole`.

**Text** is a label, a number or an arrow on a flat face, cut into it (`engraved`) or standing out of it (`raised`). The graph holds the text as typed; how the letters look comes from the rules engine (architecture, "Rules engine"), so a part rebuilds the same on every system.

- **Where it is.** `at` holds the end of the text that `align` names, and up and down half a capital's height. `angle` turns the text about that point, counter-clockwise as it is read.
- **Which way is up.** On a wall, a text with an `angle` of 0 stands upright: its line runs level, and up is as far up the part as the wall allows. A wall is a face within 45 degrees of the vertical, so a leaning side and a 45 degree chamfer count. On any other face, such as a top that slopes a little, the text runs along the first axis of the face's frame. `at` is in the face's frame on both.
- **All of it lies on the face**, and an engraved text keeps its floor (section 5.4).
- **Copies.** A pattern copies a text. A mirror refuses it, also as part of a pattern, since a mirror image cannot be read. A `mirror_image` of the whole part takes one, since its letters are drawn for that.

**The image of a whole part.** A `mirror_image` turns the part into its mirror image, where `mirror` adds a mirrored copy of some features. It works on every body, so it has no `body`. Each face is as large as before, to the last digit.

- **What is no mirror image.** Letters are drawn so that they read right after it, from the same side as on the original. Standard parts keep their right-handed threads. A component is bought, so it is moved and not mirrored: it stands where its image would, along the mirrored first axis. One whose mounting holes are alike front to back and not side to side is turned half round, so its holes meet the ones in the part. One whose holes meet them neither way misses them, and the tool layer warns of it (Appendix A, 2.50).
- **What comes after it** works on the mirrored part. A sketch or an import from before it lies where the part was, so nothing after it uses one.

**A piece of a part.** A `cut_piece` keeps what of the part lies between its cuts, as the features before it made it. It works on every body, so it has no `body`.

- **It must leave one solid.** Cuts that leave nothing, or bits that hang on nothing, stop the rebuild and name the piece.
- **A face at a cut has one name,** also where the cut runs through two walls of the part. A joint sits on it.
- **A standard part or a component** goes to the piece its middle lies in.
- **What comes after it** works on what is left. As with the image of a whole part, nothing after it uses a sketch or an import from before it.

**Gears.** A `gear` holds the pitch, the teeth and the shaft (F-410). Its outline and its bore come from the rules engine (architecture, "Rules engine").

- **Where it is.** Its first face, `f.start`, lies on the plane, and it stands out along the normal by its `width`, or the other way with `reverse`. Its axis goes through `at`. A `turn` of 0 puts the middle of a tooth on the first axis of the plane's frame.
- **All its teeth share one name.** A gear of 80 teeth has several hundred small faces, and nothing refers to a single one of them.
- **A bought gear** has `bought: true`. It is a reference like a component: it has no `body`, no `operation`, no fit and no correction, and stands beside the part's bodies.
- **No copies.** A pattern or a mirror refuses a gear. Two gears are two features, since each has a place of its own in its pair.

**Fit corrections.** Once a part is printed, the user reports how its holes, seats and joints fit (F-904). A `hole`, or the end of a joint that takes the other in, can then hold a `fit_correction`: a fit value of its own, in place of the fit table's. For example, `"fit_correction": { "printer": "bambu-lab-p1s", "material": "pla", "value": "hole_shrink", "per_side": "0.252 mm", "at_size": "4 mm" }`.

- **`value`** is the one value its fit rests on: `hole_shrink` for a hole that holds a metal part, for a gear's bore and for a plain hole, `loose` for a clearance hole, and the fit class for a joint. A captive nut's fit is its pocket's; its screw hole keeps the table's clearance.
- **`per_side`** is that value for this feature, at its own size. For a plain hole it is how much larger the hole is drawn than its `diameter`, per side, and may be below zero.
- **`printer` and `material`** are the printer's id and the material's fit key of the print. A part made for another pair is sized from that pair's table, and takes the correction again when it is made for this one.
- **`at_size`** is the size the design gave the feature when it was corrected: the `diameter` of a plain hole, of a pin's hole or of an alignment pin's hole; for a hole by kind, the size its fit rests on before any fit value, which is the screw's thread, the hole the heat insert's maker asks for, the tap drill, the nut's width across flats or the bearing's outer diameter (3, 4, 2.5 and 5.5 mm for M3, and 22 mm for a 608 seat); the `diameter` of a gear's bore; a slot's width at the face; and the `width` of a snap fit's catch or of a split joint's socket. It is a size of the design, not the one drawn, so another fit table does not touch it.
- **A correction holds at that size alone**, since the print showed no other. At another size the feature takes the fit table's value, and a plain hole is drawn as designed, so the part has the version it would have without the correction (AD-14). Back at the size, by an edit, a parameter or an undo, the correction holds again. Sizes are compared to the micrometre. The snap catch of a split joint comes in one size and has no `width`, so its correction has no `at_size`.
- **Without `at_size`**, as older files have it, a correction holds at every size. An edit of the feature's `size` or `diameter` then removes it.
- **Only `propose_fit_correction` writes one**, with numbers from the rules engine, so no fit-critical number comes from a model (AD-04). A feature keeps its newest correction, for one size. An edit of its `kind`, `shape`, `end` or `fit` removes it, since that is another fit; an edit of its size, its place or its length keeps it.

Section 8 lists the feature types that are not defined yet.

## 5. Names and references

### 5.1 Naming rules

These rules held in every R0 reference test (ACW-17). They make AD-06 concrete.

1. **Sketch entities keep their ids.** A tool that moves an entity, changes its length or trims it keeps the id. A new entity gets a new id, and so does an entity that is deleted and drawn again. A shape's sides keep their names whatever its sizes, its place and its turn are.
2. **A feature names its faces when it makes them**, from what the operation itself reports. The names are the output names in section 4.3:
   - a side face takes the id of the sketch entity it was swept from, and for a shape the side's name after it;
   - a hole or a standard part takes the id of its point, a component's mounting hole its id in the spec, and a fillet face the id of its edge reference;
   - a pattern copy takes its step along the pattern.

   Neither the order in which the kernel lists faces nor a position in a list ever appears in a name. The faces of an `import` are the one exception. No rebuild makes them: they are read from a file that is named by its bytes, so the third face of the file is always the same one.
3. **Names follow the kernel's history** after every operation. A face the operation changed or split keeps the name on each of its pieces. A face it deleted loses the name, and the core remembers which feature deleted it. A face it left alone keeps its name. This includes the face merge that runs after booleans; a merged face answers to every name of its pieces.
4. **Edges have no names of their own.** An edge reference names the two faces the edge lies between.
5. **Aliases** point at a face name, never at another alias. A reference may use an alias in place of the name.
6. **A geometric signature never resolves a reference.** Surface type, normal and centre may only propose a new face to the user as a fix in guided recovery (F-214).

Grammar of a face name:

```
name     = feature, [ "[", key, "]" ], ( ".", role | "/", name )
role     = "start" | "end" | "side[" identifier, [ ".", identifier ] "]"
         | "face" | "face[" ( identifier | number ) "]"
         | "inner[" name "]" | "wall" | "floor" | "nut" | "seat" | "opening"
         | "roof" | "bridge"
         | "top" | "bottom" | "outer" | "bore" | "flats" | "chamfer"
         | "teeth" | "flat"
         | "head" | "under" | "shank" | "socket"
key      = index | identifier      (an index for a pattern copy, an id for a hole,
                                    a pin, a snap fit, a split joint, a standard
                                    part or a component's mounting hole)
feature  = identifier              index = digit, { digit }
number   = "1" … "9", { digit }    (only for the faces of an import)
```

In `side[plate.south]`, the second identifier is a side of the shape `plate`, or of a circle's roof. In a component's `side[flange.east]` and `side[shaft.flat]`, the first one is the part of the component.

Examples from the sample: `floor.end`, `floor.side[e_nose]`, `servo_inserts[front].wall`, `strap_holes[p_left].wall`, `vents[2]/vent[a].wall`, `axles[1]/axle_boss.side[c]`, `rail_round.face[rail]`.

### 5.2 Reference forms inside a part

| Form | Example | Points at |
| --- | --- | --- |
| Face | `{"face": "floor.end"}` | One face. Add `"expect": "all"` to accept every piece of a split face |
| Edge | `{"edge": ["floor.end", "floor.side[e_nose]"]}` | The edge the two faces share. `expect` as for faces |
| Plane | `{"plane": "XY", "offset": "4 mm"}`, or a face reference to a planar face. Only a sketch's plane takes a `tilt` (section 4.2) | A sketch plane or mirror plane |
| Axis | `{"axis": "Z"}`, an edge reference to a straight edge, or `{"sketch_line": "outline.e_axis"}`: a line of a sketch, or a straight side of a shape as `"outline.plate.south"`. `"reverse": true` turns any of them round | A revolve, pattern or direction axis |

A reference may only name a feature that comes earlier in the list.

A face that its feature makes in several pieces counts as one face: the `.seat` of a bearing whose shoulder is built in steps (section 4.3). `"expect": "all"` is not needed for it, so what stands on the seat stays when the steps are added, and the reference check (section 5.4) reports one face. Once a later feature splits it further, it is several. Its edges are not taken as one. A fillet or a chamfer between the seat and its opening then needs `"expect": "all"`, and one along the seat's wall fails, since the steps cross it. So "Fix…" offers no steps for a seat with a fillet or a chamfer on its edge.

An axis has a sense, so a pattern or a revolve never depends on how the kernel orients an edge:

- `X`, `Y` and `Z` point the positive way;
- a sketch line points from its `from` to its `to`, and a side of a shape counter-clockwise round it;
- an edge points along the first face's outward normal crossed with the second's, taken at the edge's middle.

### 5.3 Cross-part references

A `hole` takes the interface's and both components' forms in `at`, and a `pin`, a `snap_fit`, a `dovetail` and a `split_joint` the interface's. The skeleton's form is reserved: the schema accepts it in a feature, and the core refuses it there with `INVALID_INPUT`.

Where a part stands is not in its file. `skeleton.json` holds the skeleton and `assembly.json` the places of the parts, which use the first form, or `{"interface": "motor_mount"}` for a part on an interface, or `{"mirrored": "pod_left", "across": "XZ", "plane": "XZ"}` for one that stands where another one's mirror image is (architecture, "Skeleton and placed parts", "Mirrored parts"). So a part that only moves keeps its feature graph and its version (AD-14).

| Form | Example | Points at |
| --- | --- | --- |
| Skeleton | `{"skeleton": "deck"}` | A named plane, axis, point or space of the skeleton (F-117) |
| Interface | `{"interface": "motor_mount", "item": "hole_points", "side": "base"}` | The holes of an interface, for this part's side of it (F-118) |
| Component | `{"component": "motor", "item": "mount.holes"}` | The mounting holes, with `"item": "m1"` one of them, with `"item": "shaft"` the shaft, or with `"item": "middle"` the middle, of the `component` feature `motor` of the same part (section 4.3, "Components") |
| Placed component | `{"placed": "motor", "item": "mount.holes"}` | The same of the component that stands in the project by itself at the place `motor` (F-404) |

Rules:

- A part never names another part's faces (F-119).
- The core turns the side into numbers before the worker sees them. The feature's `kind` and `size`, or its `end`, sizes and `fit`, are the ones the interface's joint gives that side: for example, a clearance hole on the `base` side and a heat insert on the `attached` side, or a catch and a hook. Others are `INVALID_INPUT`. Fit clearances come from `targets.lock` (AD-04).
- Where the interface lies in the part follows from where the part stands, so the reference does not say it (architecture, "Interfaces between parts").
- A sketch takes an interface's outline by its entity `outline`, not by this form. An `alignment_pin` takes no interface.
- The interface gives each place of a snap fit, a dovetail and a split joint its direction. A catch there goes `on` the face that meets the other part and not on the wall it is cut into, and a dovetail's run has its place in the middle. A `split_joint` there has the shape `v` or `catch`.
- A component is a feature of the part that holds it, so the form names that feature and not the library's id. Where the component stands is then said once, in the feature.
- A placed component is a part that holds nothing else. Where it lies in this part follows from where both stand, so this part needs exactly one place of its own, and the rebuild fails without one (architecture, "Components to build around").
- Hole points carry ids in the interface. A hole `f[<id>]` on one side meets the hole with the same id on the other.
- Every cross-part reference records what its value is computed from. Before a change is applied, the core lists the parts it rebuilds and the parts it only moves (F-119).

### 5.4 Resolution

A reference resolves to the faces or edges that carry its name at that point in the rebuild.

- **None:** the rebuild stops at the feature with `REF_NOT_FOUND`. The error names the feature that deleted the faces, or says that no feature made them. A reference to a suppressed feature's names is `REF_NOT_FOUND` too.
- **Several, when it expects one:** the rebuild stops with `REF_AMBIGUOUS` and the number of pieces.
- **A position off its face:** every boss centre, hole centre and pattern copy must lie inside the face it is placed on. Where a face has several pieces in one plane, a place on the line between two of them lies inside, and one on their outline does not. A hole, or a copy of one, may also start over a round hole of the face that it covers: centred on its point and no wider than the new hole, as a second bearing seat starts over the first one's opening. Such a copy may cut nothing new. Otherwise the rebuild stops with `INVALID_INPUT` at the feature. A copy is placed on whichever face of the body it lands on: a copied hole must start inside a planar face that faces the copy's way. The right face is not enough: after an upstream edit, a point can fall into a slot or an earlier hole. ACW-17 found this; see rule 7 in `spike/references/README.md`. A copy that adds must join the body rather than stand apart from it, and a copy that cuts must take material away.
- **A text off its face:** every letter must lie on the face as a whole, up to a thousandth of its area, and so must every letter of a copy, on the faces in the text's plane. Otherwise the rebuild stops with `INVALID_INPUT` at the text, or at the pattern that copied it, and the message gives the text's size and its face's, or the letters that reach past the edge or over a hole. An engraved text whose floor would not exist is refused the same way.
- **A blind hole that runs out of the part:** its floor would not exist, and a feature that uses the floor would fail far from the cause. The rebuild stops with `INVALID_INPUT` at the hole, or at the pattern or mirror that copied it. Drill it through, or make it shallower.

Both start guided recovery (F-214). Nothing falls back to the nearest face (F-106).

**The reference check after each rebuild.** A reference can still resolve after an upstream edit and yet mean something else: a face split in two, a flat face become curved, or a face that now points another way. So every rebuild reports, for each reference it resolved, the feature and the name, and what the name resolved to there:

- how many faces;
- their kind: `plane` for every flat face, `cylinder`, `cone`, `sphere`, `torus`, `bspline` and so on, or `mixed`;
- for planar faces that all face one way, that way, as an outward unit normal. Pieces face one way when every two of their outward normals lie within 1e-6 rad of each other. The way reported is the first of their normals in sorted order, so the order of the faces does not decide it.

The core compares the report with the part's last good rebuild. A reference that now resolves to another number of faces, a face of another kind, or a planar face turned by more than 1e-6 rad, is reported with a `REF_MOVED` warning. The warning names the part, the feature and the reference, and says what changed. The change still goes through: only a failed rebuild blocks a commit (AD-17). A face that only moves or grows, as an edit of a dimension makes it, is not reported. A reference that a feature added, removed or rewrote in the same change has nothing to be compared with. A reference that vanished stops the rebuild with `REF_NOT_FOUND`, as above. A report entry that lacks a field says nothing and is not compared. If the part as it was cannot be rebuilt for the comparison, because the worker crashed or ran out of time, the change says so with a `REF_CHECK_SKIPPED` warning.

`golden/references/` rebuilds one plate after six upstream edits, the ACW-17 variants, and checks by hand-worked positions that every hole stays on its face. Its tests also redraw the front edge under a new id (V6), which stops the rebuild with `REF_NOT_FOUND` at the hole on that face, and split the top with a groove (V7), which stops it with `REF_AMBIGUOUS` at the hole on the top. `golden/split/` holds a groove that stops inside the plate and one that runs through and splits the top. The core's comparison runs on the recorded reports of both projects.

## 6. Rules the core checks before a rebuild

The JSON Schema checks the structure. The core then checks:

1. **Unique ids.** Feature ids, body ids and aliases are unique. Ids are also unique within each sketch's entities, each hole's, standard part's, pin's, alignment pin's, snap fit's or split joint's points and each fillet's or chamfer's edge references.
2. **References.** Every reference names a feature that comes earlier, and a name that feature's type makes (section 4.3). A side of a shape is one the shape has. The key in a `side[...]`, `face[...]`, hole, standard part, pin, alignment pin, snap fit or split joint name is an id the feature has. A component's name is one its spec gives it. A number in `face[...]` stands only with an `import`; whether its file has so many faces shows in the rebuild, as `REF_NOT_FOUND`. A pattern copy's index lies below the pattern's count.
3. **Targets.** `profile`, `profiles`, `path`, `features`, `tool`, and the `at.sketch` or `at.hole` of a hole, a standard part, a pin, an alignment pin or a snap fit name earlier sketches, features or bodies of the right kind. A sketch that `at` names has point entities. A hole that it names is not suppressed. The `at.component` of a hole names an earlier `component` feature that is not suppressed; only a hole takes one. No pattern or mirror lists a component, an import or a gear.
4. **Bodies.** `new` makes a body that does not exist yet. Every other feature works on a body that an earlier feature made and no `boolean` has used up. A sketch on a face works on the body that carries the face; on the face of a standard part, a component or an import it names a body itself, as on a base plane. A `boolean` tool is such a body, other than the feature's own, and the `boolean` uses it up. A `standard_part`, a `component` and an `import` work on no body, so they may come before the first one, and no rule counts them as one. An R1 part ends with exactly one body.
5. **Aliases.** Every alias points at a face name that some feature makes.
6. **Intent.** Every `intent` id exists in `intent.jsonl`.
7. **Cross-part references.** A feature with the reserved form is `INVALID_INPUT` (section 5.3). One at an interface makes what the interface's joint gives its side, and the interface lies somewhere in the part.
8. **Standard parts, components, imports and bought gears.** The size of a standard part exists in the tables, in its style and length. The faces of these four may be measured, take an alias, and give the plane of a sketch, a mirror, a standard part, a component or an import, if they are flat. Everything else works on a body: a hole's face, a fillet's or chamfer's edges, a shell's open faces and an axis along an edge refuse them.
9. **Fit corrections.** A `fit_correction` stands on a `hole`, a pin's or an alignment pin's hole, a dovetail's slot, a snap fit's catch or a split joint's socket, never on the end that is built as given. Its `value` is the one the feature's fit rests on, and its `per_side` lies within the fit table's limits: 0 to 1 mm for a clearance, 0 to 0.5 mm for the hole shrink, and up to 0.5 mm either way for a plain hole. Its `at_size` is above zero. A plain hole with one needs a target, as a hole by kind does.
10. **Orientation.** An `orientation` holds a `face` or an `up`, never both, and a `face` is a face name. The face need not exist any more: when an edit takes it away, or lets the part reach past it, the rebuild goes through and says that the part cannot lie that way (AD-17). No other face takes its place (F-106).
11. **Shapes.** A shape's sizes are above zero, and a polygon has 3 to 100 sides and exactly one width. A `corner_radius` is at most half the rectangle's shorter side. A side that the largest radius takes up has no face, so a reference to it is `REF_NOT_FOUND` in the rebuild. A wing's `naca` is a profile of the four-digit series, and its tail is at most half as thick as the profile. A `spline` has enough points, no two neighbours in one place, and does not cross itself.
12. **Accepted warnings.** `accepted` holds at most one entry for each check and target. An entry whose faces are gone covers nothing. One that does not read, such as one without its `found`, is left out. Neither stops the rebuild.
13. **Text.** A `text` holds 1 to 60 characters that the app's lettering has, one of them no space, and its `height` and `depth` are above zero. No mirror copies one.
14. **Holes that print on their side.** A `roof` stands on a circle, or on a hole of the kind `plain`, `clearance` or `captive_nut`. A `bridge` stands on any hole but a `heat_insert` and a `tapped` one, and needs a target.
15. **Components.** `components.lock` holds the spec that a `component` names, and the spec can be read. It has the mounting holes or the shaft that a hole's `at` asks for, and mounting holes of the hole's thread. Holes for a heat insert, a thread or a nut do not go where the component itself is threaded: its screws pass through the part, so those holes are clearance holes.
16. **Names.** No two parts have the same name, whether the file gives it or the id does; capitals do not tell two names apart. Two features may share one. The tools refuse a name that is taken or breaks a rule of section 3. A file edited by hand stops nothing: a name that breaks a rule counts as absent, and two parts with one name show their ids behind it.
17. **Imports.** `references.lock` lists the file that an `import` or the `drawn_over` of a sketch names. For an import it is a STEP, STL, 3MF or OBJ file, and for a sketch also a drawing or an image. A `unit` stands only on an STL or OBJ file. The file itself may be missing, such as after a clone from git: then a part with an `import` of it does not rebuild, and the window asks for the file (F-709). A sketch drawn over it needs only the entry.

18. **Gears.** A `gear` has 8 to 200 teeth, exactly one of `module` and `diametral_pitch`, a module from 0.2 to 10 mm and a pressure angle from 14.5 to 25 degrees. Its bore leaves a ring under the teeth, and `across_flat` is less than the shaft's diameter and more than half of it. A printed gear with a bore needs a target.
19. **Mirror images.** The project has the part that `mirrored` names in `of`, and that part has no `mirrored` itself. A change that gives a part with `mirrored` features, bodies or aliases of its own is refused. A `mirror_image` has no `body`, and no feature after it uses a sketch or an import from before it.
20. **Pieces.** The project has the part that `piece` names in `of`, that part is no piece itself, and its `split` has every cut that `sides` names. The ids of the cuts in a `split` are unique, `within` names earlier cuts, and `between` names two pieces of the part. A `cut_piece` has no `body`, no tool writes one, and no feature after it uses a sketch or an import from before it.
21. **Guides.** Each `line` of a loft is an earlier sketch of the part and none of the loft's profiles. No two guides lie on the same side, a mirrored one counting for both, and a loft with `guides` has no `ruled`.
22. **Tilts.** The `about` of a tilt is one of the two axes that lie in its plane. A sketch with `traced` has no tilt.

A failed check is `INVALID_INPUT` and names the feature and the field.

## 7. Versions and migration

- `schema_version` names this schema's version. A change to a feature type, a name or a reference form is a new schema version.
- A new feature type that is only added, as `standard_part`, `pin`, `alignment_pin`, `dovetail`, `snap_fit`, `split_joint`, `text`, `component`, `import` and `gear` were, changes none of the files written before it. It kept version 1, because no release reads version 1 yet. After the first release, an app that does not know the type could not read the file, so a new type is then a new version too. The same holds for an optional field that is only added, such as `fit_correction`, a `name` or a part's `orientation`, `accepted` and `supports`, and for a new sketch entity such as `rect`, `slot`, `polygon`, `outline`, `spline` and `wing`.
- On open, the core backs the project up and migrates the file through every version in order (NF-22).
- The project's other files, such as `skeleton.json`, `assembly.json` and `interfaces.json`, carry versions of their own (architecture, "Files").
- A feature type's meaning never changes under one schema version. Tools may get new versions (`add_hole@2`) that write the same feature types.

## 8. Open points for the owner

1. **AD-06.** The naming rules in section 5.1 follow the R0 results. Confirming them would move AD-06 from "Confirm in R0" to Accepted. That would include rule 6: the signature only proposes a fix in recovery, and never resolves a reference during a rebuild.
2. **Split entities.** When a sketch entity is split in two, which piece keeps the id? The draft proposes the piece that holds the entity's start point.
3. **Pins, snap fits, dovetails and alignment pins** (F-503) are defined now from published design rules (ACW-56). This was an agent decision, not the owner's: the ACW-15 prints can still change them, and the owner can reverse it. All four are in section 4.3, with their tools in Appendix A.
4. **Script features** (F-116, F-210, R3) get a type `script` with declared output names. They are left out of version 1.
5. **Body patterns.** `pattern` and `mirror` copy features, not whole bodies. Copying a body would need its own form.
6. **When the one-body rule holds.** Section 6, rule 4 says an R1 part ends with exactly one body. Checked before every rebuild, it would refuse a part right after `add_sketch@1` (no body yet) and right after a helper body is made (its `boolean` comes in a later call). The core checks the rest of rule 4 before each rebuild, and leaves this sentence out until it is decided. A part that holds only references, such as a file to design around, ends with no body either, so the rule should allow that. The draft proposes to check it when a turn's transaction commits, as a failed rebuild, so it blocks that commit (AD-17).
