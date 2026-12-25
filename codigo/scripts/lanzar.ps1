param($exe,$datos)
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9333'
$p=Start-Process $exe -ArgumentList '--datos',$datos -PassThru
while(-not $p.HasExited -and $p.MainWindowHandle -eq 0){Start-Sleep -m 50;$p.Refresh()}; $p.Id
