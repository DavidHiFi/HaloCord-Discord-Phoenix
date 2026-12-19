# Only read the branch tree. Never run development code with the publication token.
$ErrorActionPreference = 'Stop'
$branch = 'fix/halo-ports-1219'
$ref = git ls-remote origin "refs/heads/$branch"
if ($LASTEXITCODE) { throw 'Could not check development branch' }
$rows = @()
if ($ref) {
    $sha = ($ref -split '\s+')[0]
    if ($sha -notmatch '^[a-f0-9]{40}$') { throw 'Bad branch revision' }
    git fetch --quiet --depth=1 origin $sha
    if ($LASTEXITCODE) { throw 'Could not read development revision' }
    $names = git ls-tree -d --name-only "$($sha):plugins"
    if ($LASTEXITCODE) { throw 'Could not list development plugins' }
    foreach ($name in $names) {
        if ($name -notmatch '^hc-[a-z0-9-]+$' -or (Test-Path -LiteralPath "plugins/$name")) { continue }
        $label = (Get-Culture).TextInfo.ToTitleCase($name.Substring(3).Replace('-', ' ')).Replace('Tidal ', 'TIDAL ')
        $rows += "- [$label](https://github.com/DavidHiFi/HaloCord-Discord-Phoenix/tree/$branch/plugins/$name)"
    }
}
$start = '<!-- development:start -->'
$end = '<!-- development:end -->'
$text = [IO.File]::ReadAllText((Resolve-Path README.md)).Replace("`r`n","`n")
$a = $text.IndexOf($start)
$b = $text.IndexOf($end)
if ($a -lt 0 -or $b -le $a) { throw 'Missing development markers' }
$block = @($start)
if ($rows.Count) {
    $block += @('', "### In development ($($rows.Count))", '', 'These plugins are being tested separately. They are not in the published catalogue yet.', '')
    $block += $rows
    $block += ''
}
$block += $end
$output = $text.Substring(0,$a) + ($block -join "`n") + $text.Substring($b + $end.Length)
[IO.File]::WriteAllText((Resolve-Path README.md),$output,[Text.UTF8Encoding]::new($false))
