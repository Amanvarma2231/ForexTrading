$ApiUrl = if ($env:API_URL) { $env:API_URL } else { "http://127.0.0.1:8080" }
$IdemKey = "ps-mobile-$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())"

Write-Host "1) Login via /api/v1/auth/login"
$login = Invoke-RestMethod -Method Post -Uri "$ApiUrl/api/v1/auth/login" -ContentType "application/json" -Body (@{
    email = "trader@diin.dev"
    password = "Trader@2026"
    device_name = "PowerShell Mobile Sim"
    platform = "windows"
} | ConvertTo-Json)

$headers = @{ Authorization = "Bearer $($login.access_token)" }

Write-Host "2) Fetching instruments & quotes"
$instruments = Invoke-RestMethod -Method Get -Uri "$ApiUrl/api/v1/instruments" -Headers $headers
Write-Host "   Instruments loaded: $($instruments.Count)"

Write-Host "3) Placing 0.10 EURUSD BUY (Idempotency-Key: $IdemKey)"
$orderHeaders = @{
    Authorization = "Bearer $($login.access_token)"
    "Idempotency-Key" = $IdemKey
}
$accepted = Invoke-RestMethod -Method Post -Uri "$ApiUrl/api/v1/orders" -Headers $orderHeaders -ContentType "application/json" -Body (@{
    symbol = "EURUSD"
    side = "buy"
    type = "market"
    volume = "0.10"
    max_slippage_points = 10
} | ConvertTo-Json)
Write-Host "   Order accepted: $($accepted.order_id) ($($accepted.status))"

Start-Sleep -Milliseconds 200
$positions = Invoke-RestMethod -Method Get -Uri "$ApiUrl/api/v1/positions" -Headers $headers
Write-Host "4) Open positions: $($positions.Count)"
$positions | Format-Table position_id, symbol, side, volume, open_price, unrealized_pnl
