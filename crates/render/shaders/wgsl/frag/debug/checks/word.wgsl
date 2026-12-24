// The word-bookkeeping cross-check (render contract Part 6, "Cross-check views"): the word's stored length against the
// symbols its integer holds, and the descriptor's `last_symbol`, which the march writes beside the word, against the
// last symbol decoded from it. Green where they agree, red where they do not, amber for a truncated word, whose
// length and last symbol are no reduced word's.
//
// Appending symbols `d₀, e₁, …` gives `W = (…(d₀·3 + e₁)·3 + …)`, `d₀ < 4` and each `e < 3`, so a word of `L` symbols
// divided by 3 `L − 1` times is its first symbol, below 4, and an empty word is 0. The last symbol's code depends on
// every digit before it, so a length one out disagrees by one or the other for every word but these.
//
// Green does not certify the length: the integer does not hold its own symbol count. `a` is code 0 and the same symbol
// again is digit 0, so `a…` at `L` and `aa…` at `L + 1` are one integer with one last symbol, and an empty word at length
// 1 is `a` where `last_symbol` still reads 0. A length out by leading `a`s, too long or too short, stays green.
// `validation::cross_checks` also holds every word to be empty where the march starts.
// @name word
// @group Debug · checks
// @about Whether the word's length, its symbols and the last symbol agree.
// @maps fgw_reduced_length, last_symbol against the word [flag, truncated]
// @glyph name

// The value the view shows: 1 agrees, 0 disagrees, 2 truncated.
fn view_value(ctx: Ctx) -> f32 {
    let w = ctx.sample.word;
    if (fgw_truncated(w)) {
        return 2.0;
    }
    let length = fgw_reduced_length(w);
    if (length > FGW_CAPACITY) {
        return 0.0;
    }
    var v = fgw_mixed_radix(w);
    for (var i = 1u; i < 76u; i++) {
        if (i < length) {
            v = fgw_div3(v).q;
        }
    }
    let first = (v.y | v.z | v.w) == 0u && v.x < select(4u, 1u, length == 0u);
    let last = length == 0u || fgw_symbol(w, length - 1u) == ctx.sample.last_symbol;
    return select(0.0, 1.0, first && last);
}

fn colour(ctx: Ctx) -> vec3<f32> {
    handles_validity();
    let v = view_value(ctx);
    if (v == 2.0) {
        return dbg_srgb8(vec3<u32>(214u, 158u, 46u));
    }
    return dbg_flag(v == 1.0);
}
