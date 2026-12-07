# Store package tests (docs/RELEASING.md, "Store package tests") for a release .msix.
#   ./scripts/test-msix.ps1 -Msix NoteChest-2.1.0-x64.msix -Standalone <folder with notechest.exe> -Seed <notechest.db>
# -Seed is an initialized collection, for example from `cargo run -p notechest-db --example seed`.
# Installs the package next to the standalone build of the same release and checks that the
# packaged app keeps NoteChest's data in the real %APPDATA%\FittyAr\NoteChest, that the rest of
# AppData stays virtualized, that the two builds never use the collection at the same time, and
# that uninstalling the package leaves the collection alone.
#
# Meant for a disposable CI machine: it trusts a throwaway signing certificate machine-wide,
# deletes %APPDATA%\FittyAr\NoteChest and kills every notechest.exe. Run it elevated.
param(
  [Parameter(Mandatory)] [string]$Msix,
  [Parameter(Mandatory)] [string]$Standalone,
  [Parameter(Mandatory)] [string]$Seed
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# The package excludes this whole folder from virtualization; the collection is in its `data`.
$appFolder = Join-Path $env:APPDATA 'FittyAr\NoteChest'
$data = Join-Path $appFolder 'data'
$logs = Join-Path $data 'logs'
$db = Join-Path $data 'notechest.db'
$lock = Join-Path $data 'notechest.lock'
$standaloneExe = Join-Path (Resolve-Path $Standalone) 'notechest.exe'
$work = Join-Path ([IO.Path]::GetTempPath()) 'notechest-msix-test'
$failures = [Collections.Generic.List[string]]::new()

function Check([bool]$ok, [string]$what) {
  if ($ok) { Write-Host "PASS  $what" } else { Write-Host "FAIL  $what"; $failures.Add($what) }
}
function Wait-For([scriptblock]$condition, [int]$seconds) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) {
    if (& $condition) { return $true }
    Start-Sleep -Milliseconds 500
  }
  return [bool](& $condition)
}
function Get-NoteChest { Get-Process notechest -ErrorAction SilentlyContinue }
function Test-Packaged($p) { $null -ne $p.Path -and $p.Path -like '*\WindowsApps\*' }
function Get-StoreProcess { Get-NoteChest | Where-Object { Test-Packaged $_ } }
function Get-StandaloneProcess { Get-NoteChest | Where-Object { -not (Test-Packaged $_) } }
function Stop-NoteChest {
  Get-NoteChest | Stop-Process -Force
  [void](Wait-For { @(Get-NoteChest).Count -eq 0 } 15)
}
# Both builds append to the same daily log; open it the way the running app shares it.
function Get-LogText {
  if (-not (Test-Path $logs)) { return '' }
  $text = foreach ($file in Get-ChildItem $logs -Filter *.log) {
    $stream = [IO.File]::Open($file.FullName, 'Open', 'Read', 'ReadWrite, Delete')
    try { [IO.StreamReader]::new($stream).ReadToEnd() } finally { $stream.Dispose() }
  }
  $text -join "`n"
}
# Any failure to open the collection, AlreadyOpen included.
function Get-OpenErrorCount { ([regex]::Matches((Get-LogText), 'cannot open database')).Count }
# DbError::AlreadyOpen, logged by the process that could not get the collection.
function Get-BusyCount { ([regex]::Matches((Get-LogText), 'already open in another NoteChest process')).Count }
function Start-Store { Start-Process "shell:AppsFolder\$pfn!$appId" }
function Start-Standalone { Start-Process $standaloneExe }
function Get-AppDataEntries {
  foreach ($root in @($env:APPDATA, $env:LOCALAPPDATA, (Join-Path $env:APPDATA 'FittyAr'))) {
    if (Test-Path $root) { Get-ChildItem -Force $root | ForEach-Object FullName }
  }
}

# Windows creates the folders a package excludes from virtualization (and their parents
# in LocalCache) when the app first touches them: empty folders are expected.
function Get-FileCount([string]$root) {
  if (-not (Test-Path $root)) { return 0 }
  @(Get-ChildItem -Recurse -Force -File $root).Count
}
function Show-Tree([string]$root) {
  if (-not (Test-Path $root)) { Write-Host "  (missing) $root"; return }
  Get-Item -Force $root | ForEach-Object { Write-Host "  $($_.FullName) [$($_.Attributes)] $($_.CreationTimeUtc.ToString('o'))" }
  Get-ChildItem -Recurse -Force $root | ForEach-Object { Write-Host "  $($_.FullName) [$($_.Attributes)] $(if (-not $_.PSIsContainer) { $_.Length })" }
}

# --- Sign the package with a throwaway certificate named after its publisher.
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force $work | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $Msix))
try {
  $reader = [IO.StreamReader]::new($zip.GetEntry('AppxManifest.xml').Open())
  [xml]$manifest = $reader.ReadToEnd()
  $reader.Dispose()
} finally { $zip.Dispose() }
$identity = $manifest.Package.Identity
$appId = $manifest.Package.Applications.Application.Id
Write-Host "Package $($identity.Name) $($identity.Version) $($identity.ProcessorArchitecture), publisher $($identity.Publisher)"

$cert = New-SelfSignedCertificate -Type Custom -Subject $identity.Publisher -KeyUsage DigitalSignature `
  -FriendlyName 'NoteChest MSIX test' -CertStoreLocation Cert:\CurrentUser\My `
  -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
$cer = Join-Path $work 'test.cer'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$signed = Join-Path $work 'NoteChest-test.msix'
Copy-Item $Msix $signed
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) { throw 'signtool.exe not found (install the Windows SDK)' }
& $signtool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint /s My $signed
if ($LASTEXITCODE -ne 0) { throw 'signtool failed' }

Stop-NoteChest
if (Test-Path $appFolder) { Remove-Item -Recurse -Force $appFolder }
Add-AppxPackage -Path $signed
$package = Get-AppxPackage -Name $identity.Name
$pfn = $package.PackageFamilyName
$localCache = Join-Path $env:LOCALAPPDATA "Packages\$pfn\LocalCache"
Write-Host "Installed $($package.PackageFullName)"
$legacy = Join-Path $env:APPDATA 'FittyAr\Cardfile'
Write-Host "After install: $legacy exists: $(Test-Path $legacy); LocalCache\Roaming\FittyAr exists: $(Test-Path (Join-Path $localCache 'Roaming\FittyAr'))"

# --- Setup: a collection made by the standalone build, as on a machine that used the installer.
New-Item -ItemType Directory -Force $data | Out-Null
Copy-Item $Seed $db
$errors = Get-OpenErrorCount
Start-Standalone
Check (Wait-For { Test-Path $lock } 30) 'standalone build takes the collection lock'
Start-Sleep -Seconds 3
Check (@(Get-StandaloneProcess).Count -eq 1 -and (Get-OpenErrorCount) -eq $errors) 'standalone build opens the seeded collection without errors'
Stop-NoteChest
Remove-Item $lock -ErrorAction SilentlyContinue

# --- Checklist 1, migration: the Store version opens the same collection in the real folder.
$before = @(Get-AppDataEntries)
$errors = Get-OpenErrorCount
$logLength = (Get-LogText).Length
Start-Store
Check (Wait-For { Test-Path $lock } 30) 'Store version creates notechest.lock in the real data folder'
Check (Wait-For { (Get-LogText).Length -gt $logLength } 15) 'Store version writes its log in the real data folder'
Start-Sleep -Seconds 3
Check (@(Get-StoreProcess).Count -eq 1) 'Store version keeps running with the existing collection'
Check ((Get-OpenErrorCount) -eq $errors) 'Store version opens the collection without errors'
Check (Test-Path "$db-wal") 'the WAL is in the real data folder'
Check ((Get-FileCount (Join-Path $localCache 'Roaming\FittyAr')) -eq 0) 'no file under LocalCache\Roaming\FittyAr'

# --- Checklist 4: the Store version writes nowhere else in the real AppData.
$new = @(Get-AppDataEntries | Where-Object {
    $_ -notin $before -and -not $_.StartsWith($appFolder) -and -not ($_ -eq $legacy -and (Get-FileCount $legacy) -eq 0)
  })
$new | ForEach-Object { Write-Host "  new in AppData: $_" }
Check ($new.Count -eq 0) 'Store version creates nothing in the real AppData outside its excluded folders'
Check ((Get-FileCount $legacy) -eq 0) 'Store version writes no file in the pre-rename FittyAr\Cardfile'
Write-Host "--- package LocalCache while the Store version runs"
Show-Tree $localCache
Write-Host "--- real FittyAr folder, outside NoteChest"
Get-ChildItem -Force (Join-Path $env:APPDATA 'FittyAr') | Where-Object FullName -ne $appFolder | ForEach-Object { Show-Tree $_.FullName }

# --- Checklist 2, simultaneous access, both orders.
$busy = Get-BusyCount
Start-Standalone
Check (Wait-For { (Get-BusyCount) -gt $busy } 30) 'standalone build refuses the collection while the Store version has it'
Stop-NoteChest

Start-Standalone
[void](Wait-For { @(Get-StandaloneProcess).Count -eq 1 } 15)
Start-Sleep -Seconds 5
$busy = Get-BusyCount
Start-Store
Check (Wait-For { (Get-BusyCount) -gt $busy } 30) 'Store version refuses the collection while the standalone build has it'
Stop-NoteChest

# --- Checklist 4: the rest of AppData stays virtualized; the excluded folder does not.
$probe = 'NoteChestVirtualizationProbe'
$probeArgs = "/c mkdir ""%APPDATA%\$probe"" & echo x> ""%APPDATA%\$probe\probe.txt"" & echo x> ""%APPDATA%\FittyAr\NoteChest\data\$probe.txt"""
Invoke-CommandInDesktopPackage -PackageFamilyName $pfn -AppId $appId -Command cmd.exe -Args $probeArgs
$virtualized = Join-Path $localCache "Roaming\$probe\probe.txt"
Check (Wait-For { Test-Path (Join-Path $data "$probe.txt") } 15) 'a file written in FittyAr\NoteChest from the package lands in the real folder'
Check (Wait-For { Test-Path $virtualized } 15) 'a folder written elsewhere in AppData from the package lands in LocalCache\Roaming'
Check (-not (Test-Path (Join-Path $env:APPDATA $probe))) 'that folder does not appear in the real AppData'
Remove-Item -Force (Join-Path $data "$probe.txt") -ErrorAction SilentlyContinue

# --- Checklist 3: uninstall and reinstall.
$hash = (Get-FileHash $db).Hash
Remove-AppxPackage -Package $package.PackageFullName
Check ((Test-Path $db) -and (Get-FileHash $db).Hash -eq $hash) 'uninstalling leaves notechest.db untouched'
Check ((Test-Path "$db-wal") -and (Test-Path $logs)) 'uninstalling leaves the WAL and the logs'
Add-AppxPackage -Path $signed
$errors = Get-OpenErrorCount
$logLength = (Get-LogText).Length
Start-Store
Check (Wait-For { (Get-LogText).Length -gt $logLength } 30) 'reinstalled Store version starts on the same folder'
Start-Sleep -Seconds 5
Check (@(Get-StoreProcess).Count -eq 1 -and (Get-OpenErrorCount) -eq $errors) 'reinstalled Store version opens the collection'
Stop-NoteChest

# --- A new Store user: no FittyAr folder at all. The data goes to FittyAr\NoteChest\data,
# never to the empty FittyAr\Cardfile that Windows creates for the exclusion.
Remove-Item -Recurse -Force (Join-Path $env:APPDATA 'FittyAr')
Start-Store
Check (Wait-For { (Get-LogText) -match 'starting NoteChest' } 30) 'on a new machine the Store version logs to FittyAr\NoteChest\data'
Start-Sleep -Seconds 3
Check ((Get-LogText) -match [regex]::Escape("data=$data ")) 'on a new machine the Store version uses FittyAr\NoteChest\data'
Check ((Get-FileCount $legacy) -eq 0) 'on a new machine nothing is written in FittyAr\Cardfile'
Check ((Get-FileCount (Join-Path $localCache 'Roaming\FittyAr')) -eq 0) 'on a new machine no file goes to LocalCache\Roaming\FittyAr'
Show-Tree (Join-Path $env:APPDATA 'FittyAr')
Stop-NoteChest
Remove-AppxPackage -Package (Get-AppxPackage -Name $identity.Name).PackageFullName

Write-Host "`n--- data folder"
Get-ChildItem -Recurse -Force $appFolder | ForEach-Object { Write-Host "  $($_.FullName)" }
Write-Host "`n--- log"
Write-Host (Get-LogText)
if ($failures.Count -gt 0) {
  throw "$($failures.Count) Store package test(s) failed:`n  $($failures -join "`n  ")"
}
Write-Host 'All Store package tests passed.'
