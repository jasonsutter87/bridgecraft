# Installs BridgeCraft with its setup, starts it, installs over it while it runs, takes it
# off again, and starts the portable copy. For a computer that is thrown away.
#   packaging/try-windows.ps1 FOLDER-WITH-THE-FILES VERSION FOLDER-WITH-MESA
# Mesa draws without a graphics card, which such a computer doesn't have.
param([string]$Files, [string]$Version, [string]$Mesa)
$ErrorActionPreference = 'Stop'
# It replaces the BridgeCraft of whoever runs it, and removes it.
if (-not $env:CI) { throw 'Only for a computer that is thrown away. Set CI=true there.' }
function Must($What, $Is) { if (-not $Is) { throw "not so: $What" } else { "ok: $What" } }
function Silently($Exe) { (Start-Process $Exe /S -Wait -PassThru).ExitCode }
function Starts($Exe) { & 'C:\Program Files\Git\bin\bash.exe' packaging/try-start.sh $Version ($Exe -replace '\\', '/'); Must 'try-start.sh is content' ($LASTEXITCODE -eq 0) }
function Runs($Exe, $Words) {
  $how = New-Object Diagnostics.ProcessStartInfo $Exe, $Words
  $how.UseShellExecute = $false; $how.RedirectStandardInput = $true
  $p = [Diagnostics.Process]::Start($how); Start-Sleep 3
  Must "$(Split-Path $Exe -Leaf) runs" (-not $p.HasExited) | Out-Host
  $p
}

$setup = (Resolve-Path "$Files\BridgeCraft-$Version-windows-x64-setup.exe").Path
$folder = "$env:LOCALAPPDATA\Programs\BridgeCraft"
$app = "$folder\BridgeCraft.exe"; $server = "$folder\bridgecraft-mcp.exe"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\BridgeCraft.lnk"
$listed = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\BridgeCraft'
$scratch = (New-Item -ItemType Directory (Join-Path $env:RUNNER_TEMP ([Guid]::NewGuid()))).FullName
$pictures = (New-Item -ItemType Directory "$scratch\pictures").FullName
$env:BRIDGECRAFT_HOME = "$scratch\home"

Expand-Archive "$Files\BridgeCraft-$Version-windows-x64-portable.zip" $scratch
Must 'it asks for no administrator' ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($setup)).Contains('level="asInvoker"'))
Must 'it installs' ((Silently $setup) -eq 0)
foreach ($n in 'BridgeCraft.exe', 'bridgecraft-mcp.exe', 'LICENSE.txt', 'OFL.txt', 'THIRD-PARTY.txt') {
  Must "$n is the one in the .zip" ((Get-FileHash "$scratch\BridgeCraft\$n").Hash -eq (Get-FileHash "$folder\$n").Hash)
}
Must 'the app has its icon and version' ((Get-Item $app).VersionInfo.ProductVersion -like "$Version*")
Must 'the Start menu has it' ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq $app)
Must 'Windows lists it' ((Get-ItemProperty "HKCU:\$listed").DisplayName -eq 'BridgeCraft')
Must 'with its version' ((Get-ItemProperty "HKCU:\$listed").DisplayVersion -eq $Version)
Must 'for this person only' (-not (Test-Path "HKLM:\$listed"))
Copy-Item "$Mesa\*.dll" $folder; Copy-Item "$Mesa\*.dll" "$scratch\BridgeCraft"
# As after an update, which changes only the programs.
Set-ItemProperty "HKCU:\$listed" DisplayVersion 0.0.1
Starts "$scratch\BridgeCraft\BridgeCraft.exe"
Must 'the portable copy leaves the list alone' ((Get-ItemProperty "HKCU:\$listed").DisplayVersion -eq '0.0.1')
Starts $app
Must 'the installed one corrects it' ((Get-ItemProperty "HKCU:\$listed").DisplayVersion -eq $Version)
& 'C:\Program Files\Git\bin\bash.exe' packaging/try-offline.sh ($app -replace '\\', '/')
Must 'try-offline.sh is content' ($LASTEXITCODE -eq 0)

$open = Runs $app "`"$pictures`""; $assistant = Runs $server "--folder `"$pictures`""
Must 'a new version goes in while both run' ((Silently $setup) -eq 0 -and (Test-Path $app) -and (Test-Path $server))
$open.Kill(); $open.WaitForExit(); $assistant.Kill(); $assistant.WaitForExit()

$open = Runs $app "`"$pictures`""
# _? keeps the uninstaller where it is, instead of in a copy of itself that can't be waited for.
$off = Start-Process "$folder\uninstall.exe" "/S _?=$folder" -Wait -PassThru
Must 'it stays, whole, if it is open' ($off.ExitCode -ne 0 -and (Test-Path $app) -and (Test-Path $server) -and (Test-Path $link))
$open.Kill(); $open.WaitForExit()

# In the tray, as at login: no window until it is started again, and closing hides it if that is on.
# MainWindowHandle won't do: once ours is hidden, that is an empty helper window of winit, which is always "visible".
Add-Type -Namespace Trial -Name Windows -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string name, string title);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr w, IntPtr l);
public static IntPtr Of(int process) {
  for (IntPtr w = IntPtr.Zero; (w = FindWindowExW(IntPtr.Zero, w, "Window Class", "BridgeCraft")) != IntPtr.Zero;) { uint p; GetWindowThreadProcessId(w, out p); if (p == process) return w; }
  return IntPtr.Zero;
}
'@
function Shown($P) { [Trial.Windows]::IsWindowVisible([Trial.Windows]::Of($P.Id)) }
function Until($What, $Is) { for ($i = 0; $i -lt 60 -and -not (& $Is); $i++) { Start-Sleep 0.5 }; Must $What (& $Is) }
Set-Content "$env:BRIDGECRAFT_HOME\stay-in-tray" ''
$open = Runs $app '--in-tray'
Must 'at login there is no window' (-not (Shown $open))
$before = $open.TotalProcessorTime; Start-Sleep 5; $open.Refresh()
Must 'and it does nothing' (($open.TotalProcessorTime - $before).TotalMilliseconds -lt 100)
$again = Start-Process $app -PassThru
Until 'starting it again opens that one' { $again.HasExited -and (Shown $open) }
Start-Sleep 3
$window = [Trial.Windows]::Of($open.Id); $closing = 0x10
Must 'it is asked to close' ([Trial.Windows]::PostMessageW($window, $closing, 0, 0))
Until 'closing only hides it' { -not (Shown $open) }
Must 'and it still runs' (-not $open.HasExited -and [Trial.Windows]::Of($open.Id) -eq $window)
Start-Sleep 3; $open.Refresh(); $before = $open.TotalProcessorTime; Start-Sleep 5; $open.Refresh()
Must 'hidden it does next to nothing' (($open.TotalProcessorTime - $before).TotalMilliseconds -lt 500)
$again = Start-Process $app -PassThru
Until 'and it comes back' { $again.HasExited -and (Shown $open) }
$open.Kill(); $open.WaitForExit()
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if (-not (Test-Path $run)) { $null = New-Item $run }
Set-ItemProperty $run BridgeCraft "`"$app`" --in-tray"

Remove-Item (Get-ChildItem $Mesa -Filter *.dll | ForEach-Object { "$folder\$($_.Name)" })
Set-Content "$folder\mine.txt" 'a file of their own'
$null = Silently "$folder\uninstall.exe"
for ($i = 0; $i -lt 60 -and (Test-Path "HKCU:\$listed"); $i++) { Start-Sleep 1 }
Must 'it no longer starts with Windows' ($null -eq (Get-ItemProperty $run).BridgeCraft)
Must 'only their own file is left' (@(Get-ChildItem $folder -Force).Name -eq 'mine.txt' -and -not (Test-Path $link) -and -not (Test-Path "HKCU:\$listed"))
