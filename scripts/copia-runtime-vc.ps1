# Copia le 4 DLL del runtime Visual C++ x64 dalla Redist di Visual Studio in
# una cartella di destinazione (default: apps/client/src-tauri/vcrt), da cui
# il bundle Windows le installa accanto all'eseguibile (#767).
#
# Perché: onnxruntime.dll (ricerca semantica) importa MSVCP140, MSVCP140_1,
# VCRUNTIME140 e VCRUNTIME140_1. L'app no (vcruntime statico), quindi gira
# anche dove il runtime Visual C++ manca e solo il modello fallisce con
# "os error 126". La distribuzione app-local di queste DLL è ammessa dalla
# licenza di Visual Studio (file della cartella Redist).
#
# Usato da .github/workflows/release.yml. Richiede Visual Studio con gli
# strumenti C++ (presente sui runner windows-latest e sulle macchine di build).
param(
  [string]$Destinazione = "apps/client/src-tauri/vcrt"
)
$ErrorActionPreference = "Stop"

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products * -property installationPath
if (-not $vs) { throw "Visual Studio non trovato." }

$crt = Get-ChildItem (Join-Path $vs "VC\Redist\MSVC") -Directory `
  | Where-Object { $_.Name -match '^\d+\.\d+\.\d+$' } `
  | Sort-Object { [version]$_.Name } -Descending `
  | ForEach-Object { Get-ChildItem (Join-Path $_.FullName "x64") -Directory -Filter "Microsoft.VC14*.CRT" -ErrorAction SilentlyContinue } `
  | Select-Object -First 1
if (-not $crt) { throw "Cartella Microsoft.VC14x.CRT x64 non trovata in $vs." }
Write-Host "Runtime Visual C++ da: $($crt.FullName)"

New-Item -ItemType Directory -Force -Path $Destinazione | Out-Null
foreach ($dll in @("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll")) {
  $src = Join-Path $crt.FullName $dll
  if (-not (Test-Path $src)) { throw "$dll mancante in $($crt.FullName)" }
  # Solo DLL firmate da Microsoft: finiscono nell'installer firmato.
  $firma = Get-AuthenticodeSignature $src
  if ($firma.Status -ne "Valid" -or $firma.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") {
    throw "$dll senza firma Microsoft valida: $($firma.Status) $($firma.SignerCertificate.Subject)"
  }
  Copy-Item $src -Destination $Destinazione -Force
  Write-Host "$dll $((Get-Item $src).VersionInfo.FileVersion)"
}
