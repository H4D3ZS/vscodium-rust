param(
    [string]$SourceDir = "release-bundle",
    [string]$OutputFile = "bundle_components.wxs"
)

$sw = [System.Diagnostics.Stopwatch]::StartNew()
Write-Host "Scanning $SourceDir..."
$baseDir = (Get-Item $SourceDir).FullName

# Collect all directories relative to baseDir
$dirs = Get-ChildItem -Path $baseDir -Recurse -Directory
Write-Host "Found $($dirs.Count) directories in $($sw.ElapsedMilliseconds) ms."

# Collect all files relative to baseDir
$files = Get-ChildItem -Path $baseDir -Recurse -File
Write-Host "Found $($files.Count) files in $($sw.ElapsedMilliseconds) ms."

$md5 = [System.Security.Cryptography.MD5]::Create()
function Get-WixId($prefix, $str) {
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($str.ToLowerInvariant())
    $hash = -join ($md5.ComputeHash($bytes) | ForEach-Object { "{0:x2}" -f $_ })
    return "${prefix}_${hash}"
}

# Map directory path -> WiX directory ID
$dirIdMap = @{}
$dirIdMap[$baseDir] = "INSTALLFOLDER"

# Build children-by-parent map for fast O(1) traversal
$childrenByParent = @{}

foreach ($dir in $dirs) {
    $rel = $dir.FullName.Substring($baseDir.Length).TrimStart('\', '/')
    $dirId = Get-WixId "d" $rel
    $dirIdMap[$dir.FullName] = $dirId

    $parentPath = $dir.Parent.FullName
    if (-not $childrenByParent.ContainsKey($parentPath)) {
        $childrenByParent[$parentPath] = [System.Collections.Generic.List[System.IO.DirectoryInfo]]::new()
    }
    $childrenByParent[$parentPath].Add($dir)
}

$sb = [System.Text.StringBuilder]::new(10000000)
[void]$sb.AppendLine('<?xml version="1.0" encoding="UTF-8"?>')
[void]$sb.AppendLine('<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">')
[void]$sb.AppendLine('  <Fragment>')
[void]$sb.AppendLine('    <DirectoryRef Id="INSTALLFOLDER">')

function Append-DirTree($parentPath, [int]$indent) {
    if (-not $childrenByParent.ContainsKey($parentPath)) {
        return
    }
    $inStr = " " * $indent
    foreach ($sub in $childrenByParent[$parentPath]) {
        $dirId = $dirIdMap[$sub.FullName]
        $name = [System.Security.SecurityElement]::Escape($sub.Name)
        if ($childrenByParent.ContainsKey($sub.FullName)) {
            [void]$sb.AppendLine("$inStr<Directory Id=`"$dirId`" Name=`"$name`">")
            Append-DirTree $sub.FullName ($indent + 2)
            [void]$sb.AppendLine("$inStr</Directory>")
        } else {
            [void]$sb.AppendLine("$inStr<Directory Id=`"$dirId`" Name=`"$name`" />")
        }
    }
}

Append-DirTree $baseDir 6
[void]$sb.AppendLine('    </DirectoryRef>')

[void]$sb.AppendLine('    <ComponentGroup Id="BundleComponents">')

$rootExcludedFiles = @(
    "vscodium-rust.exe",
    "vscodium-ip-panel.exe",
    "browser-agent.exe",
    "rg.exe",
    "frida.exe",
    "ios.exe",
    "mcp_config.json"
)

$compCount = 0
foreach ($file in $files) {
    # If in root and already in installer.wxs MainExe etc., skip
    if ($file.DirectoryName -eq $baseDir -and $rootExcludedFiles -contains $file.Name) {
        continue
    }

    $rel = $file.FullName.Substring($baseDir.Length).TrimStart('\', '/')
    $compId = Get-WixId "c" $rel
    $fileId = Get-WixId "f" $rel
    $parentDirId = $dirIdMap[$file.DirectoryName]
    $sourceEsc = [System.Security.SecurityElement]::Escape($file.FullName)

    [void]$sb.AppendLine("      <Component Id=`"$compId`" Directory=`"$parentDirId`" Guid=`"*`">")
    [void]$sb.AppendLine("        <File Id=`"$fileId`" Source=`"$sourceEsc`" KeyPath=`"yes`" />")
    [void]$sb.AppendLine("      </Component>")
    $compCount++
}

[void]$sb.AppendLine('    </ComponentGroup>')
[void]$sb.AppendLine('  </Fragment>')
[void]$sb.AppendLine('</Wix>')

$outPath = Join-Path (Get-Location) $OutputFile
[System.IO.File]::WriteAllText($outPath, $sb.ToString(), [System.Text.Encoding]::UTF8)
Write-Host "Generated $OutputFile with $compCount components in $($sw.ElapsedMilliseconds) ms."
