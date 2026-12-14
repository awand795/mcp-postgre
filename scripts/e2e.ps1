# Uji end-to-end API DarkoAI terhadap Postgres lokal.
# Pemakaian: pwsh -File scripts/e2e.ps1

$ErrorActionPreference = "Stop"
$base = "http://127.0.0.1:8099"
$fail = 0

function Check($label, $ok, $detail) {
    if ($ok) {
        Write-Host "  PASS  $label" -ForegroundColor Green
    } else {
        Write-Host "  FAIL  $label  -> $detail" -ForegroundColor Red
        $script:fail++
    }
}

function New-TempJson($body) {
    $file = [System.IO.Path]::GetTempFileName()
    [System.IO.File]::WriteAllText($file, ($body | ConvertTo-Json -Compress))
    return $file
}

function Post($path, $body, $token) {
    $file = New-TempJson $body
    $args = @("-sS", "-X", "POST", "$base$path", "-H", "Content-Type: application/json", "--data-binary", "@$file")
    if ($token) { $args += @("-H", "Authorization: Bearer $token") }
    $out = & curl.exe @args
    Remove-Item $file -Force
    # curl mengembalikan satu baris per keluaran; SSE menghasilkan banyak baris.
    return ($out -join "`n")
}

function Get-Api($path, $token) {
    return (& curl.exe -sS -H "Authorization: Bearer $token" "$base$path") -join "`n"
}

Write-Host "`n[1] Kesehatan dan autentikasi"
$health = & curl.exe -sS "$base/api/health" | ConvertFrom-Json
Check "health 200 ok" ($health.status -eq "ok") ($health | ConvertTo-Json -Compress)

$bad = Post "/api/auth/login" @{ email = "admin@uji.local"; password = "salah" } $null | ConvertFrom-Json
Check "password salah ditolak" ($null -ne $bad.error) ($bad | ConvertTo-Json -Compress)

$login = Post "/api/auth/login" @{ email = "admin@uji.local"; password = "rahasia123" } $null | ConvertFrom-Json
Check "login memberi token" ($login.token.Length -gt 40) "token kosong"
$token = $login.token

$me = Get-Api "/api/auth/me" $token | ConvertFrom-Json
Check "me mengembalikan nama peran" ($me.role -eq "Analis Operasional") ($me | ConvertTo-Json -Compress)

$noauth = & curl.exe -sS -o NUL -w "%{http_code}" "$base/api/admin/stats"
Check "tanpa token ditolak 401" ($noauth -eq "401") "kode=$noauth"

Write-Host "`n[2] Admin baca"
$stats = Get-Api "/api/admin/stats" $token | ConvertFrom-Json
Check "stats menghitung pengguna" ($stats.users -eq 2) ($stats | ConvertTo-Json -Compress)
Check "stats menghitung model" ($stats.ai_models -eq 1) ($stats | ConvertTo-Json -Compress)

$users = Get-Api "/api/admin/users" $token | ConvertFrom-Json
Check "users memuat dua akun" ($users.Count -eq 2) "n=$($users.Count)"
Check "users menyertakan role_id" ($null -ne $users[0].role_id) ($users[0] | ConvertTo-Json -Compress)

$dbs = Get-Api "/api/admin/databases" $token | ConvertFrom-Json
Check "databases tanpa password" ($null -eq $dbs[0].password) ($dbs[0] | ConvertTo-Json -Compress)

$models = Get-Api "/api/admin/models" $token | ConvertFrom-Json
Check "models memuat provider" ($models[0].provider -eq "OpenAI") ($models[0] | ConvertTo-Json -Compress)

Write-Host "`n[3] Non-admin ditolak dari admin"
$login2 = Post "/api/auth/login" @{ email = "rani@uji.local"; password = "rahasia123" } $null | ConvertFrom-Json
$token2 = $login2.token
$forbidden = & curl.exe -sS -o NUL -w "%{http_code}" -H "Authorization: Bearer $token2" "$base/api/admin/stats"
Check "pengguna biasa dapat 403" ($forbidden -eq "403") "kode=$forbidden"

Write-Host "`n[4] Siklus sesi obrolan"
# Bersihkan sisa uji sebelumnya agar pemeriksaan hitungan deterministik.
$existing = Get-Api "/api/sessions?limit=100" $token2 | ConvertFrom-Json
foreach ($s in @($existing)) {
    if ($s.id) { & curl.exe -sS -o NUL -X DELETE -H "Authorization: Bearer $token2" "$base/api/sessions/$($s.id)" }
}

$sessions = Get-Api "/api/sessions" $token2 | ConvertFrom-Json
Check "sesi awal kosong" (@($sessions).Count -eq 0) "n=$(@($sessions).Count)"

$send = Post "/api/chat/send" @{ message = "Berapa jumlah tabel di skema ini?" } $token2
Check "chat mengirim frame sesi" ($send -match '"chat_session_id"') $send.Substring(0, [Math]::Min(120, $send.Length))
Check "chat mendeteksi bahasa id" ($send -match '"detected_language":"id"') "bahasa tidak terdeteksi"
Check "chat menutup dengan DONE" ($send -match '\[DONE\]') "tanpa penanda DONE"

$sessions = Get-Api "/api/sessions" $token2 | ConvertFrom-Json
$sid = $sessions[0].id
Check "sesi tersimpan" ($null -ne $sid) "sesi tidak dibuat"

$detail = Get-Api "/api/sessions/$sid" $token2 | ConvertFrom-Json
Check "riwayat memuat pesan pengguna" ($detail.history.Count -ge 1) "riwayat kosong"

$renamed = & curl.exe -sS -X PUT "$base/api/sessions/$sid" -H "Content-Type: application/json" -H "Authorization: Bearer $token2" --data-binary "@$(New-TempJson @{ title = 'Uji ganti judul' })"
Check "ganti judul berhasil" ($renamed -match '"success":true') $renamed

$pinned = Post "/api/sessions/$sid/pin" @{} $token2 | ConvertFrom-Json
Check "sematkan mengubah is_pinned" ($pinned.is_pinned -eq $true) ($pinned | ConvertTo-Json -Compress)

Write-Host "`n[5] Kepemilikan sesi"
$other = & curl.exe -sS -o NUL -w "%{http_code}" -H "Authorization: Bearer $token" "$base/api/sessions/$sid"
Check "sesi orang lain tidak terlihat" ($other -eq "404") "kode=$other"

Write-Host "`n[6] Konkurensi"
$jobs = 1..16 | ForEach-Object {
    Start-Job -ScriptBlock {
        param($b, $t)
        & curl.exe -sS -o NUL -w "%{http_code}" -H "Authorization: Bearer $t" "$b/api/admin/stats"
    } -ArgumentList $base, $token
}
$codes = $jobs | Wait-Job | Receive-Job
$jobs | Remove-Job -Force
$bad = @($codes | Where-Object { $_ -ne "200" })
Check "16 permintaan paralel semua 200" ($bad.Count -eq 0) "gagal=$($bad -join ',')"

Write-Host "`n[7] Halaman statis"
$index = & curl.exe -sS -o NUL -w "%{http_code}" "$base/"
Check "SPA terlayani" ($index -eq "200") "kode=$index"
$spa = & curl.exe -sS -o NUL -w "%{http_code}" "$base/beberapa/rute/dalam"
Check "fallback SPA bekerja" ($spa -eq "200") "kode=$spa"

Write-Host ""
if ($fail -eq 0) {
    Write-Host "SEMUA UJI LULUS" -ForegroundColor Green
    exit 0
} else {
    Write-Host "$fail UJI GAGAL" -ForegroundColor Red
    exit 1
}
