# Installs, updates and uninstalls for real. Meant for CI.
param([Parameter(Mandatory)] [string] $Msi, [Parameter(Mandatory)] [string] $NewerMsi)
$ErrorActionPreference = 'Stop'

$exe = "$env:LOCALAPPDATA\Programs\ShutRust\shutrust.exe"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\ShutRust.lnk"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Invoke-Msi([string] $mode, [string] $file) {
    $log = "$env:TEMP\shutrust-msi.log"
    $code = (Start-Process msiexec -ArgumentList "$mode `"$file`" /qn /norestart /l*v `"$log`"" -Wait -PassThru).ExitCode
    # Also fails on 3010, which would mean that a restart is needed.
    if ($code -ne 0) { Get-Content $log | Write-Host; throw "msiexec $mode ended with $code" }
}
function Assert([bool] $ok, [string] $what) {
    if (-not $ok) { throw "Failed: $what" }
    Write-Host "ok: $what"
}
function Get-Autostart { (Get-ItemProperty $run -ErrorAction SilentlyContinue).ShutRust }
# The products Windows Installer knows under the UpgradeCode from shutrust.wxs.
function Get-InstalledCount {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    @($installer.RelatedProducts('{49EE3474-BE37-47FA-A63E-ECC9EE0466A1}')).Count
}

Invoke-Msi '/i' $Msi
Assert (Test-Path $exe) 'the exe is installed'
Assert (Test-Path $link) 'the start menu entry exists'
Assert ((Get-InstalledCount) -eq 1) 'Windows lists the app once'
Assert (-not (Get-Process shutrust -ErrorAction SilentlyContinue)) 'a silent install does not start the app'
$installer = New-Object -ComObject WindowsInstaller.Installer
$product = @($installer.RelatedProducts('{49EE3474-BE37-47FA-A63E-ECC9EE0466A1}'))[0]
Assert ($installer.ProductInfo($product, 'AssignmentType') -eq '0') 'the install is for this user only'

if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null }
Set-ItemProperty $run ShutRust "`"$exe`" --tray"
$app = Start-Process $exe -ArgumentList '--tray' -PassThru
Start-Sleep 2
Assert (-not $app.HasExited) 'the app runs'

Invoke-Msi '/i' $NewerMsi
Assert $app.HasExited 'the update stops the running app'
Assert (Test-Path $exe) 'the exe is still there after the update'
Assert ((Get-InstalledCount) -eq 1) 'the update replaces the old version'
Assert ($null -ne (Get-Autostart)) 'the update keeps the autostart entry'

Invoke-Msi '/x' $NewerMsi
Assert (-not (Test-Path (Split-Path $exe))) 'the folder is gone'
Assert (-not (Test-Path $link)) 'the start menu entry is gone'
Assert ($null -eq (Get-Autostart)) 'the autostart entry is gone'
Assert ((Get-InstalledCount) -eq 0) 'Windows no longer lists the app'

Invoke-Msi '/i' $Msi
Set-ItemProperty $run ShutRust '"C:\portable\shutrust.exe" --tray'
Invoke-Msi '/x' $Msi
Assert ($null -ne (Get-Autostart)) 'the autostart entry of a portable copy stays'
Remove-ItemProperty $run ShutRust

# A silent install cannot ask for administrator rights, so it only works if it needs none.
# Windows Server blocks msi files for standard users by default; 0 is how Windows 10 and 11 behave.
$policy = 'HKLM:\Software\Policies\Microsoft\Windows\Installer'
if (-not (Test-Path $policy)) { New-Item $policy -Force | Out-Null }
Set-ItemProperty $policy DisableMSI 0 -Type DWord
$name = 'shutrust-test'
$password = ConvertTo-SecureString "Aa1!$(New-Guid)" -AsPlainText -Force
New-LocalUser $name -Password $password | Out-Null
Add-LocalGroupMember -SID S-1-5-32-545 -Member $name -ErrorAction SilentlyContinue
$public = "$env:PUBLIC\shutrust-test.msi"
Copy-Item $Msi $public
$user = New-Object pscredential $name, $password
$setup = Start-Process msiexec -ArgumentList "/i `"$public`" /qn /norestart" -Credential $user -LoadUserProfile -WorkingDirectory $env:PUBLIC -PassThru
$null = $setup.Handle
if (-not $setup.WaitForExit(60000)) { throw 'msiexec hangs for a standard user' }
Write-Host "msiexec as a standard user ended with $($setup.ExitCode)"
$found = Get-Item "$env:SystemDrive\Users\$name*\AppData\Local\Programs\ShutRust\shutrust.exe" -ErrorAction SilentlyContinue
Assert ($null -ne $found) 'a user without administrator rights can install'
