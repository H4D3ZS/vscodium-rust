$msiPath = (Get-Item "vscodium-rust-setup.msi").FullName
Write-Host "MSI Path: $msiPath"
Write-Host "MSI Size: $([math]::Round((Get-Item $msiPath).Length / 1MB, 2)) MB"

$wi = New-Object -ComObject WindowsInstaller.Installer
$db = $wi.GetType().InvokeMember("OpenDatabase", "InvokeMethod", $null, $wi, @($msiPath, 0))
$view = $db.GetType().InvokeMember("OpenView", "InvokeMethod", $null, $db, @("SELECT FileName FROM File"))
$view.GetType().InvokeMember("Execute", "InvokeMethod", $null, $view, $null)

$count = 0
$samples = [System.Collections.Generic.List[string]]::new()

while ($true) {
    $rec = $view.GetType().InvokeMember("Fetch", "InvokeMethod", $null, $view, $null)
    if ($null -eq $rec) { break }
    $count++
    $fn = $rec.GetType().InvokeMember("StringData", "GetProperty", $null, $rec, @(1))
    if ($fn -match "llama-server|vscodium|frida|rg|ios|clangd|vulkan|browser-agent") {
        $samples.Add($fn)
    }
}

Write-Host "Total Files Bundled: $count"
Write-Host "Sample Key Tools & Binaries Found:"
$samples | Select-Object -Unique | Select-Object -First 25 | ForEach-Object { Write-Host "  [OK] $_" }
