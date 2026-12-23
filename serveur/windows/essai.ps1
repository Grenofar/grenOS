# GrenServeurs sur un vrai Windows : ce PC devient un serveur, puis se gere
# lui-meme. Le meme chemin que la fenetre, sans la fenetre ; puis la fenetre,
# ouverte et photographiee.
#   pwsh serveur/windows/essai.ps1 <grenserveur.exe> <GrenServeurs.exe> <photo.png> [-Linux]
# -Linux : gere aussi un grenOS Serveur, dans WSL.
# (Sans accents : un .ps1 sans BOM les perd sous Windows PowerShell.)
param([string]$Prog, [string]$App, [string]$Photo, [switch]$Linux)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [Text.Encoding]::UTF8
# Un dossier avec une espace : le cas de tout compte << Prenom Nom >>.
$env:GRENSERVEURS_DOSSIER = Join-Path $env:RUNNER_TEMP 'les serveurs'
$env:NO_COLOR = '1'
# Program Files, comme le fait la fenetre : le serveur SSH lancera ce fichier.
$d = Join-Path $env:ProgramFiles 'grenOS Serveur'
New-Item -ItemType Directory -Force $d | Out-Null
Copy-Item $Prog "$d\grenserveur.exe" -Force
$p = "$d\grenserveur.exe"
function Exige($vrai, $quoi) { if (-not $vrai) { throw "ECHEC : $quoi" }; "ok : $quoi" }

# Ce Windows-ci a peut-etre deja servi : on le remet comme un PC neuf.
$s = Get-Service sshd -ErrorAction SilentlyContinue
"serveur SSH avant : $($s.Status) $($s.StartType), reglages : $(Test-Path "$env:ProgramData\ssh\sshd_config")"
if ($s) { Stop-Service sshd -Force; Remove-Item "$env:ProgramData\ssh" -Recurse -Force -ErrorAction SilentlyContinue }

function Relier {
  $i = [Diagnostics.ProcessStartInfo]::new($p, 'hote relier')
  $i.RedirectStandardInput = $true; $i.RedirectStandardOutput = $true; $i.UseShellExecute = $false
  $i.StandardOutputEncoding = [Text.Encoding]::UTF8
  $h = [Diagnostics.Process]::Start($i)
  $debut = Get-Date; $vus = @()
  while (($l = $h.StandardOutput.ReadLine()) -match '"prepare"') { $vus += ($l | ConvertFrom-Json).prepare }
  "serveur : $l"
  if ($vus) { "Windows a installe SSH en $([int]((Get-Date) - $debut).TotalSeconds) s, en disant : $($vus -join ' ') %" }
  $code = ($l | ConvertFrom-Json).code
  Exige ($code -match '^[0-9A-Z]{4}-[0-9A-Z]{4}$') 'le PC est devenu un serveur et donne un code'
  & $p ajouter $code 127.0.0.1
  Exige ($LASTEXITCODE -eq 0) 'relie par son code'
  "serveur : $($h.StandardOutput.ReadLine())"
  $h.StandardInput.Close(); $h.WaitForExit(10000) | Out-Null
}
Relier

& $p etat
Exige ($LASTEXITCODE -eq 0) 'son etat'
$nom = (Get-Content (Join-Path $env:GRENSERVEURS_DOSSIER 'serveurs.json') -Raw | ConvertFrom-Json)[0].nom
$s = & $p lancer $nom -- 'Write-Output ("deux et deux : " + (2 + 2)); Get-Location' | Out-String
$s
Exige ($s -match 'deux et deux : 4') 'une commande PowerShell'
$f = Join-Path $env:RUNNER_TEMP 'une photo.bin'
$o = [byte[]]::new(2000000); [Random]::new().NextBytes($o); [IO.File]::WriteAllBytes($f, $o)
& $p envoyer $nom $f
Exige ($LASTEXITCODE -eq 0) 'un fichier envoye'
$r = Join-Path $env:RUNNER_TEMP 'retour'; New-Item -ItemType Directory -Force $r | Out-Null
Push-Location $r; & $p prendre $nom 'une photo.bin'; Pop-Location
Exige ((Get-FileHash $f).Hash -eq (Get-FileHash "$r\une photo.bin").Hash) 'il revient identique'
$v = & $p activite json | ConvertFrom-Json
$m = @($v.serveurs.PSObject.Properties)[0].Value
"apercu : $($v.requetes) requetes, $($v.ratees) ratees, allume $($m.allume) s, disque $($m.disque -join ' / ')"
Exige (($v.recentes.op -join ' ') -eq 'prendre envoyer commande etat etat' -and $v.requetes -eq 5 -and $v.aujourdhui -eq 5) 'l apercu compte chaque requete, une seule fois'
Exige ($m.allume -gt 0 -and $m.disque[0] -gt 0 -and $m.disque[0] -lt $m.disque[1]) 'il connait la place et le temps allume'
$c = Get-Content "$env:ProgramData\ssh\sshd_config" | Where-Object { $_ -match '^PasswordAuthentication' }
Exige ($c -eq 'PasswordAuthentication no') 'le serveur SSH ajoute refuse les mots de passe'

# La premiere adresse est celle qu'on montre : pas une carte virtuelle.
$sortie = (Find-NetRoute -RemoteIPAddress 192.0.2.1 | Select-Object -First 1).IPAddress
$vues = (& $p hote etat | ConvertFrom-Json).adresses
"adresses : $vues"
Exige ($vues[0] -eq $sortie) 'la premiere adresse est celle qui mene dehors'

# Les pannes du 23 decembre. Une commande SSH arrive dans PowerShell :
function Repond($quoi) { $s = & $p lancer $nom -- 'Write-Output (40 + 2)' 2>&1 | Out-String; if ($s -notmatch '42') { $s }; Exige ($s -match '42') $quoi }
$r = 'HKLM:\SOFTWARE\OpenSSH'; New-Item -Path $r -Force | Out-Null
New-ItemProperty -Path $r -Name DefaultShell -Value "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -PropertyType String -Force | Out-Null
Repond 'le terminal SSH de ce Windows est PowerShell'
& $p envoyer $nom $f | Out-Null
Exige ($LASTEXITCODE -eq 0) 'et un fichier passe aussi'
Remove-ItemProperty -Path $r -Name DefaultShell
# Un autre compte peut lire la cle de ce PC : ssh n'en veut plus.
icacls (Join-Path $env:GRENSERVEURS_DOSSIER 'cle') /grant '*S-1-5-32-545:R' | Out-Null
Repond 'une cle ouverte aux autres comptes est refermee toute seule'

& $p hote desactiver
Exige ((Get-Service sshd).Status -eq 'Stopped') 'il ne l est plus : le serveur SSH est arrete'
& $p hote activer | Out-Null
Repond 'il le redevient : le PC deja relie entre encore'

# SSH etait deja la, et regle par la personne : un autre port, et les deux
# lignes des administrateurs enlevees, comme le disent beaucoup de guides.
& $p oublier | Out-Null
Stop-Service sshd -Force
Remove-Item "$env:ProgramData\grenserveur\ssh-ajoute", "$env:ProgramData\ssh\administrators_authorized_keys" -Force -ErrorAction SilentlyContinue
$c = "$env:ProgramData\ssh\sshd_config"
$t = (Get-Content $c) -replace '^(\s*Match Group administrators.*)$', '#$1' -replace '^(\s*AuthorizedKeysFile\s+__PROGRAMDATA__.*)$', '#$1'
Set-Content -Path $c -Encoding ascii -Value (@('Port 2022') + $t)
Start-Service sshd
Remove-Item (Join-Path $env:GRENSERVEURS_DOSSIER 'serveurs.json')
Relier
$nom = @(Get-Content (Join-Path $env:GRENSERVEURS_DOSSIER 'serveurs.json') -Raw | ConvertFrom-Json)[0].nom
Repond 'un SSH deja regle par la personne, sur un autre port'
Exige ((Get-Content $c)[0] -eq 'Port 2022') 'ses reglages ne bougent pas'
$g = Get-NetFirewallRule -Name 'grenserveur-ssh'
Exige ($g.Profile -eq 'Any' -and ($g | Get-NetFirewallPortFilter).LocalPort -eq '2022') 'le pare-feu laisse entrer la maison, meme sur un reseau << public >>'
& $p hote desactiver
Exige ((Get-Service sshd).Status -eq 'Running' -and -not (Get-NetFirewallRule -Name 'grenserveur-ssh' -ErrorAction SilentlyContinue)) 'desactive : son SSH reste, notre regle part'
$s = & $p lancer $nom -- 'Write-Output (40 + 2)' 2>&1 | Out-String
Exige ($s -match 'plus ce PC') 'et ce PC n entre plus'
Stop-Service sshd -Force

# Ce Windows gere un vrai grenOS Serveur : celui de la version en ligne, dans WSL.
if ($Linux) {
  $w = Join-Path $env:RUNNER_TEMP 'linux'; New-Item -ItemType Directory -Force $w | Out-Null
  Invoke-WebRequest 'https://github.com/Grenofar/grenOS/releases/download/serveur/grenos-serveur-docker.tar.gz' -OutFile "$w\i.tar.gz" -MaximumRetryCount 3 -RetryIntervalSec 5
  tar -xf "$w\i.tar.gz" -C $w
  $env:WSL_UTF8 = '1'
  wsl --import grenos "$w\r" (Get-ChildItem $w -Recurse -Filter layer.tar)[0].FullName --version 1 | Out-Null
  $o1 = "$w\sortie.txt"
  Start-Process wsl -ArgumentList '-d', 'grenos', '--', 'env', 'GRENOS_CONTENEUR=1', 'LANG=C.UTF-8', '/usr/bin/grenserveur', 'conteneur' -RedirectStandardOutput $o1 -RedirectStandardError "$o1.err" -WindowStyle Hidden
  $code = $null
  for ($i = 0; $i -lt 30 -and -not $code; $i++) { Start-Sleep 1; if ((Get-Content $o1 -Raw -ErrorAction SilentlyContinue) -match '([0-9A-Z]{4}-[0-9A-Z]{4})') { $code = $Matches[1] } }
  Remove-Item (Join-Path $env:GRENSERVEURS_DOSSIER 'serveurs.json')
  & $p ajouter $code 127.0.0.1
  Exige ($LASTEXITCODE -eq 0) 'un grenOS Serveur se relie depuis Windows'
  $nom = @(Get-Content (Join-Path $env:GRENSERVEURS_DOSSIER 'serveurs.json') -Raw | ConvertFrom-Json)[0].nom
  $s = & $p lancer $nom -- 'id -un; uname -s' | Out-String
  Exige ($s -match 'root\s+Linux') 'il y lance une commande'
  & $p envoyer $nom $f | Out-Null
  $r = Join-Path $env:RUNNER_TEMP 'retour 2'; New-Item -ItemType Directory -Force $r | Out-Null
  Push-Location $r; & $p prendre $nom 'une photo.bin' | Out-Null; Pop-Location
  Exige ((Get-FileHash $f).Hash -eq (Get-FileHash "$r\une photo.bin").Hash) 'un fichier y va, et revient identique'
  wsl --terminate grenos | Out-Null
}
$s = '' | & $p ssh $nom --fenetre 2>&1 | Out-String
Exige ($s -match 'teint' -and $s -match 'Entr') 'un terminal qui n ouvre pas dit pourquoi, et attend'

if (-not $App) { 'TOUT EST BON (sans la fenetre)'; exit 0 }
$a = Start-Process $App -ArgumentList '--hote' -PassThru
Start-Sleep 12
Exige (-not $a.HasExited) 'la fenetre s ouvre'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$e = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$b = [Drawing.Bitmap]::new($e.Width, $e.Height)
[Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size)
$b.Save($Photo)
Stop-Process $a

'TOUT EST BON'
exit 0
