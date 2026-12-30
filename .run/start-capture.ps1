$ErrorActionPreference = 'Continue'
$out = 'C:\Users\abdul\AppData\Local\Temp\topwisdom-capture.etl'
$status = 'C:\Users\abdul\.freebuff\worktrees\75e97c6e\a9270f1ce669bd9d0942b6a129424ded3dd6bb6af330effc\.run\capture-status.txt'
& pktmon stop *> $null
Remove-Item $out -ErrorAction SilentlyContinue
& pktmon filter remove *> $null
& pktmon filter add TopWisdom -p 222 | Out-File -FilePath $status -Encoding utf8
& pktmon start --capture --comp nics --pkt-size 0 --file-name $out --file-size 128 *>> $status
"EXIT=$LASTEXITCODE" | Out-File -FilePath $status -Append -Encoding utf8
if (Test-Path $out) { "FILE=$out SIZE=$((Get-Item $out).Length)" | Out-File -FilePath $status -Append -Encoding utf8 } else { "FILE_MISSING=$out" | Out-File -FilePath $status -Append -Encoding utf8 }
