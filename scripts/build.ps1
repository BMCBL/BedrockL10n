[CmdletBinding()]
param([switch]$Offline)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location (Join-Path $PSScriptRoot '..')
$old = $env:BEDROCK_L10N_NATIVE_SHA
$oldOffline = $env:BEDROCK_L10N_OFFLINE
try {
  [string[]]$flags = if ($Offline) { @('--offline') } else { @() }
  $env:BEDROCK_L10N_OFFLINE = if ($Offline) { "1" } else { "0" }
  cargo build --locked --release -p bedrock-l10n-native @flags
  $hash = (Get-FileHash -LiteralPath 'target/release/bedrock_l10n_native.dll' -Algorithm SHA256).Hash.ToLowerInvariant()
  $env:BEDROCK_L10N_NATIVE_SHA = $hash
  cargo build --locked --release --target wasm32-wasip2 -p bedrock-l10n-plugin @flags
  python scripts/package.py $hash
} finally { $env:BEDROCK_L10N_NATIVE_SHA=$old; $env:BEDROCK_L10N_OFFLINE=$oldOffline; Pop-Location }
