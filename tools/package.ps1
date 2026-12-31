# Makes the zip for players: target\package\hotel-dusk-last-window-<version>-windows-x64.zip
# Nothing in it comes from the ROM. The program is built without the folder
# generated\, and every player translates the game on their own PC.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = "$root\target\package"
$downloads = "$out\downloads"
$target = 'x86_64-pc-windows-msvc'
$program = '--manifest-path', "$root\Cargo.toml", '-p', 'hd-runtime', '--features', 'package'
. "$PSScriptRoot\common.ps1"

# With the C runtime inside, which not every PC has. The paths of this PC, which
# are in the messages of panics, are nobody's business
# (the last rule that fits a path counts)
$flags = '-Ctarget-feature=+crt-static', '-Clink-arg=/PDBALTPATH:%_PDB%',
    "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=hotel-dusk"
if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$($env:CARGO_HOME.Replace('/', '\'))=cargo", "--remap-path-prefix=$($env:CARGO_HOME.Replace('\', '/'))=cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F
cargo build --release @program --target $target
if ($LASTEXITCODE) { throw 'the program could not be built' }
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
$built = "$root\target\$target\release\hd-runtime.exe"
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($built)).Contains("\$env:USERNAME\")) { throw 'a path of this PC is in the program' }
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
$name = "hotel-dusk-last-window-$version-windows-x64"
$dir = "$out\$name"

New-Item -ItemType Directory -Force $downloads | Out-Null
$tinycc = 'https://download.savannah.gnu.org/releases/tinycc'
$compiler = Get-Known "$tinycc/tcc-0.9.27-win64-bin.zip" '34a721949a2583fdff725312da092fa0f5f1f284b702e6f811c6954714faabb2'
$source = Get-Known "$tinycc/tcc-0.9.27.tar.bz2" 'de23af78fca90ce32dff2dd45b3432b2334740bb9bb7b05bf60fdbfc396ceb9c'

if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
New-Item -ItemType Directory "$dir\licenses" | Out-Null
Copy-Item $built "$dir\HotelDuskLastWindow.exe"
Copy-Item "$PSScriptRoot\package\*" $dir

# The zip has everything in a folder tcc
Expand-Archive $compiler $dir
'doc', 'examples', 'libtcc', 'i386-win32-tcc.exe' | ForEach-Object { Remove-Item -Recurse -Force "$dir\tcc\$_" }
# Its licence wants the source code to come along
Copy-Item $source "$dir\licenses"
& "$env:SystemRoot\System32\tar.exe" -xf $source -C "$dir\licenses" --strip-components 1 tcc-0.9.27/COPYING
if ($LASTEXITCODE) { throw 'the licence of TinyCC could not be unpacked' }
Rename-Item "$dir\licenses\COPYING" 'TinyCC (LGPL 2.1).txt'
Copy-Item "$root\LICENSE" "$dir\licenses\Hotel Dusk Recomp (MIT).txt"
Copy-Item "$root\crates\hd-runtime\src\anime4k\LICENSE" "$dir\licenses\Anime4K (MIT).txt"
Copy-Item "$root\crates\hd-runtime\src\front\OFL.txt" "$dir\licenses\Squada One and Alegreya Sans (OFL).txt"
Write-Licences "$dir\licenses\Rust libraries.txt"

# Not Compress-Archive, which writes paths that only Windows understands
if (Test-Path "$dir.zip") { Remove-Item "$dir.zip" }
Push-Location $dir
& "$env:SystemRoot\System32\tar.exe" -a -cf "$dir.zip" *
Pop-Location
if ($LASTEXITCODE) { throw 'the zip could not be written' }
Get-Item "$dir.zip" | Select-Object FullName, Length
