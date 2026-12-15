#!/usr/bin/env bash
# Installs DXC for Linux into $1 and prints `PRIN_DXC=<its dxc>` for $GITHUB_ENV: engine's kernel HLSL test
# (`continuing_pins::dxc`) compiles the DX12 path's HLSL with it. conda-forge's build of Microsoft's DirectXShaderCompiler,
# with the SPIRV-Tools library it links, each pinned by sha256: a package whose hash differs is refused before it is
# unpacked. 1.9, not 1.10: before 1.10 DXC makes a dense switch of constant bools a bitmap its own validator refuses,
# as the DX12 runner's DXC does, so the check sees what that runner sees.
set -euo pipefail

dir=$1
mkdir -p "$dir/pkg"
fetch() {
  local name=$1 sha=$2
  curl -fsSL --retry 4 -o "$dir/$name" "https://conda.anaconda.org/conda-forge/linux-64/$name"
  echo "$sha  $dir/$name" | sha256sum -c - >&2
  # A .conda is a zip holding the package's files as a zstd tarball.
  unzip -p "$dir/$name" 'pkg-*.tar.zst' | zstd -dc | tar -x -C "$dir/pkg"
}
fetch directx-shader-compiler-1.9.2602.24-hf2136f4_0.conda 6dec45ac2bfa8566b642945e7c73296822ef85122672299770d1dfc928bcbf3b
fetch spirv-tools-2026.4-h7148c6a_2.conda e8791349946b2c98ffa5cc67cf1525931e066aef8a01800d6f7c151444a3f052
# The binaries find their libraries through this wrapper, not the environment, so a test's child process needs no setup.
cat > "$dir/dxc" <<EOF
#!/usr/bin/env bash
LD_LIBRARY_PATH="$dir/pkg/lib" exec "$dir/pkg/bin/dxc" "\$@"
EOF
chmod +x "$dir/dxc"
"$dir/dxc" --version >&2
echo "PRIN_DXC=$dir/dxc"
