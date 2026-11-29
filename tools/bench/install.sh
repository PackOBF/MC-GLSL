#!/usr/bin/env bash
set -euo pipefail

bench_dir=${MCGLSL_BENCH_TOOLS:-/tmp/mcglsl-bench-tools}
mkdir -p "$bench_dir"
bench_dir=$(cd "$bench_dir" && pwd)
shader_minifier_commit=41175b0f5083e4d1ad5a1e7dc5c6093569f054c3
shader_minifier_archive="$bench_dir/shader-minifier.tar.gz"

curl -fsSL https://dot.net/v1/dotnet-install.sh -o "$bench_dir/dotnet-install.sh"
bash "$bench_dir/dotnet-install.sh" --version 8.0.419 --install-dir "$bench_dir/dotnet" --no-path

curl -fsSL "https://codeload.github.com/laurentlb/shader-minifier/tar.gz/$shader_minifier_commit" -o "$shader_minifier_archive"
printf '%s  %s\n' 71d7709d4708cc9e655b60e7bf653a24ba0d3e3b7ef048d0cc0f6993d14b51b5 "$shader_minifier_archive" | sha256sum --check
tar -xzf "$shader_minifier_archive" -C "$bench_dir"

DOTNET_CLI_HOME="$bench_dir" NUGET_PACKAGES="$bench_dir/nuget" DOTNET_CLI_TELEMETRY_OPTOUT=1 \
    "$bench_dir/dotnet/dotnet" build \
    "$bench_dir/shader-minifier-$shader_minifier_commit/ShaderMinifier/ShaderMinifier.fsproj" \
    -c Release -o "$bench_dir/shader-minifier" -p:NuGetAudit=false --ignore-failed-sources

npm install --prefix "$bench_dir/npm" --cache "$bench_dir/npm-cache" \
    --save-exact --ignore-scripts --no-audit --no-fund glslx@0.4.5
node - "$bench_dir/npm/package-lock.json" <<'JS'
const lock = require(process.argv[2]);
const glslx = lock.packages["node_modules/glslx"];
const integrity = "sha512-e1IbLsJZbOb2/4BUytt61/qxcYb5M7Z4Vrw4zz7s4W3iF78wtyQD/m3UYosYjGifEij7gDDPfp+pgZq96Yptdg==";
if (glslx.version !== "0.4.5" || glslx.integrity !== integrity) {
    throw new Error("Unexpected glslx package version or integrity");
}
JS
