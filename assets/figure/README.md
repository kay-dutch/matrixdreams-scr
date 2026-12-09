# Figure silhouettes

`woman.json` holds the rotoscope-style silhouette frames of the woman who
walks the corridor (see `crates/matrix-dreams-core/src/figure.rs`). Each frame
is a list of closed polygons (lists of `[x, y]` points); polygons overlap
and are meant to be unioned, then filled with rain.

Coordinates are in units of her height: `y = 0` is the soles of her feet on
the ground, `y = 1` the top of her head, y up; `x = 0` is her centre line,
positive x is the viewer's right (her left when she faces the camera).
Every frame is the orthographic view a camera in front of her sees; a foot
on the ground touches `y = 0` exactly. The scale is the same in all frames.

Sets:

- `walk_front` (8): one walk cycle toward the camera, from her right foot's
  contact: contact, down, passing, up, then the same for the left.
- `walk_back` (8): the same cycle seen from behind.
- `turn` (7): standing, turning to her left from facing the camera (0°) to
  facing away (180°), 30° per frame; frame 3 is the profile.
- `hip_in` (4): from relaxed standing to her right hand on her right hip
  (viewer's left), weight on her right leg.
- `idle_hip` (4): breathing and shifting while she waits with the hand on
  her hip; loops (frame 3 leads back to frame 0). Frame 0 is `hip_in`'s
  last frame.

The drawing is an original made for this project from a small procedural
3D body (elliptical cross-sections and sphere-swept limbs, posed and
projected per frame), not traced from any film. MIT, like the rest.

`dress` has, for every frame of every set, her dress: `fill` polygons, less
the `cut` polygons drawn over them (an arm or her hair in front of it). A
fitted, sleeveless halter cocktail dress to the knee, made of red glyphs in
the corridor.

`tools/figure_gen.py` makes `woman.json`; `tools/make_figure_atlas.py`
packs it into `woman_sdf.png` (8 × 4 cells of 96 × 128): the body's signed
distance in red and blue, the dress's in green.
