[CmdletBinding()] param([string]$BmcblRoot = "$HOME/Desktop/BMCBL")
$ErrorActionPreference='Stop'; $PSNativeCommandUseErrorActionPreference=$true
Push-Location (Join-Path $PSScriptRoot '..')
try {
 $version = python -c "import pathlib,tomllib; print(tomllib.loads(pathlib.Path('plugin/Cargo.toml').read_text())['package']['version'])"
 $env:BMCBL_IMPORT_FIXTURE=(Resolve-Path "dist/bedrock-l10n-$version-windows-x86_64.bmcblx").Path
 $dep=Join-Path $BmcblRoot 'target/debug/deps'
 $runner = Get-ChildItem "$dep/bmcbl-*.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
 if(!$runner){throw 'Build the BMCBL Windows test binary first'}
 & $runner.FullName 'plugins::manifest::tests::external_package_is_installed_without_consuming_source' --ignored --exact --nocapture
 $env:BMCBL_NATIVE_FIXTURE_LIBRARY=(Resolve-Path 'target/release/bedrock_l10n_native.dll').Path
 $env:BMCBL_NATIVE_FIXTURE_COMMAND='{"op":"not-real"}'
 $env:BMCBL_NATIVE_FIXTURE_EVENT='{"error":"未知操作"}'
 & $runner.FullName 'plugins::native::tests::native_library_lifecycle' --ignored --exact --nocapture
 $runtime=(Get-ChildItem "$dep/libbmcbl_plugin_runtime-*.rlib" | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
 $post=(Get-ChildItem "$dep/libpostcard-*.rlib" | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
 $links=@(); Get-ChildItem (Join-Path $BmcblRoot 'target/debug/build') -Directory |%{ $dir=Join-Path $_.FullName 'out';if ((Test-Path $dir) -and (Get-ChildItem -LiteralPath $dir -Filter '*.lib' -File|Select-Object -First 1)){$links+=@('-L',"native=$dir")}}
 Get-ChildItem "$HOME/.cargo/registry/src/*/windows_x86_64_msvc-*/lib" -Directory |%{ $links+=@('-L', "native=$($_.FullName)") }
 $env:CARGO_MANIFEST_DIR=(Resolve-Path .).Path
 rustc --edition=2024 --test tests/host_wasm.rs -C debuginfo=0 -C opt-level=0 -L "dependency=$dep" --extern "bmcbl_plugin_runtime=$runtime" --extern "postcard=$post" @links -o target/test-host-wasm.exe
 $env:BMCBL_TOOL_FIXTURE=(Resolve-Path 'target/wasm32-wasip2/release/bedrock_l10n_plugin.wasm').Path
 ./target/test-host-wasm.exe --nocapture
} finally {Pop-Location}
