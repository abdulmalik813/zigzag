$ErrorActionPreference = 'Continue'
$etl = 'C:\Users\abdul\AppData\Local\Temp\topwisdom-capture.etl'
$pcap = 'C:\Users\abdul\AppData\Local\Temp\topwisdom-capture.pcapng'
$status = 'C:\Users\abdul\.freebuff\worktrees\75e97c6e\a9270f1ce669bd9d0942b6a129424ded3dd6bb6af330effc\.run\capture-stop-status.txt'
& pktmon stop *> $status
"STOP_EXIT=$LASTEXITCODE" | Out-File -FilePath $status -Append -Encoding utf8
if (Test-Path $etl) {
  "ETL_SIZE=$((Get-Item $etl).Length)" | Out-File -FilePath $status -Append -Encoding utf8
  & pktmon etl2pcap $etl --out $pcap *>> $status
  "CONVERT_EXIT=$LASTEXITCODE" | Out-File -FilePath $status -Append -Encoding utf8
}
if (Test-Path $pcap) { "PCAP=$pcap SIZE=$((Get-Item $pcap).Length)" | Out-File -FilePath $status -Append -Encoding utf8 } else { "PCAP_MISSING" | Out-File -FilePath $status -Append -Encoding utf8 }
