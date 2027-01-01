# Puts the finished portable version together in ..\release. The "data" folder there (messages, backups) is kept and never packed.
# -Portable <folder> puts it together somewhere else and leaves the copy in ..\release, which may be in use, as it is.
param([string]$Portable)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot; $out = if ($Portable) { $Portable } else { Join-Path $here '..\release\MeshZ-portable' }
New-Item -ItemType Directory -Force "$out\licences" | Out-Null
# A running program can be renamed, not replaced: the person goes on with the old one until they close it.
function Set-Program($to) { Get-ChildItem (Split-Path $to) -Filter 'MeshZ.old-*.exe' -ErrorAction SilentlyContinue | ForEach-Object { try { Remove-Item $_.FullName -Force -ErrorAction Stop } catch {} }; if (Test-Path $to) { try { Copy-Item "$here\target\release\meshz.exe" $to -Force -ErrorAction Stop; return } catch { Rename-Item $to ("MeshZ.old-" + (Get-Date -Format 'yyyyMMddHHmmss') + '.exe') } }; Copy-Item "$here\target\release\meshz.exe" $to -Force }
Set-Program "$out\MeshZ.exe"
# The copy for AI agents: only a messenger, so that the real one can be updated while they run.
New-Item -ItemType Directory -Force "$here\..\release\mcp" | Out-Null
Set-Program "$here\..\release\mcp\MeshZ.exe"
Copy-Item "$here\THIRD-PARTY.txt", "$here\LICENSE" $out -Force
Copy-Item "$here\licences\*" "$out\licences" -Force
if (-not (Test-Path "$out\portable")) { New-Item -ItemType File "$out\portable" | Out-Null }
$v = (Select-String -Path "$here\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$zip = Join-Path $here "..\release\MeshZ-$v-portable.zip"
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("mz" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory "$tmp\MeshZ" | Out-Null
foreach ($f in 'MeshZ.exe', 'portable', 'THIRD-PARTY.txt', 'LICENSE', 'licences') { Copy-Item "$out\$f" "$tmp\MeshZ" -Recurse }
if (Test-Path $zip) { Remove-Item $zip }
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip -C $tmp MeshZ
if ($LASTEXITCODE) { throw 'zip' }
# The installer: the same files without the mark of a portable copy.
Remove-Item "$tmp\MeshZ\portable"
$load = Join-Path $here 'target\payload.zip'; if (Test-Path $load) { Remove-Item $load }
& "$env:SystemRoot\System32\tar.exe" -a -c -f $load -C "$tmp\MeshZ" MeshZ.exe THIRD-PARTY.txt LICENSE licences
if ($LASTEXITCODE) { throw 'payload' }
Remove-Item $tmp -Recurse -Force
$env:MESHZ_PAYLOAD = $load
Push-Location $here; cmd /c "cargo build --release -p meshz-setup 2>&1" | Select-Object -Last 1; $code = $LASTEXITCODE; Pop-Location
if ($code) { throw 'setup' }
$setup = Join-Path $here '..\release\MeshZ-Setup.exe'
Copy-Item "$here\target\release\meshz-setup.exe" $setup -Force
Get-Item $zip, $setup, "$out\MeshZ.exe" | Select-Object Name, Length
