# Principia: Sequence — keyframed view animations in the native GUI

*Adopted by R-576 and R-577 (gap sweep PR 2b, 21 Oct 2026), from the human's design `keyframes_reel.md`
(the gap sweep's keyframes and reel designs (2026)), its "Decided" section his words. The reel half of that
draft, and what a reel click opens, is `principia_spotlight_reel.md` (R-578). The engine side (the spec object,
interpolation, the planner's classes, the blocking export) is `principia_export_animation_contract.md` Parts 2 to 6,
built by TASK-M8-30 and TASK-M8-31; this document is the screen that makes a spec, and what it adds to the export.
Queued from it: RQ-559 (the Sequence's undo) and RQ-560 (a cut offered at a link-parameter change), ruled on 25 Oct
2026: the sequences become shared state under the one history (R-622) and a link-parameter segment offers the choice,
easing by default (R-623).*

## 1. What exists

The export contract defines the three segment kinds and their costs (Part 2), the keyframe spec and its per-field
interpolation (Part 3), link parameters eased in a blocking export only, flagged (R-520, Part 3), the blocking export
job (Part 4), determinism and the round trip (Part 5, R-484), sharing (Part 6) and the reel (Part 7).
REQ-TOOL-074 to REQ-TOOL-076 require them, and TASK-M8-31 builds the engine side. The GUI has only Record a time sweep
(`principia_render_gui_spec.md` §G9), and the open windows (`principia_gui_state_contract.md` §2) have no animation
window.

## 2. The gap

There is no screen to make keyframes, see a timeline, choose interpolation, price or preview a sequence, or export it.
The spec object had one `easing` for the whole animation; the human set easing per segment (R-576).

## 3. The design

### 3.1 The Sequence window

**Sequence** opens from Windows › Sequence… and is docked along the bottom of Explore: below the bottom row (Compass,
Time, Legend) and above the footer, its top edge a splitter (R-462), its height remembered with the layout and reset by
a double-click or View › reset layout. The console, docked over the bottom row (R-463), docks over the Sequence too
when both are open. It has a × to close it. Like every window it is `ViewUI`'s, never read by the engine
(`principia_gui_state_contract.md` §2). **The sequences are shared state under the one history** (R-622, closing
RQ-559, option (ii)): the sequence being edited is contract state, not the GUI's own document, and every edit to it
is a typed `SetField` in the contract's one undo/redo history (R-52), Go to and sequence edits interleaved in it. Its
place in the contract state and its `SetField` paths are a definition, REQ-GUI-399 (R-72), written into
`principia_gui_state_contract.md` §2 by TASK-M8-77. Outside the preview, the `SetField`s the Sequence sends are its
edits, Go to's (§3.2) and, after a reel takeover, the live sequence player's (`principia_spotlight_reel.md` §3.3).
*Was:* "The sequence being edited is the GUI's own document, beside `ViewUI`: the engine reads it only as the spec a
preview, proof or export request carries (applied per R-369; whether its edits enter any history is RQ-559). Outside
the preview, the only `SetField`s the Sequence sends are Go to's (§3.2) and, after a reel takeover, the live sequence
player's (…)." (The engine-reads-it-only-as-a-request's-spec clause went with the GUI's own document: under R-622 the
engine applies the sequence's `SetField`s; code review 5644267473 of PR #293, C3.)

Its keyboard model is §G3's for a window, with three sections in order: the **header bar** (Add keyframe, Play preview,
Proof strip, Export…, Open…, Save…, ×; while a proof strip runs, Proof strip becomes **Cancel** in the same place, with
its progress, read-only, beside it, so the order never changes and the focus stays on it, §3.6; fix round 15 of PR #286, gui review 5634549430, G1), the **timeline** and the **inspector** (the selected keyframe's or segment's
controls). In the timeline, ← and → move between keyframes and the segments between them, in time order, and Enter
selects. Its scope's shortcuts (R-409): **K** adds a keyframe and **Delete** removes the selected one. The Figure's K
stays the lock (§G4, R-556); a scope's letter acts only with the focus in that scope, so the two never meet. Esc from
the window's top level returns the focus to the Figure and leaves the window open.

While a preview plays, Esc in the Sequence stops it and nothing else (§3.6).

**In a result view** (fix round 9 of PR #286, gui review 5631987230, G1; applied per R-369, as `principia_results.md`
§3.4 disables sim-key edits there "with the reason"). While the view source is `Result` (`principia_gui_state_contract.md`
§2), the figure draws a stored payload and not the snapshot's state, so every Sequence control that writes or captures
the sim key is disabled: Go to, Add keyframe, Update and Play preview are disabled, each with the reason "result view — switch to Live" shown
in the Sequence beside it, never over the figure (§G1). The way back is the existing view-source request (*Explore from here*,
or closing the result, which sets `Live`); nothing switches the source implicitly. Opening a result while a preview
plays ends the preview first, as a user edit does. The document edits that send nothing (selecting, dragging in time,
Delete, a segment's easing and transition, Open…, Save…, the Proof strip and Export…, which run through the blocking
exporter from the spec) stay enabled.

**Getting back in by keyboard.** The Sequence is a window, not a big scope: §G3's Tab order of big scopes (1 top bar …
8 footer, R-405) is unchanged. **Windows › Sequence…** on an open Sequence gives it the focus, landing on its header
bar in navigation mode, as opening it does; the top bar's menus are reached by keyboard as big scope 1 (§G3), so the
way back is Tab to the top bar, Enter into Windows, Sequence…. A click anywhere in the Sequence gives it the focus as a
click does (R-456). (Fix round 1 of PR #286, gui review 5631060675, F3; applied per R-369.)

### 3.2 Keyframes

- **Add keyframe** captures the whole `SimConfig` and the whole `RenderState` at the timeline cursor. A keyframe is
  always whole (Part 3: a keyframe's state is its `SimConfig`, links included, R-483 X7). **At an occupied frame**,
  where the cursor's own frame `⌊t_wall · fps + ½⌋` is an existing keyframe's, Add keyframe is refused with the reason
  ("frame n already holds a keyframe"), shown in the Sequence's header bar beside the button, and nothing is added, so
  keyframes' frames stay distinct and the window never builds a spec the exporter refuses (export contract Part 3; fix
  round 9 of PR #286, gui review 5631987230, G2 (a); applied per R-369).
- A selected keyframe shows its values (each field that differs from its neighbours first), and offers:
  - **Go to**: the view takes the keyframe's `SimConfig` and `RenderState`, bitwise, as one undoable history entry
    (as Home is one, R-466);
  - **Update**: the keyframe takes the view's state, whole;
  - **drag in time**, its `t_wall` clamped strictly between its neighbours', so keyframes never reorder, and so that
    its own frame stays strictly between theirs (export contract Part 3's frame grid; fix round 6 of PR #286, physics
    review 5631678451, P1): at the spec's fps a drag stops one frame short of a neighbour's frame;
  - **playhead policy**: **hold**, **advance with wall time** (with its rate, in `t` per wall second, set from the
    Transport's speed when chosen and editable) or **set to a value** (Part 3's "playhead policy"; its semantics are
    export contract Part 3's, fix round 6 of PR #286, P1, the rest REQ-TOOL-197's definition).

### 3.3 The timeline and its lanes

Wall time runs across; keyframes are diamonds on it and the timeline cursor a vertical line. Beneath, read-only
**lanes** light over a segment where a field in that lane differs between the segment's two keyframes, so the user
sees why a segment costs what it does:

| lane | what it holds |
|---|---|
| Navigate | pan and zoom within the plane (they only re-address, R-92): the in-plane part of `z₀`, the in-plane scale of the basis, and the lock |
| Plane | the slice plane, the sim key's navigation part (R-92): `z₀`'s out-of-plane part, span{q₁, q₂} and the in-plane orientation |
| Chart | the chart and its construction |
| Links | the decoder's links and their parameters (R-483) |
| Playhead | the playhead and the keyframe's playhead policy |
| Stain | the stain graph and its uniforms |
| Print | the Print graph (R-485) |
| Lines | the line system (R-476) |
| Run | every other `SimConfig` field: the occupant, the horizon, `E`, the thresholds |

**`z₀`, `q₁` and `q₂` are split as R-92 splits them** (fix round 6 of PR #286, physics review 5631678451, P3; applied
per R-369). A pan and an off-plane move both change `z₀`, and a zoom and a tilt both change `q₁, q₂`, so no lane can
take those fields whole. Between a segment's two keyframes they are decomposed by **the same function that computes the
sim key's slice plane** (R-92), never a second copy: Plane lights where the slice plane differs, and Navigate where the
in-plane part of `z₀`, the in-plane scale or the lock differs. A segment that lights only Navigate therefore never
changes the sim key, and one that changes the slice plane always lights Plane; a tilt may light both. *Was:* "| Navigate
| pan and zoom within the plane (they only re-address, R-92) |" and "| Plane | the slice and the basis: the slice centre
off the plane, the tilt, the slice frame |".

Every other field of `SimConfig` and `RenderState` is in exactly one lane (*was:* "Every field of `SimConfig` and
`RenderState` is in exactly one lane."). The table assigning each field is a definition
(R-72, REQ-GUI-375), written here by the task that builds the lanes and kept exhaustive at compile time, as the tier
table is (R-484). The draft's "Camera" lane is **Navigate** here, since no control is named after a camera
(`principia_render_gui_spec.md` §G1); "Run" is added so that every field has a lane (both applied per R-369).

**Segments are coloured by their class**, (a) time playback, (b) view animation or (c) recolour only, as TASK-M8-31's
planner classifies them (Part 2, REQ-TOOL-074), each labelled with its frame count at the spec's fps. A segment whose
chart or any link id changes shows a **cut mark** at its second keyframe **unless it morphs** (R-850, R-949). **A morph
segment** shows instead a band across the Chart lane, labelled with its path's name (`block line` for the default,
export contract Part 3, "the chart path"); the band lights Chart, the segment is class (b), and its frame count is the
frames it owns, as for any segment (`principia_chart_composition.md` § 17.13). *Was (15 Nov 2026,
TASK-M2-60):* "A segment whose chart or any link id changes shows a **cut mark** at its second keyframe." (replaced by
R-850 and R-949). **The frame count is the frames the segment
owns** under export contract Part 3's frame grid (fix round 19 of PR #286, qa review 5634897299, Q2; applied per
R-369, Part 3's rule that a shared frame belongs to the segment it starts): `f_{k+1} − f_k`, and one more for the last
segment, which owns both its ends; so keyframes at 0, 0.56 s and 1 s at 10 fps (own frames 0, 6 and 10) label their
segments 6 and 5, and the labels sum to the spec's frames from the first keyframe's to the last's.

### 3.4 Segments: easing per segment, and transitions

*7 Nov 2026 (R-850, ruling RQ-721 (a), amended):* a chart-change segment may morph, live and in export, the default
for a new such segment where the ends allow, cut and dissolve still offered and old specs untouched; a changed link id
stays a cut (R-520). TASK-M2-60 carries it into this section and § 3.3.

*15 Nov 2026 (TASK-M2-60):* carried, into § 3.3, this section, § 3.6 and § 3.7, each line it replaces with its *Was*;
the path, the transition and a morph's frame record are export contract Part 3's ("the chart path", "a morph's frames
are recorded").

*11 Nov 2026 (R-949, the owner's answer of 10 Nov 2026: "blend, don't cut"):* a changed link id no longer forces a cut:
a chart change that changes a link id may morph like any chart change, a blend of the two charts' states, with cut and
dissolve still offered. § 3.3's cut mark stays on what is a cut. *Was:* "a changed link id stays a cut (R-520)".

**Easing is set per segment, between keyframes (R-576).** The spec object carries one segment between each pair of
neighbouring keyframes, each with its own easing curve, which gives the segment's progress `s ∈ [0, 1]` at each frame
for every eased field (Part 3), the link parameters of R-520 included. The curves offered and the default are a
definition (R-72, REQ-TOOL-197), written into export contract Part 3 by TASK-M8-31. One `s` per frame, from the
segment-local fraction `u` on the frame grid, drives every interpolated field, the zoom and the basis included; linear
is among the curves; the playhead follows its keyframe's policy (export contract Part 3; fix round 6 of PR #286,
physics review 5631678451, P1; applied per R-369).

A selected segment offers:

- **its easing**, from REQ-TOOL-197's curves;
- **at a chart change, a morph, a cut or a dissolve** (export contract Part 3), a changed link id being a chart change
  (R-949): a morph with its path, `retime` and `align`, the path's name shown (`block line` for the default); a
  dissolve with its length (two renders composited, Part 3). **A new chart-change segment is a morph** on every
  pair of ends (R-850, R-1028), cut and dissolve still offered; a saved spec's segment reopens with the transition it
  was saved with (R-484), so a saved cut stays a cut. *17 Nov 2026 (R-1028, RQ-830 Q1 (a)):* *Was:* "**A new
  chart-change segment is a morph** where the ends allow (R-850; which ends allow is RQ-830)". Live playback, the preview included, morphs a
  morph segment, every frame the blend at its path parameter, and shows a dissolve as a cut at the second keyframe.
  *Was (15 Nov 2026, TASK-M2-60):* "**at a chart change, cut or dissolve**, a dissolve with its length (two renders
  composited, Part 3); live playback shows a dissolve as a cut at the second keyframe, as it shows every chart switch;"
  (replaced by R-850);
- **at a link-parameter change**, R-520 as written: interpolated in a blocking export, every frame a different decoder,
  and a cut in live playback, shown with R-520's words "link parameters interpolated: every frame a different decoder".
  **The segment offers the choice** (R-623, closing RQ-560, option (b), amending R-520): cut or interpolate (export
  only), **interpolate by default**; the spec's segment records the choice, and the planner's flag names only the
  segments that interpolate. A segment set to cut is a cut in the blocking export as in live playback. *Was:* "The
  draft offers the user a choice here, cut or interpolate (export only); a cut in a blocking export is not R-520's, so
  the choice is RQ-560, and meanwhile the segment shows R-520's rule, not a choice";
- **the fixed rules**, shown, not offered: zoom log-lerped, the basis along the Grassmannian geodesic, `z₀` eased
  componentwise (REQ-TOOL-075).

### 3.5 Saving: the `.principia-seq.json` file

**Save…** writes the spec object, its keyframes and segments, fps and duration, in the one canonical serialisation
(R-309), with the build hash, the schema version and each link's registry-entry hash (R-521), to a file named
`<name>.principia-seq.json`. **Open…** reads one back: the identity on every keyframe's `SimConfig` and `RenderState`
and on every segment, bitwise (R-484). A file naming a link the build lacks, or whose entry hash differs, opens as
"state present, cannot recreate", naming the link, and is never recreated under another link (Part 6, R-521).

**Undo.** Every edit to the sequence (add, delete, Update, a drag in time, a playhead policy, a segment's easing,
transition or link choice) is a typed `SetField` in the contract's one history, undoable and redoable there, one
entry per edit and a drag one entry, interleaved with Go to's entries and every other edit (R-622, closing RQ-559,
option (ii); R-52 unchanged, the GUI keeping no history of its own). *Was (fix round 1 of PR #286):* "Whether an edit
to the sequence (…) is undoable, and in which history, is RQ-559: … Go to is the contract's own entry either way."
*Was:* "Every edit to the sequence (add, delete,
Update, a drag in time, a playhead policy, a segment's easing or transition) is undoable and redoable, one entry per
edit, a drag one entry. The draft gives the window its own history; the contract keeps one history and a GUI none of
its own (R-52), so which history is RQ-559." (fix round 1 of PR #286, gui review 5631060675, F5).

### 3.6 Preview and the proof strip

- **Play preview** runs the sequence through the live frame loop from the timeline cursor, with link-parameter changes
  and dissolves shown as cuts (R-520 F3) and a morph segment driven live, every frame the blend at its path parameter
  and never a cut (R-850; *15 Nov 2026, TASK-M2-60*; design § 17.13), under a banner in the Sequence's header bar: "Preview: not converged; cuts
  where the export interpolates". While it plays the timeline cursor follows it. A preview started mid-way through a
  link-parameter ease shows the first keyframe's value up to the second keyframe (say `μ_max` 5 between 5 and 4),
  wherever it starts: it is ordinary live playback (export contract Part 3). A reel takeover at the same frame would
  instead hold the frame's eased value (4.6) (`principia_spotlight_reel.md` §3.3); the two differ, and the difference
  is accepted (R-624, closing RQ-561: its option (a), with the interim rule for a mid-ease takeover; *was:* "RQ-561's
  interim (…); the two differ under RQ-561's interim; whether they differ once it is ruled is RQ-561's second
  question") (fix round 9 of PR #286,
  gui review 5631987230, G3; fix round 11, physics review 5632129472, P7; *was:* "the two differ until RQ-561 is
  ruled").
  - **A transient view, not an edit.** The GUI sends one **preview request** carrying the spec and the cursor's wall
    time; the engine plays the spec from there through its live frame loop and draws the preview's frames in place of
    the view. No `SetField` is sent and the contract's `SimConfig` and `RenderState` are never changed, so nothing
    enters the undo history and R-69 is not engaged; the GUI clock's playhead advance (R-101) is held while it plays,
    the preview owning its playhead by each keyframe's policy. The snapshot carries the preview's state (on or off, its
    wall time), which the banner and the cursor read (`principia_gui_state_contract.md` §2).
  - **When it stops or ends** (Stop, Play preview again, Esc in the Sequence, or the spec's end), the preview goes and
    the view is the user's view from before it, bitwise, since it was never changed. To keep a preview's frame the user
    moves the cursor there and uses a keyframe's Go to, or Update.
  - **The user's cover stays pinned** (fix round 12 of PR #286, perf review 5632950982, P3; applied per R-369). While a
    preview runs, the user's view's baseline cover is held as a **third pinned identity** beside caching Part 5's two
    (current and backdrop), so the preview's identities never evict it. Returning shows that cover at once, never
    blank, and costs no recompute of it; only quads the user's view had not yet completed continue as they would have.
    It costs one more viewport-bounded baseline cover of memory, under the hard cap like the other pins (caching Part 4,
    Part 5 and Part 7), so pinned bytes are at most three baseline covers; when the cap binds the preview's own
    non-pinned work is evicted first, never the user's cover (fix round 13 of PR #286, perf review 5634346116, P3').
  - **Esc in the Sequence while a preview plays** stops the preview and does nothing else: the focus and the keyboard's
    mode stay where they were. The next Esc acts as §G3 has it (§3.1) (fix round 2 of PR #286, gui review 5631227164, G4; applied per R-369).
  - **A user edit while it plays** (a `SetField` that enters the history: a pan, a slider, Home, a stain edit) or an
    undo or redo request first ends the preview, and then applies to the user's view as usual; the preview never
    overwrites it. A no-history `SetField` (the hover's, the clock's advance) does not end it. *Was:* "(any `SetField`
    the GUI would send: a pan, a slider, Home, a stain edit, undo or redo) first stops the preview, and then applies to
    the user's view, an ordinary entry; the preview never overwrites it." (fix round 2 of PR #286, gui review 5631227164, G1; applied per R-369: undo and
    redo are requests, not `SetField`s, and the hover is a no-history `SetField`.)
  - **The rest of Explore while it plays** (fix round 2 of PR #286, gui review 5631227164, G2; applied per R-369). The figure shows the preview's frames, but
    the snapshot's `SimConfig` and `RenderState` are the user's, so nothing that reads them may describe the figure: the
    header strip shows a badge **preview** (R-523) and no decoder badge; the Legend shows no keys, only the line
    "Preview: the legend returns when it stops"; the top bar's status and Time's readout show "—" for `t`; the hover is
    held off (no `Hover` is sent and no hover trace, label or sample is drawn, since its sample would name an IC of the
    user's chart, not the preview's); the Inspector and Trajectory panel show nothing new. The Manifold view, Compass,
    Time and the other controls keep showing the user's view, which is what they edit: touching one is a user edit,
    which ends the preview first.
  - *Was:* "It is playback, and playback never enters undo (R-101): each frame's state is sent with "no history", and
    stopping it leaves the undo depth as it was." (fix round 1 of PR #286, gui review 5631060675, F2; applied per
    R-369: R-101 covers only the clock's playhead, and R-69 makes every `SimConfig` and `RenderState` edit undoable, so
    the preview edits nothing.)
- **Proof strip** renders one small frame per keyframe and one per segment midpoint through the blocking exporter
  (Part 4) at its lowest export quality tier, so the user sees exact frames before paying for all of them. A proof
  frame is an exported frame, not the live loop's (Part 1, R-66): at the same time, size and tier it is the exported
  frame bitwise. It runs as a **lower-priority background job off the GUI thread** (`principia_dd_telemetry_and_tiers.md`
  § "CPU": background work runs at lower priority and yields; caching Part 6), with progress and **Cancel**, live work
  first. **In the window** (fix round 15 of PR #286, gui review 5634549430, G1; applied per R-369): while the strip runs, the Proof strip button becomes
  **Cancel** at the same place in the header bar, so the section order never changes and the focus stays on it, and
  its progress reads "proof 3 / 5" beside it, read-only, reaching "proof 5 / 5" when the strip is done. Cancel keeps
  the frames already finished and leaves the rest as empty slots. The job renders the spec it was started from, as a
  preview request carries its spec; an edit to the sequence while it runs, or after, marks the strip **stale**, shown
  on the strip, until it is run again. The proof frame's size ("small") is a calibration requirement (R-71, REQ-GUI-388), provisional until M8;
  no corpus value gives it (fix round 12 of PR #286, perf review 5632950982, P6; applied per R-369).

### 3.7 The planner and export

**Export…** in the Sequence's header bar opens the **planner** before anything runs. One row per segment: its class,
its frames, its integration cost ((a) one march to the segment's end; (b) `0 → t_frame` per frame; (c) none, Part 2),
its flags (link parameters interpolated, R-520; a dissolve is two renders; a morph, "a morph: every frame a different
decoder", with its path's name, R-850 and export contract Part 3) and its estimated time. A morph segment is class (b),
priced one `0 → t_frame` march per frame. *Was (15 Nov 2026, TASK-M2-60):* "its flags (link parameters interpolated,
R-520; a dissolve is two renders) and its estimated time." (a morph's flag added by R-850).

- **An estimate carries its basis** (fix round 12 of PR #286, perf review 5632950982, P1, P2; applied per R-369). A
  segment's cost is its trajectory-steps, as "The estimate's unit, defined" below gives them (*was:* "A segment's cost
  is the samples it marches (the export's pixels times its copies, `E + 1`) times the steps each is marched (the
  physical time of the march over `dt`)."; fix round 14 of PR #286, perf review 5634410814, P8). The planner prices it with **the one throughput model the app keeps**,
  `principia_quality_device_note.md` § "2. Model-based, not reactive" ("device throughput (cost-per-landing-per-sample)"),
  read under its provenance signature (§ "9. Persist the model, not just the rung"): the estimate prices the cost
  with that scalar, as defined below, one value, shown with its provenance key, since the model gives one value, not a range. No second estimator
  is built from frame records. With no model under a matching provenance it reads "no measurement on this machine
  yet", never a number.
  **The estimate's unit, defined** (fix round 13 of PR #286, perf review 5634346116, P1', P2'; R-72 form; applied per
  R-369). The model's "sample" is one IC sample run at the probe's real trajectory count, `2(E_probe + 1)`
  trajectories, shadows and ensemble
  (`principia_quality_device_note.md`, the device-characterisation section's step 2, "PROBE"; REQ-PERF-051), so:
  - the cost per trajectory-step is `c_traj = c_model / (2(E_probe + 1))`, `c_model` the model's
    cost-per-landing-per-sample and `E_probe` the `E` it was measured at;
  - the export's trajectory-steps are `S_export × 2(E_export + 1) × steps`, where `S_export` is the export tier's
    samples per quad times the quads its refinement puts over the frame (Part 4: the export tier's extra samples per
    quad and depth are "priced into the estimate"), `E_export` the export's full `E` (no motion gating in export,
    scheduler Part 9), and `steps` the march's landings, its physical time over `Δ_sync` (Part 2's class: (a) one march to the
    segment's end, (b) `0 → t_frame` per frame, (c) none);
  - the sustained derating: the estimate divides by the same thermal headroom the solve applies to the probe (step 4,
    "apply thermal headroom ... of raw cold measurement"; its value is REQ-PERF-088's calibration, no new number), since
    a multi-minute export is the sustained load that headroom is for;
  - **estimate = `S_export × 2(E_export + 1) × steps × c_traj / headroom`**, one value, with the model's provenance key.
    *12 Nov 2026 (R-926 item 5; the chart audit's F16):* the one model gains its CPU-evaluation term (the CPU's f64 evaluation of each sample's start, priced by the probe's CPU leg), still one estimator. *Was:* the estimate as written.
  - **The provenance key, as the user reads it** (fix round 15 of PR #286, gui review 5634549430, G3; R-72 form; applied per R-369): shown once, under the
    planner's rows, not on each row, reading "measured on <adapter name> · probe v<version>", the adapter's name and the probe's version taken from
    `principia_quality_device_note.md` §9's provenance signature.
  *Was:* "**An estimate carries its basis.** A segment's cost is the samples it marches times the
  physical time each is marched (the export's pixels times its copies, `E + 1`, times the march's length); the
  throughput is the same quantity per wall second, measured from this machine's frame records
  (`principia_dd_telemetry_and_tiers.md` §5). The estimate is shown as a range, the cost over the fastest and over the
  slowest throughput measured. With no measurement it reads "no measurement on this machine yet", never a number. The
  proof strip's frames are timed and enter the measurement, so they calibrate it."
- Then Part 4's parameters: size, fps, quality tier, format, and Plain or styled (R-489). An fps that would give two
  keyframes one frame (export contract Part 3) is refused inline beside the fps field, naming both keyframes ("at 12
  fps keyframes 2 and 3 share frame 7"), never over the figure (§G1), and the spec keeps its fps (fix round 9 of PR
  #286, gui review 5631987230, G2 (b); applied per R-369). **Start** runs the export as
  Part 4's background job, with progress, ETA, the last frame's thumbnail and Cancel.
- **What travels.** Each PNG frame carries its own record, that frame's `SimConfig` with its link values (R-520 F5),
  and the `.principia-seq.json` (§3.5) is written beside every export, whatever its format. How a GIF, MP4 or WebM
  carries the spec in itself is the video carrier's design (`video_carrier_test.md`, gap sweep PR 2c, ported
  separately); this design adds only the file beside it.

## 4. Fit with rulings

- Implements export contract Parts 2, 3, 4 and 6 and REQ-TOOL-074 to REQ-TOOL-076 as written, with REQ-TOOL-076
  amended by R-576 (easing per segment). R-520 appears as the segment's link rule (§3.4).
- Amends `principia_gui_state_contract.md` §2's window names (adds Sequence) and the GUI spec (§G9a).
- Proof frames are exported frames, not scrub over stored data (Part 1, R-66).
- Undo: R-52 holds the contract's one history, and the sequences are shared state in it (R-622); *was:* "the draft's
  own history for the window is RQ-559".
- R-520 F3 holds: live playback, the preview included, cuts link parameters and dissolves; the export eases them,
  unless a link-parameter segment is set to cut (R-623).
- R-850 (closing RQ-721) and R-949: a chart change, a changed link id included, may morph, live and in export, the
  default for a new chart-change segment on every pair of ends (R-1028), cut and dissolve still offered and old specs
  untouched (§3.3, §3.4, §3.6, §3.7; *15 Nov 2026, TASK-M2-60*). *17 Nov 2026 (R-1028, RQ-830 Q1 (a), Q2 (i)):* every
  pair of ends allows a morph, and Play preview's banner keeps its words (§3.6); *was:* "where the ends allow
  (RQ-830)".
- R-69 and R-101 hold: the preview edits no `SimConfig` or `RenderState` field and sends no `SetField` (§3.6).

## 5. Decided

The human, 21 Oct 2026 (`keyframes_reel.md`, "Decided", verbatim):

> - **Easing is set per segment, between keyframes** ("The easing functions is set between key frames of the
>   animation"). Amends REQ-TOOL-076. Open question 1 is closed.
> - **What clicking a reel clip opens is not decided** ("We need to deisgn"): designed separately, `reel_click.md`.

The draft's open questions 3 (the reel's storage) and 4 (keyframe undo) were not ruled: 3 is decided per R-369 in
`principia_spotlight_reel.md` §3.1, and 4 is RQ-559, ruled (ii) by R-622 (25 Oct 2026).

## 6. Tests

Each with what makes it fail.

- **keyframe_is_whole**: capture, edit every field of `SimConfig` and `RenderState`, Go to: the state equals the
  captured one bitwise, and Go to adds exactly one history entry. *Fails on* any field missed.
- **lanes_light_on_change**: keyframes differing only in a stain uniform light only Stain, and the segment is (c).
  *Fails if* Plane lights. Control: a tilt lights Plane and makes the segment (b); a chart change set to cut shows a cut
  mark, and one set to morph shows the Chart lane's band labelled with its path's name and no cut mark, class (b), its
  frame count that of the same segment set to cut. *Was (15 Nov 2026, TASK-M2-60):* "a chart change shows a cut mark."
  (R-850).
- **lane_table_exhaustive**: every field of `SimConfig` and `RenderState` has exactly one lane, `z₀`, `q₁` and `q₂`
  through R-92's split. *Fails* to compile when a field is added without one.
- **lanes_follow_r92**: a pan-only pair lights Navigate and not Plane, its sim keys equal; an off-plane move and a tilt
  light Plane; across random pairs, a pair lighting only Navigate has equal sim keys. *Fails if* a pan-only pair lights
  Plane, an off-plane move lights only Navigate, or the split is computed apart from the sim key's function (fix round 6
  of PR #286, physics review 5631678451, P3).
- **segment_easing**: two segments with different curves: each segment's frames follow its own curve. *Fails if* one
  curve is applied to both.
- **seq_file_roundtrip**: save then open is the identity, bitwise. Control: a file with one changed link entry hash
  opens as "cannot recreate", naming the link, and a reader that substitutes the build's link fails.
- **preview_cuts_links**: a segment interpolating a link parameter previews as a cut at its second keyframe and is
  flagged in the planner; the preview sends no `SetField`, and when it stops or ends the state is bitwise the state
  before it and the undo depth unchanged; a pan during the preview stops it and pans the user's view; a cursor moved
  over the figure does not stop it; Esc stops it and leaves the focus. *Fails* if a frame is sent as an edit, if the
  view stays at the preview's frame, if the pan lands on the preview's state, or if a hover or an Esc does more.
  *15 Nov 2026 (TASK-M2-60; R-850; REQ-GUI-379's test):* a morph segment previews live as the blend at each frame's
  path parameter, its keyframes' own frames the keyframes' states bitwise, with no cut at its second keyframe. *Fails
  also if* the preview cuts there.
- **preview_holds_explore**: during a preview of another stain and chart, the header strip shows the preview badge, the
  Legend shows no keys, the decoder badge is absent, `t` reads "—", no hover is sent and the Manifold view shows the
  user's values. *Fails if* the preview badge is missing, the Legend or the decoder badge describes the user's view, `t`
  shows a number, a hover is sent or its sample drawn, or the Manifold view shows the preview frame's values.
- **segment_controls**, its transition arm (REQ-GUI-376's test; *15 Nov 2026, TASK-M2-60*; R-850, R-949): a
  chart-change segment, and one whose only change is a link id, each offer morph, cut and dissolve, a new one set to
  morph on every pair of ends (R-1028; *was:* "on a pair of ends that allows it (RQ-830)"); a saved spec's cut reopens as a cut. *Fails if* a new chart-change
  segment starts as a cut, or a saved cut reopens as a morph.
- **proof_equals_export**: a proof frame is bitwise the exported frame at the same time, size and tier. *Fails if* it
  came from the live loop.
- **planner_no_guess** (fix round 18 of PR #286, code review 5634759344, C1; applied per R-369; restated from
  REQ-PERF-110's verify): with no persisted throughput model under the current provenance signature the estimate reads
  "no measurement on this machine yet" and contains no digit; with one it shows one value, the provenance key "measured
  on <adapter name> · probe v<version>" shown once under the planner's rows; a model saved under another provenance
  gives "no measurement on this machine yet"; frame records of any throughput, proof frames included, leave the
  estimate unchanged (§3.7). *Fails if* a number appears with no model, or the estimate comes from frame records, is a
  range, or is shown without its key. *Was:* "**planner_no_guess**: with no frame records the estimate reads "no
  measurement on this machine yet" and shows no number. *Fails if* a number appears. Control: with records, the
  range's ends are the cost over the fastest and the slowest measured throughput."
- **export_writes_seq**: every export, PNG frames and GIF, has its `.principia-seq.json` beside it, equal to the saved
  spec bitwise. *Fails if* one is missing.
