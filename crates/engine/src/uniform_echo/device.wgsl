// The march's uniforms as a dispatch reads them: the survey's own two buffers bound as its entries bind them
// (`kernel::stage::survey`), each value read through its member and written to `echo` in `Words`' order
// (`engine::uniform_echo`). Don't loop over the uniform's words instead: a value the host wrote at another offset would
// then be echoed as that offset's word, in step with the host.
struct SurveyUniforms {
    key: vec4<u32>,
    slice: vec4<u32>,
    chunk: vec4<u32>,
    sync: vec4<u32>,
}
struct NsubThresholds { rows: array<vec4<u32>, 64> }
struct Words { march: array<u32, 11>, thresholds: array<u32, 256> }

@group(0) @binding(0) var<uniform> u: SurveyUniforms;
@group(0) @binding(1) var<uniform> table: NsubThresholds;
@group(0) @binding(2) var<storage, read_write> echo: Words;

@compute @workgroup_size(1)
fn uniform_echo() {
    echo.march[0] = u.key.x;
    echo.march[1] = u.key.y;
    echo.march[2] = u.slice.y;
    echo.march[3] = u.sync.x;
    echo.march[4] = u.sync.y;
    echo.march[5] = u.sync.z;
    echo.march[6] = u.sync.w;
    echo.march[7] = u.key.z;
    echo.march[8] = u.slice.w;
    echo.march[9] = u.slice.z;
    echo.march[10] = u.key.w;
    for (var i = 0u; i < 256u; i++) {
        echo.thresholds[i] = table.rows[i / 4u][i % 4u];
    }
}
