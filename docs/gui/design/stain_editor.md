# Stain editor: requirements

Two references, read together:

1. **The prototype** (the interactive HTML artifact, "Stain Editor Prototype"). It is the visual and behavioural spec. Build to it: layout, interactions, widget behaviour, menus, keys. Where this file and the prototype disagree, this file wins; where this file is silent, the prototype is the answer.
2. **This file.** It says what the prototype means, what changes in the engine, and what does not carry over from the prototype (its sample field, its maths).

The prototype runs on a synthetic sample field in JavaScript. The app runs on the real field and the real WGSL assembly. Nothing about the prototype's evaluation code is to be ported; its behaviour is.

## How to work on this

- This is UI. Build it to the prototype directly, without re-deriving the design. Get it on screen early, then tighten.
- Physics, numerics and the WGSL assembly stay as careful as ever: a test with a control arm for anything that changes what a pixel means.
- Delete what this replaces. No old editor path kept behind a flag, no conversion for old saved stains beyond what is needed to load the shipped library.

## 1. Look

The app's own look, and nothing else: egui's stock dark theme, Ubuntu Light for text, Ubuntu Mono for numbers, readouts, code and the status line. That is what `crates/gui/src/theme.rs` installs today, and the prototype copies it. Do not add a theme.

Specifics the prototype shows and the app must keep:

- Node: window fill, 1-point grey stroke, 3-point corner radius, title "kind · name" with the kind in weak text and the name in strong text, a rule under the title. Selected node: a 1.5-point outline in the selection stroke colour.
- Wires and ports by type, as `canvas::type_colour` already has: field grey, colour salmon, value cyan. Every field subtype (category, scalar, vector) is a field and is grey.
- The canvas: extreme-background fill, dot grid, the hint strip along its foot with the type key.
- Graph | Pipeline WGSL as a toggle at the canvas's top right. There is no Node WGSL tab (see 6).
- Panel headings at heading size ("Library", "Preview", "Parameters", then the selected node's kind).

## 2. Layout

- **Left:** the library. "Library" heading, filter box with a count, collapsible groups, then "Your stains" with New, Rename, Save at its foot.
- **Next to the canvas:** a vertical tool strip (see 5).
- **Centre:** the graph canvas, or the pipeline WGSL when that toggle is on.
- **Right:** the preview, then Parameters, then the inspector for the selection.
- **Bottom:** the app's one status line and console. No separate code pane and no Problems pane.

## 3. Library

- Each entry shows its colour map, not a picture of the field. The key is a small strip:
  - swatches, for a palette;
  - the gradient, for a ramp;
  - a hue sweep, for a hue wheel;
  - a lightness fade top to bottom, where the stain darkens its colour by a value.
- The current stain's key updates as it is edited.
- Filter searches names.
- "Your stains" are saved stains; New, Rename and Save live under them.

## 4. The graph is general

The current graph has fixed slots: a source, a colour node, a brightness node, a combiner, post nodes, OUT. That shape assumes every stain is colour × brightness. It goes.

The new model is a typed graph:

- Any number of sources.
- Any node may feed any node whose input accepts the type.
- Combiners and maths take any number of inputs.
- The only fixed node is OUT, and there is exactly one.

**Types:** field (category, scalar, vector), colour, value. Ports and wires are typed.

**Implicit conversion:** a value is accepted wherever a colour is, as grey. Nothing else converts implicitly: a category, scalar or vector must go through a map first. Show that as a problem on the node, not a refusal at drop time; the drop-time add menu filters by type instead.

**Node kinds** (the prototype's set):

| kind | inputs → output | modes |
|---|---|---|
| source | none → field | one per field the payload has |
| map | one input → colour or value | palette (category → colour), class as value (category → value), colour ramp (scalar/value → colour), curve (scalar/value → value), bands (scalar/value → value), hue wheel (vector → colour), site blend (vector → colour), channels (vector → colour), angle as value (vector → value), length as value (vector → value), lightness of (colour → value), lightness range (colour → colour) |
| combiner | n colours or values → colour | multiply, Replace-L (the value becomes the colour's OKLab lightness), Modulate-L (the value scales it), colour × lightness (first input colour, the rest darken it), mix (with weight), add, screen, lighten, mask (where, else, mask, threshold), pass-through |
| constant | none → value or colour | number, colour |
| math | values → value | one minus, clamp, remap, power, step, add / multiply / minimum / maximum (n inputs), mix (a, b, t); and compose colour (three values → colour, in OKLCh or RGB) |
| reroute | any → the same | none; a bend point |
| OUT | colour or value | none |

- A map's mode is chosen on the node. It is not a different node per mode.
- The editor a map shows follows the type wired into it, never a toggle, as the current editor's colour node does. Wiring a field whose type the mode does not accept switches to the mode last used for that type (or the first that accepts it), and every mode's settings stay on the node, so wiring back restores them exactly.
- Compose colour is what makes the graph general rather than colour × brightness: any three fields can drive lightness, chroma and hue.

**Engine change.** `engine::contract::stain::graph`'s `NodeKind` (Source, Colour, Brightness, Combiner, Post, Out) and the assembler's matching `Kind` are replaced by the kinds above. Each node's WGSL is still a function and the pipeline still calls them from OUT backwards, as the prototype's Pipeline WGSL view shows. Custom WGSL per node stays (see 6). The shipped library presets are rebuilt in the new model; old saved stains do not need to load.

**Post effects and overlays are not part of the stain.**
- Quad lines, boundaries, contours and pins are overlays. They live with the app's Overlays menu, drawn above the image, never as graph nodes.
- The stain editor has no overlay panel.

## 4a. Everything the current editor has, kept

Nothing the app's stain editor or the dev GUI reference can do is lost. The prototype shows each of these; the app keeps or ports them:

- **Range** on every scalar map (ramp, curve, bands), as the shipped field ramp has it:
  - low end and high end, each "measured" (from the window, 2nd–98th percentile), "value" (typed) or "horizon" (the run's t_max);
  - the range itself as a two-component field (low, high);
  - the curve: lin, log, cyclic, diverging or flag, with its scale (ε, period or x₀);
  - "symmetric about zero";
  - polarity ("low is bright").
- **Invalid pixels.** A non-finite input never lands on the ramp's low end. It draws the invalid colour: `#141418` in a presentation view and the hatch in a debug view, as today, with magenta (the prototype's) as a selectable choice; "override the invalid colour" sets another. The prototype's FTLE has non-finite pixels so this is visible. Which default stays is for the owner (see 4e, the two conflicts).
- **Custom gradient.** "Custom" is a ramp of its own stops, up to 8: drag a stop, click the track to add one, click a stop to recolour it, double-click to remove it.
- **Palettes.** Swatch sets per class (the shipped ones: Chazy's seven, four families, Okabe–Ito, the outcome primaries, OKLab-uniform), every class recolourable, and "classes shown" ticks; a hidden class draws as the background or muted (see 4e).
- **Vector fields.** These are the editors for 2- and 3-component fields:
  - **Site blend.** Colour sites blended by nearness. The kernel is smooth (vMF), top 2, top 3 or nearest, with a sharpness, blended in OKLab or RGB. There are site generators (six around, three, four, ring and centre, twelve). Sites are dragged on the field's own picture, clicked to recolour, double-clicked to remove, and added by clicking. For the shape n̂ that picture is the sphere: sites on S², a sphere you can turn, its flat unwrap beside it, and the dev GUI's generators (axes, corners, icosahedron, Fibonacci N, ring N). For a 2D direction it is the disc the prototype shows.
  - **Channels.** Two components into two colour channels, each stretched over its measured range, the third at 0.16. The addressing convention is UV red and green, top-left red and blue, centre blue and green, so the debug views read apart at a glance.
  - Hue wheel, angle as value, length as value.
- **Lightness range** (L min, L max) as a map; Replace-L also keeps its own L min and L max. The shipped Margin is a different thing: the top-1 minus top-2 margin, built from the subtract maths op and a grey ramp, shipped as a preset.
- **Locked presets.** The debug and addressing presets are locked. The first edit of a locked stain makes an editable copy ("my …") and says so in the console.
- **What a node needs.** The inspector says what a node reads from the run ("reads ctx.ftle") and what the run lacks of it, with what the pixels show instead. A map with a measured end says what range the window wrote.
- **Dimmed controls.** A control that cannot change the picture with the settings as they are is drawn dimmed, with why in words (scale with lin, the range ends while they are measured, sharpness with nearest). It is information, never a lock.
- **Your stains:** New, Rename, Save, Import, Export (`{format, version, name, graph}` as JSON).
- **Your shaders.** A node with its own WGSL can be saved as your shader, and it then appears in the add menu under "Your shaders".
- **The field picker** groups fields as the app does (Fate, Dynamics, Direction, Debug) and shows each field's type and the ctx member it reads.
- **Keyboard.** The inspector's keyboard scopes stay as the app has them: Enter on a control acts or goes into it, arrows step a number, ×10 with Shift and ×0.1 with Alt.

## 4e. Everything else the app has today, kept

Nothing below is in the prototype; each item keeps a home in the new model. "Built-in custom WGSL node" means a node of the new graph whose function is a shipped hand-written WGSL body, with its controls declared by `@control` lines as any node's own WGSL has.

**Maps and combiners.**
- Palette: the Chazy status palette; the generated index palette (the Okabe–Ito cycle, then golden-angle hues past 8 classes), the default for a many-class field; the nine-class outcome set, triple collision and triple ejection included (the prototype shows seven); "mute hidden classes" as an option beside "hidden classes draw as the background".
- Ramps: Plasma, Turbo, Principia and Cubehelix beside the others; a cyclic custom gradient; site colours taken from a ramp; sites placed on a ring of the lookup table.
- Site blend: the kernels top 4 and top 6 beside top 2 and top 3.
- Combiners: Overlay and Chroma × brightness (the dev GUI's) beside the listed ones; Replace-L keeps its L min and L max.
- Maths: subtract (for Margin) and a desaturate-low variant, as a maths op or a Lightness range variant.

**Debug and sphere views, as a locked library.** The 23 hand-written debug views (with their controls: symlog, slot k, live-shape mode, energy and L_z), the 50 generated per-field debug views and the 6 reductions are a locked "Debug" group built from source and map nodes. A view with no node form is a built-in custom WGSL node. The colour explorer's sphere pattern fields (Ylm, Turing, Perlin, n_z, θ, φ, checkers, stripes) are built-in custom WGSL nodes.

**Presets** (locked where they are Rust-built or debug): UV passthrough, UV passthrough delta, Quad index (grey); Outcome × FTLE; Agreement, DECODE, ROUNDTRIP, table route; the site-blend presets (vMF Full, vMF OI, Voronoi 6, Octant, Fibonacci, Soft-Voronoi, Viridis sphere).

**Fields.** All 62 ledger fields, in the nine groups `crates/ledger/src/display/fields.rs` gives them: the field picker takes its groups from the ledger, not from the prototype's fifteen. The point type (the shape n̂) and its Layers editor stay. The quad index and the other quad lanes, and the tile lanes, are source fields. Four fields the prototype shows are **not in the payload**: escaping body, escape direction, an eight-class word and a continuous time to event. They are not faked: they appear in the picker as absent, and the node says what the pixels show instead, until payload work provides them.

**Controls and shaders.** An image picker control; `@control` declarations on a node's own WGSL; Your shaders with Update, Duplicate, Save to your file, import and export, hot reload, and a permission gate for shaders from outside; keyboard navigation across the whole editor.

**Image effects that are not the stain's.**
- Boundary lines (the Overlays menu's tile bounds, with the texel grid, labels, queue ranks, cancelled tiles and cache state) and colour by depth are overlays: the Overlays menu, Debug group, drawn by the overlay pass as lines of the line engine. The stain graph has no boundary-lines node.
- The pending hatch, fallback tint, the "not yet" style, the not-a-system background, the forbidden hatch and the ftle-valid gate are fixed validity passes in the compositor: no node, no overlay.
- The Print graph's styles stay in the Print graph.

**Two conflicts with the prototype, for the owner.** Both choices are kept; the default stays as today until answered. (1) A hidden palette class draws muted today; the prototype draws the background. (2) The invalid colour is `#141418` today (the hatch in a debug view); the prototype's is magenta.

## 4b. Pictograms in every menu and combo box

Every dropdown and the add menu show a picture beside the label and a one-line description:

- **Ramps:** the gradient. **Palettes:** the swatch strip. **Custom:** your own stops.
- **Map modes:** a small pictogram each: swatches, a ramp, a curve, steps, a hue sweep, sites, the channel square, an angle, a length, a lightness disc, a clamp.
- **Curves (lin, log, cyclic, diverging, flag):** the curve plotted.
- **Maths:** the function plotted (one minus, clamp, remap, power, step), or its symbol (+, ×, min, max, lerp, LCh).
- **Combiners:** their symbol (×, L←, L×, c·L, ⇋, +, ⊕, ▲, ◐, →).
- **Fields:** what the field is, drawn, not its type: three bodies with one leaving for the outcome class, one body leaving for the escaper, a stopwatch for time to event, letter tiles for the encounter word, a potential well for energy, an orbit for L_z, diverging trajectories for FTLE, two bodies and a gap for d_min, a triangle for shape, a compass bearing for escape direction, and grids with the anchor marked for the addressing fields (UV gradient, per-quad UV, top-left dots, centre dots, subdivision for quad depth). The type is in the description beside it.
- **Range ends:** measured, typed value, horizon.
- **Kernels:** a soft-to-hard blend between two colours.
- **Channels:** the two-channel square.
- **Constants:** the number, or the colour itself.

The combo box on a node shows the chosen option's picture too.

## 4c. Search

One search behaviour everywhere a list can be typed into: the add menu, every dropdown, the library filter.

- **Results look like the list.** Results keep their icon, label and description, with the group added (for example "Map · a gradient along the value"), and the matched part of the label is underlined.
- **Words, not strings.** Every token must match the item's label, group, description or other names, in any order. Ranking, best first:
  - a label word starting with the token;
  - any word starting with it;
  - a substring;
  - a synonym;
  - the token's letters in order within the label ("ftl" finds FTLE);
  - a typo: one edit for tokens of 4–5 letters, two for longer ones, transpositions included ("grdient", "fltle", "escpe dir").
- **Other names.** Synonyms cover British and American spelling (colour, color; grey, gray) and the words people use for the same thing:
  - gradient, colormap or LUT for a ramp;
  - lyapunov or chaos for FTLE;
  - lerp for mix;
  - knot or elbow for reroute;
  - dmin or pericentre for closest approach;
  - and so on.

  The table lives beside the catalogue and is easy to extend.
- **Did you mean.** When nothing matches, the editor corrects each token to the nearest known word, drops any it cannot place, says "no match for X · did you mean Y?", and lists Y's results.


## 4d. Legend, checks, time, quick fixes and history

**Legend made from the graph.** If the app's planned legend panel exists, it reads the stain; if not, this is it. Under the preview, built by walking back from OUT:
- a palette becomes its class swatches with their labels (hidden classes left out);
- a ramp becomes its gradient with the range ends, in the field's units, and the curve if it isn't lin;
- a value feeding lightness (colour × lightness, Replace-L, Modulate-L) becomes a grey bar labelled "dark ← → light";
- a site blend becomes its disc, channels their square, a hue wheel its sweep;
- compose colour lists which field drives lightness, chroma and hue.

It updates with every edit and goes out with an exported figure.

**Colour checks: an optional tool, off by default.** One tool-strip button with a small menu, so nobody is flooded with warnings they don't care about:
- Colour-blind view of the preview: protanopia, deuteranopia, tritanopia, or greyscale for print. The compositor already has a colour-blindness shader.
- "Lightness order": flags a ramp whose lightness goes up and down, which breaks the reading of order. Cyclic and diverging ramps are exempt.
- "Palette separation": flags the closest pair of shown classes when their OKLab distance is under 10, measured under the colour-blind view if one is on.

Findings appear in a Checks section and as a ◇ on the node. They are notes, never problems. Nothing shows until the tool is on.

**Parameters follow the playhead.** The preview has the app's playhead: a slider and play button from t = 0 to t_max. Any numeric parameter can be set to "follow the playhead": a value at t = 0, a value at t_max, and an easing (linear, ease in, ease out, there and back), all shown as pictograms. The stain then changes as the march plays.

**Quick fixes.** A problem whose fix is obvious carries a one-click button on the node and in the inspector:
- a field wired into OUT or into a combiner: "Fix: insert Palette / Colour ramp / Hue wheel", chosen by the field's type;
- a category, vector or colour into maths: insert Class as value, Length as value or Lightness of;
- a map whose mode doesn't take what is wired in: switch to the mode last used for that type.

The fix is one undo step.

**Start from an intent: "Show A by B".** In the add menu (search "show"): choose the field for colour and, optionally, the field for lightness. The editor builds the graph and tidies it:
- palette, colour ramp or site blend for A, by its type;
- a curve, class number or length for B;
- colour × lightness, then OUT.

**Suggested next nodes.** Dropping a wire on empty canvas puts a "Suggested" group of up to three nodes at the top of the menu, from defaults per type:
- category: Palette;
- scalar: Colour ramp, Curve;
- vector: Site blend, Hue wheel;
- colour: Colour × lightness, OUT.

Then it learns from what this person actually picks, counted per type and kept between sessions. Suggestions hide while searching.

**Shortcuts and a minimap.**
- Ctrl + right-drag across wires cuts them (the knife).
- Alt-drag a node or selection drags a copy.
- Ctrl + Shift + click previews a node.
- F with exactly two nodes selected wires the left one's output into the right one's first input that takes it; otherwise F frames everything.
- A minimap sits in the canvas corner (M, or the tool strip): node rectangles by kind, comments, the visible area. Click or drag it to move the view.

**Parameter sets.** If the planned material-instance feature exists, this is it; if not, build it. The Parameters panel has a "set" dropdown:
- save the current values as a named set;
- switch between sets;
- update a set with the current values;
- delete one.

Typical use: a "presentation" and a "debug" version of one stain. Each switch is one undo step.

**Version history with thumbnails.** A tool-strip button opens a filmstrip along the foot of the canvas. Every edit is a version with a small picture of its result, its description and its time; rapid edits of the same kind (a drag) fold into one. Clicking a version goes back to it as a new step, so nothing is ever lost and undo still works. History covers the session, across stains.

## 5. Editing

**Inline settings.** Each node shows its setting as an editable picture, in the manner of Blender's shader editor and Unreal's material editor. There is no thumbnail of the node's output on the node.
- Palette: a swatch per class; click one to recolour it. A palette picker shows each palette as a strip.
- Ramp: the gradient bar; click it to choose a ramp (the picker shows each gradient). Auto range and invert are checkboxes.
- Curve: an editable monotone cubic curve, drawn over the input's distribution. Click to add a point, drag to move, double-click to remove. The end points move only vertically.
- Bands: a stepped bar and a count.
- Hue wheel: a small wheel with chroma and lightness.
- Numbers: egui drag values. Drag sideways to change, shift for fine steps, click to type.
- The inspector shows the same settings larger, plus:
  - class shares for a palette;
  - the input distribution coloured by the map, for a ramp or bands;
  - curve presets (linear, ease in, ease out, S-curve).
- Node settings and inspector settings are the same controls bound to the same state.

**Searchable everything.**
- Every dropdown is a searchable popup: field, map mode, combiner op, maths op, constant type, compose space, palette, ramp. Typing filters it; arrows and Enter pick; Escape closes.
- The add menu, from right-click on the canvas, A, or the tool strip, is one searchable list. It holds every kind and every mode, constants, maths, reroute, comment, paste and saved groups, grouped when the search is empty.
- Context menus are popups of the same component, without the search box.

**Drag off a pin.**
- Dropping a wire on empty canvas opens the add menu filtered to nodes that accept the wire's type. The chosen node is placed there and wired to its first accepting port.
- Dragging from an unwired input does the reverse: the menu is filtered to nodes whose output that port accepts.
- Dragging from a wired input detaches the wire.

**Selection.**
- Drag on empty canvas to box-select. Shift or Ctrl and click to toggle. Ctrl+A selects everything.
- Moving a selected node moves the whole selection.
- Delete, Ctrl+C, Ctrl+V (at the pointer), Ctrl+D. The clipboard works across stains.

**Pan and zoom.** Space-drag, middle-drag or the pan tool to pan; scroll to zoom about the pointer. These are the app's existing canvas gestures, kept.

**Reroute nodes.** Double-click a wire, or use its context menu, to insert one. Reroutes are dots, draggable, and pass their type through.

**Comments.**
- C, or the tool, wraps the selection in a titled frame, or places an empty one.
- Dragging the title moves everything inside it; the corner resizes it.
- Double-click the title to rename it; its context menu sets the colour.
- Comments are in the saved stain and carry no meaning for the WGSL.

**Collapse.** Each node's title has a toggle. Collapsed, the node shows only its title and its wired pins.

**Groups (sub-graphs).**
- Ctrl+G groups the selection; the OUT node stays outside.
- A closed group is one node. Its pins are its members' inputs and outputs that face outside, plus unwired member inputs; each pin is labelled "member · port".
- Tab, or the group's toggle, opens and closes it. Open, the members are shown in a dashed frame whose title moves them together.
- Ctrl+Shift+G ungroups. "Save to the add menu" stores the group so it can be added to any stain under Saved groups.
- Groups are layout and reuse only. The WGSL is the members' functions, marked with a group comment.

**Parameters.**
- Right-click a slider, curve, ramp, palette or constant colour and choose "Promote to parameter". It gets a name you can rename.
- Parameters are listed in the Parameters panel with the same live controls, and that is what the main app shows for the stain without opening the graph (the material-instance idea).
- A promoted control is marked on the node. Removing a parameter leaves the value where it is.

**Layout and routing.**
- Wires default to circuit style:
  - horizontal out of the port, one vertical trunk per output, horizontal into the port, with small rounded corners;
  - trunks that would overlap are moved to their own lanes;
  - a fan-out from one output gets a junction dot;
  - a wire that must run backwards goes down and around.
- A curved style is the alternative (W, or the tool strip).
- Tidy (L) lays the graph out in columns by depth. It orders and places each column so that wires run straight where the layout allows: a pass forward by inputs, a pass back by outputs, then a pass forward again. Comments refit around what they contained, and closed groups move as one.
- Align left, tops and middles, and distribute horizontally and vertically, for a selection, from its context menu or the inspector.
- Snap to a 12-point grid while dragging. It's a toggle; Alt bypasses it.

**Tool strip:** select, pan, cut wires, add, comment, group, tidy, frame all, wire style, snap, and the console at the foot.

## 6. Code

- Graph | Pipeline WGSL toggles the canvas between the graph and the whole generated shader. The status line carries the shader's line count and the fields it reads.
- Each node's WGSL is opened from that node: its context menu ("Edit WGSL…") or the inspector button. There is no Node WGSL tab and no permanent code pane.
- Editing keeps the function's signature; the body is the user's.
- A node with its own WGSL shows a WGSL mark in its title, and can be reverted to generated.

## 7. Preview

- The right panel shows the stain's result by default.
- Space over a node, the eye on its title, or "Preview this node" shows that node's output instead:
  - categories in the default palette;
  - scalars greyscale over their range;
  - vectors as a hue sweep.
  
  The panel says what it is showing, with "Show result" to go back.
- No per-node previews on the canvas.

## 8. Status line and console

- One line along the bottom:
  - "⚠ problems · × errors · console", which opens the console;
  - the compile state and time;
  - the first problem;
  - the node and line counts and the fields read;
  - auto-recompile (a checkbox) and Recompile.
- This is the app's existing console, shared with the rest of the app.
- A problem appears in red on the node that has it and as a console line. Clicking the line selects that node and centres it, opening its group if needed.
- Console commands as in the prototype: help, nodes, wgsl, problems, params, tidy, frame, clear.

## 9. Keys

| key | does |
|---|---|
| A | add (searchable) |
| right-click | add on canvas; context menu on a node, wire, group or comment |
| Space | tap: preview the node under the pointer or the selection; hold and drag: pan |
| Delete / Backspace | delete the selection |
| Ctrl+C / Ctrl+V / Ctrl+D | copy, paste, duplicate |
| Ctrl+A | select all |
| Ctrl+G / Ctrl+Shift+G | group / ungroup |
| Tab | open or close the selected group |
| C | comment |
| L / F | tidy / frame all |
| W | wire style |
| V / H / X | select / pan / cut tool |
| Ctrl+Z / Ctrl+Shift+Z | undo / redo; every edit is one undo step, a drag included |
| Ctrl + right-drag | knife: cut every wire crossed |
| Alt-drag | drag a copy of the node or selection |
| Ctrl+Shift+click | preview a node |
| F with two nodes selected | wire the left one into the right one |
| M | minimap |
| ` | console |

## 9a. WGSL the prototype only names

The Pipeline WGSL view calls library functions that do not exist yet. Write them once, in `render/shaders/wgsl/lib`, with a CPU twin for tests:
- `compact_lin`, `compact_log`, `compact_cyclic`, `compact_diverging`, `compact_flag` (x, lo, hi, scale);
- `gradient(stops, t)` for a custom ramp of up to 8 stops;
- `monotone_cubic(points, t)` for the curve, the same monotone cubic the prototype uses, so curves never overshoot;
- `site_blend(x, sites, colours, sharpness, kernel, space)` in 2D and on S²;
- `remap_measured` for channels;
- `with_lightness`, `lightness`, `srgb_to_oklab`, `oklab_to_srgb`, `oklch_to_srgb`;
- `INVALID_COLOUR`, with the override.

## 9b. What the prototype does not show

- **Time.** Its sample field is static, so the playhead moves parameters but not the field. In the app both move.
- **The shape n̂.** It is 2D here, so site blend is a disc; the app needs the sphere editor (see 4a).
- **Cost.** It evaluates on the CPU at 240². The app compiles WGSL, so auto-recompile should debounce: a drag edits uniforms only, and a structural edit recompiles once the gesture ends.

## 10. Tests worth having (each with the arm that fails when it is broken)

- **Type filtering:** the add menu opened from a scalar output lists the ramp, curve, bands and maths, and not palette or hue wheel. The control: from a category output, it lists palette and not ramp.
- **Implicit conversion:** a value wired into OUT renders grey. The control: a scalar wired straight into OUT is a problem on OUT, not a picture.
- **Reroute:** inserting one on a wire leaves the generated WGSL identical apart from nothing; the shader text does not change. The control: deleting the reroute without rewiring makes the WGSL change.
- **Groups:**
  - grouping, closing and reopening leaves the WGSL identical, and the closed group's pins are exactly the members' outward-facing ports;
  - the control: a group built around a wire that crosses its edge must expose that port.
- **Parameters:**
  - changing a promoted value from the Parameters panel changes the node's value and the image;
  - the control: removing the parameter leaves the value and the image as they were.
- **Tidy:**
  - after tidy, every wire whose source has one target and no column clash is straight (equal end heights);
  - the control: a layout with two sources feeding one input cannot make both straight, and the test asserts exactly one is.
- **Routing:**
  - no two trunks from different outputs share an x where their heights overlap;
  - the control: two outputs at the same column feeding the same target column must end up in different lanes.
- **Searchable popups:**
  - typing "inf" in the ramp picker leaves Inferno, and Enter picks it;
  - the control: typing a string that matches nothing shows "no match" and Enter does nothing.
- **Quick fixes:**
  - each offered fix clears the problem it was offered for, in one undo step;
  - the control: a problem with no obvious fix (an unwired map) offers no button.
- **Show A by B:** for every pair of field types, the built graph has no problems and its legend names both fields. The control: A of type category gives a palette, never a ramp.
- **Knife:**
  - a cut line crossing two wires removes exactly those two;
  - the control: a line crossing none removes nothing and adds no undo step.
- **Parameter sets:**
  - saving, changing a value and switching back restores the value exactly;
  - the control: a parameter promoted after the set was saved keeps its value when the set is applied.
- **Playhead:**
  - a driven parameter equals its "from" at t = 0 and its "to" at t_max under every easing;
  - the control: an undriven parameter does not move when the playhead does.
- **History:**
  - going back to version k reproduces its graph bitwise and adds one new step;
  - the control: undo after going back returns to the version before it.
- **Checks:**
  - with the tool off, nothing is drawn on any node and no notes appear;
  - the control: the shipped "Outcome primaries" under deuteranopia must flag a pair (it does: collision 0–1 against 0–2).
- **Legend:**
  - every palette class shown in the image appears in the legend, and a hidden class does not;
  - the control: hiding a class removes exactly that entry.
- **Search:**
  - "grdient" finds Colour ramp and "lyapunov" finds FTLE;
  - the control: "zzqx" alone offers no did-you-mean and selects nothing on Enter.

