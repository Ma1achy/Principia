# TASK-M8-59 — Listen, 2: the voices, the 39 instruments and makeVoice, strikes on the trajectory's beats, the events and the effects

- **Milestone:** M8
- **Depends on:** TASK-M8-12, TASK-M8-38
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~1,400 lines, the tests included

## Goal
This task builds Listen's one Rust synthesis graph, played natively through `cpal` on its own audio thread and in the browser through TASK-M8-38's shell. Listen's voicing, `principia_listen.md` §5, §8 and §9, transcribed from the demo's code: the whole run's chord as a cross-faded bank and the follow track's 32 persistent voices tracking partials; the 39 recipes of `INSTRUMENTS` and `makeVoice`'s graph, the instrument deciding only the timbre; struck instruments struck once and ringing at their floor, sounding again on the trajectory's beats (`Strikes on`) and on a line's quarter-tone move; the events (close approach, collision by pair, escape and ejection, the syzygy tick) and the four effects (reverb from the spread, Doppler from the expansion rate, bit-crush from the entropy, width from the angular momentum), all scale-free, in §9's chain.

## References
- `docs/design/principia_listen.md` § "5. Voices"
- `docs/design/principia_listen.md` § "8. Instruments"
- `docs/design/principia_listen.md` § "9. Events and effects"
- `docs/design/principia_listen.md` § "13. Tests (each with the arm that fires)"
- `docs/design/principia_listen.md` § "14. What the demo is not"
- `docs/design/principia_scratchpad_pointer_channels.md` § "4. Audio-specific constraints, which are NOT the frame budget"

## Deliverables
- The voices, the instruments and `makeVoice`, the strikes, the events and the effects chain in Listen's audio graph (`crates/gui/src/listen/`), one Rust synthesis graph transcribed node for node from `trace_sound.html`, on TASK-M8-12's audio out natively and in TASK-M8-38's shell in the browser.
- Test `listen_graph`.
- Tests `listen_voices`, `listen_struck_floor`, `listen_strikes_on`, `listen_events` and `listen_effects`.

## Acceptance tests
- cargo test -p gui listen_voices: a line drifting by less than a semitone frame to frame keeps its voice and glides, with no new voice and no gain step; a new line takes a silent voice, its pitch set before it fades in; a chord's bank change across a new hovered run has no gain discontinuity; controls: a drifting line re-attacked, or a bank replaced without its cross-fade, each fail.
- cargo test -p gui listen_struck_floor (Struck floor): a struck voice 10 s after its strike is at sus × level, not 0, and was struck exactly once, with no beat and its line unmoved; the voiced peaks and the display are identical under every instrument; each recipe's fields equal §8's; the default instrument is Sine (pure); controls: a timer re-strike, a decay to zero, a decay at time constant strike, and a Warm sine default, each fail.
- cargo test -p gui listen_strikes_on: in follow mode a struck voice is struck once per syzygy the head passes (the default), once per t_c/2 under ÷ 2, and once on its line moving by more than 1/48 octave in each mode; a retrig voice gets a note event, its gain held; control: a strike on a timer of its own fails.
- cargo test -p gui listen_events: as the head passes, a pair's separation minimum below 0.2 R fires one whoosh at §9's depth, the terminal collision its pair's drum, a triple collision the crash, the escape a falling glide towards the escaping body's side, and a syzygy a tick only when switched on; each switch silences only its own event; nothing fires outside follow mode; controls: an event fired twice, or with its switch off, each fail.
- cargo test -p gui listen_effects: Listen's effects are `principia_listen.md` §9's, each a switch and an amount read at the head (or the run's mean for a chord): reverb from the spread R/R₀, Doppler from Ṙ t_c / R, bit-crush from the entropy H and stereo width from √(L_z²|E|), all scale-free, chained voices and events → bit-crush → width → dry and convolver → compressor → output; the default state (reverb ×1.40, Doppler ×1.50 and width ×1.50 on, bit-crush ×0.60 off) included, with its control that the demo code's defaults (reverb, Doppler and width off) fail it.
- cargo test -p gui listen_graph: the graph rendered offline, with no audio device, gives the same samples as the native output's callback, the `cpal` stream running on a thread of its own, never the frame loop's or the main thread; every node of `trace_sound.html`'s `makeVoice`, `INSTRUMENTS`, the bank and the effects chain has its node in the graph (the test's table, checked against `principia_listen.md` §5, §8 and §9); the browser build's audio path takes its samples from the same graph (one synthesis module, named in the build); controls: a node missing from the graph, the output on the frame loop's thread, and a second synthesis path in the browser build, each fail.

## Notes
- A struck chord on each new hovered run, its strike under the bank's 140 ms cross-fade; the strike's `strike/3`, the attack's `att/3`; the line-change strike in every mode; the close-approach parameters are not calibrated. Sine (pure) and sound off at launch, and reverb, Doppler and width **on** by default at ×1.40, ×1.50 and ×1.50, bit-crush off; the demo's code has those three unchecked and this task overrides it for them only.
- perf reviews the audio graph's cost: it runs off the frame loop, as TASK-M8-12's audio out does.
- Which instrument is in which menu family is TASK-M8-65's.
