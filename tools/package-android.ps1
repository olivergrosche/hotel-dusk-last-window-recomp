# Makes the app for players: target\package\hotel-dusk-last-window-<version>-android-arm64.apk
# Nothing in it comes from the ROM, as in package.ps1. Needs Java, and from the
# Android SDK the NDK, the build tools and the platform.
param(
    [string] $Sdk = $env:ANDROID_HOME,
    [string] $Ndk = $env:ANDROID_NDK_HOME,
    # The key that signs the app; its password is in $env:HD_KEY_PASSWORD. Android
    # only accepts an update with the same key: never lose it, never publish it.
    [string] $Key,
    # x86_64 is for the emulator
    [ValidateSet('aarch64', 'x86_64')] [string] $Processor = 'aarch64'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$app = "$root\crates\hd-android"
$out = "$root\target\package"
$downloads = "$out\downloads"
$work = "$out\android"
$target = "$Processor-linux-android"
# The oldest Android that the app runs on, and the one it was made for
$oldest, $newest = 26, 35
$program = '--manifest-path', "$app\Cargo.toml"
. "$PSScriptRoot\common.ps1"

function Test-Result($what) { if ($LASTEXITCODE) { throw "$what failed" } }

$bin = "$Ndk\toolchains\llvm\prebuilt\windows-x86_64\bin"
$tools = Get-ChildItem "$Sdk\build-tools" -ErrorAction SilentlyContinue | Sort-Object { [version]($_.Name -replace '-.*') } | Select-Object -Last 1
$platform = "$Sdk\platforms\android-$newest\android.jar"
if (-not ((Test-Path "$bin\clang.exe") -and $tools -and (Test-Path $platform))) { throw 'give the folders of the SDK and the NDK with -Sdk and -Ndk' }
$tools = $tools.FullName
$version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+?)"').Groups[1].Value
if (-not [IO.File]::ReadAllText("$app\Cargo.toml").Contains("version = ""$version""")) { throw 'crates\hd-android\Cargo.toml has another version' }
# 0.1.9 is 109: it has to rise with every release
$major, $minor, $patch = $version.Split('.') | ForEach-Object { [int]$_ }
$number = $major * 10000 + $minor * 100 + $patch

if (Test-Path $work) { Remove-Item -Recurse -Force $work }
$libraries = "$work\files\lib\$(if ($Processor -eq 'aarch64') { 'arm64-v8a' } else { $Processor })"
$licences = "$work\files\assets\licenses"
New-Item -ItemType Directory -Force $downloads, $libraries, $licences, "$work\classes", "$work\tcc" | Out-Null

# The program, a library here. Pages can have 16 KB on newer devices
$name = $target.Replace('-', '_')
$flags = "-Clink-arg=--target=$target$oldest", '-Clink-arg=-Wl,-z,max-page-size=16384',
    "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$root=hotel-dusk"
if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$($env:CARGO_HOME.Replace('/', '\'))=cargo", "--remap-path-prefix=$($env:CARGO_HOME.Replace('\', '/'))=cargo" }
$settings = @{
    CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F
    "CARGO_TARGET_$($name.ToUpper())_LINKER" = "$bin\clang.exe"
    "CC_$name" = "$bin\clang.exe"
    "AR_$name" = "$bin\llvm-ar.exe"
    "CFLAGS_$name" = "--target=$target$oldest"
}
$settings.Keys | ForEach-Object { Set-Item "Env:$_" $settings[$_] }
cargo build --release @program --target $target --target-dir "$root\target"
Test-Result 'the program'
$settings.Keys | ForEach-Object { Remove-Item "Env:$_" }
$built = "$root\target\$target\release\libhoteldusk.so"
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($built)).Contains("\$env:USERNAME\")) { throw 'a path of this PC is in the program' }
Copy-Item $built $libraries

# TinyCC translates the game on the device. The last release knows arm64 too
# little, so this is a later state of its source. Android only starts programs
# that are called like a library
$commit = '99bb05f00fa6494edb695c2e4df8140ef85e9c0a'
$source = Get-Known "https://github.com/TinyCC/tinycc/archive/$commit.tar.gz" 'fb9359dfcaaa5f489efd9a68d9a58d427db3491591286affeccda5e4b5d9bd55'
& "$env:SystemRoot\System32\tar.exe" -xf $source -C "$work\tcc" --strip-components 1
Test-Result 'the source of TinyCC'
Copy-Item "$app\tcc\config.h" "$work\tcc"
# Its own definitions become a part of it, with a small program of its source,
# which the TinyCC for Windows compiles
$compiler = Get-Known 'https://download.savannah.gnu.org/releases/tinycc/tcc-0.9.27-win64-bin.zip' '34a721949a2583fdff725312da092fa0f5f1f284b702e6f811c6954714faabb2'
Expand-Archive $compiler "$work\windows"
& "$work\windows\tcc\tcc.exe" -DC2STR "$work\tcc\conftest.c" -o "$work\c2str.exe"
Test-Result 'c2str'
& "$work\c2str.exe" "$work\tcc\include\tccdefs.h" "$work\tcc\tccdefs_.h"
Test-Result 'tccdefs_.h'
& "$bin\clang.exe" "--target=$target$oldest" -O2 -w "-ffile-prefix-map=$work=tinycc" -DONE_SOURCE=1 "$work\tcc\tcc.c" -pie -s -lm -ldl '-Wl,-z,max-page-size=16384' -o "$libraries\libtcc.so"
Test-Result 'TinyCC'

# Its licence wants the source code to come along
Copy-Item $source "$licences\TinyCC $commit.tar.gz"
Copy-Item "$app\tcc\config.h" "$licences\TinyCC config.h"
Copy-Item "$work\tcc\COPYING" "$licences\TinyCC (LGPL 2.1).txt"
Copy-Item "$root\LICENSE" "$licences\Hotel Dusk Recomp (MIT).txt"
Copy-Item "$root\crates\hd-runtime\src\anime4k\LICENSE" "$licences\Anime4K (MIT).txt"
Copy-Item "$root\crates\hd-runtime\src\front\OFL.txt" "$licences\Squada One and Alegreya Sans (OFL).txt"
Write-Licences "$licences\Rust libraries.txt"

# The pages in Java
javac --release 8 -encoding UTF-8 '-Xlint:-options' -cp $platform -d "$work\classes" (Get-ChildItem "$app\java" -Recurse -Filter *.java).FullName
Test-Result 'javac'
java -cp "$tools\lib\d8.jar" com.android.tools.r8.D8 --release --min-api $oldest --lib $platform --output "$work\files" (Get-ChildItem "$work\classes" -Recurse -Filter *.class).FullName
Test-Result 'd8'
& "$tools\aapt2.exe" compile --dir "$app\res" -o "$work\res.zip"
Test-Result 'the resources'
& "$tools\aapt2.exe" link -I $platform --manifest "$app\AndroidManifest.xml" --min-sdk-version $oldest --target-sdk-version $newest `
    --version-code $number --version-name $version -o "$work\base.apk" "$work\res.zip"
Test-Result 'the manifest'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::Open("$work\base.apk", 'Update')
foreach ($file in Get-ChildItem "$work\files" -Recurse -File) {
    $path = $file.FullName.Substring("$work\files\".Length).Replace('\', '/')
    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.FullName, $path, 'Optimal') | Out-Null
}
$zip.Dispose()

$suffix = ''
if (-not $Key) {
    # Good enough for trying the app, but not for a release
    $suffix = '-test'
    $Key = "$out\android-test.jks"
    $env:HD_KEY_PASSWORD = 'android'
    if (-not (Test-Path $Key)) {
        keytool -genkeypair -keystore $Key -storepass:env HD_KEY_PASSWORD -alias test -keyalg RSA -keysize 2048 -validity 10000 -dname CN=Test
        Test-Result 'the key'
    }
}
$apk = "$out\hotel-dusk-last-window-$version-android-$(if ($Processor -eq 'aarch64') { 'arm64' } else { $Processor })$suffix.apk"
& "$tools\zipalign.exe" -f -p 4 "$work\base.apk" "$work\aligned.apk"
Test-Result 'zipalign'
java -jar "$tools\lib\apksigner.jar" sign --ks $Key --ks-pass env:HD_KEY_PASSWORD --out $apk "$work\aligned.apk"
Test-Result 'the signature'
Remove-Item "$apk.idsig" -ErrorAction SilentlyContinue
Get-Item $apk | Select-Object FullName, Length
