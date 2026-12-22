# GrenServeurs sur un vrai Windows : ce PC devient un serveur, puis se gere
# lui-meme. Le meme chemin que la fenetre, sans la fenetre ; puis la fenetre,
# ouverte et photographiee.
#   pwsh serveur/windows/essai.ps1 <grenserveur.exe> <GrenServeurs.exe> <photo.png>
# (Sans accents : un .ps1 sans BOM les perd sous Windows PowerShell.)
param([string]$Prog, [string]$App, [string]$Photo)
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

$i = [Diagnostics.ProcessStartInfo]::new($p, 'hote relier')
$i.RedirectStandardInput = $true; $i.RedirectStandardOutput = $true; $i.UseShellExecute = $false
$i.StandardOutputEncoding = [Text.Encoding]::UTF8
$h = [Diagnostics.Process]::Start($i)
$l = $h.StandardOutput.ReadLine()
"serveur : $l"
$code = ($l | ConvertFrom-Json).code
Exige ($code -match '^[0-9A-Z]{4}-[0-9A-Z]{4}$') 'le PC est devenu un serveur et donne un code'
& $p ajouter $code 127.0.0.1
Exige ($LASTEXITCODE -eq 0) 'relie par son code'
"serveur : $($h.StandardOutput.ReadLine())"
$h.StandardInput.Close(); $h.WaitForExit(10000) | Out-Null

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
$c = Get-Content "$env:ProgramData\ssh\sshd_config" | Where-Object { $_ -match '^PasswordAuthentication' }
Exige ($c -eq 'PasswordAuthentication no') 'le serveur SSH ajoute refuse les mots de passe'

$a = Start-Process $App -ArgumentList '--hote' -PassThru
Start-Sleep 12
Exige (-not $a.HasExited) 'la fenetre s ouvre'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$e = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$b = [Drawing.Bitmap]::new($e.Width, $e.Height)
[Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size)
$b.Save($Photo)
Stop-Process $a

& $p hote desactiver
Exige ((Get-Service sshd).Status -eq 'Stopped') 'il ne l est plus : le serveur SSH est arrete'
'TOUT EST BON'
exit 0
