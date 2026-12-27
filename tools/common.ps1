# For the scripts that make the packages. They say in $downloads where files
# from the web go, in $program which program it is, in $target for what.
$cache = "$(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" })\registry\src\*"

# A file from the web, only if it is exactly the known one
function Get-Known($url, $sha256) {
    $file = Join-Path $downloads (Split-Path $url -Leaf)
    if (-not (Test-Path $file)) { Invoke-WebRequest $url -OutFile $file -UseBasicParsing }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $sha256) { throw "$file is not the expected file" }
    $file
}

# The licences of all libraries that are inside of the program
function Write-Licences($file) {
    $lines = cargo tree @program -e normal --target $target --prefix none -f '{p}|{l}|{r}'
    if ($LASTEXITCODE) { throw 'cargo does not know the libraries' }
    $text = foreach ($line in $lines | ForEach-Object { $_ -replace ' \(\*\)$' } | Sort-Object -Unique) {
        $package, $licence, $repository = $line.Split('|')
        $name, $version = $package.Split(' ')[0, 1]
        # Our own ones are not in there
        $dir = Get-Item "$cache\$name-$($version.TrimStart('v'))" -ErrorAction SilentlyContinue
        if (-not $dir) { continue }
        '=' * 78; "$name $version  ($licence)  $repository"; ''
        # Fonts have their licences next to them
        Get-ChildItem $dir -Recurse -File | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|OFL|UFL)' } |
            ForEach-Object { "--- $($_.Name)"; [IO.File]::ReadAllText($_.FullName); '' }
    }
    $note = 'Libraries without a text of their own here are used under the Apache License 2.0, whose text is with many others.'
    [IO.File]::WriteAllLines($file, [string[]](@($note, '') + $text))
}
